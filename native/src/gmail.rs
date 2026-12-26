//! The owner's mail, read only and only for the owner: what is unread, and what
//! Bea looks up when the owner asks. Mail is read when needed and never copied to
//! the archive. Only `companion` and the owner's dashboard call this module, so
//! nothing here can reach a reply to a contact.
use crate::calendar::Calendar;
use anyhow::{Result, ensure};
use base64::Engine as _;
use serde_json::{Value, json};
use std::{sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
use tokio::sync::Mutex;

const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
/// Gmail already sorts newsletters and social updates apart: they never interrupt.
const UNREAD: &str = "in:inbox is:unread newer_than:7d -category:promotions -category:social -category:forums";
const FRESH: Duration = Duration::from_secs(600);
const BODY: usize = 4000;
const LIMIT: usize = 4_000_000;

/// Last unread list and the grant it was read with: a new or removed grant voids it.
#[derive(Default)]
pub struct Unread(Mutex<Option<(Instant, String, Vec<Value>)>>, AtomicBool);
impl Unread {
    /// The last reading failed: the grant may have expired and need renewing.
    pub fn failing(&self) -> bool { self.1.load(Ordering::Acquire) }
}

async fn get(c: &Calendar, access: &str, url: &str, query: &[(&str, &str)]) -> Result<Value> {
    let r = c.http().get(url).query(query).bearer_auth(access).send().await?;
    ensure!(r.status().is_success(), "Gmail unavailable");
    Ok(serde_json::from_slice(&crate::calendar::limited(r, LIMIT).await?)?)
}
async fn list(c: &Calendar, access: &str, query: &str, limit: &str) -> Result<Vec<String>> {
    let v = get(c, access, API, &[("q", query), ("maxResults", limit), ("fields", "messages/id")]).await?;
    Ok(v["messages"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str())
        .filter(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())).map(str::to_owned).collect())
}
async fn read(c: &Calendar, access: &str, ids: Vec<String>, full: bool) -> Vec<Value> {
    let jobs = ids.into_iter().map(|id| async move {
        let url = format!("{API}/{id}");
        let head = [("format", "metadata"), ("metadataHeaders", "From"), ("metadataHeaders", "Subject")];
        let v = if full { get(c, access, &url, &[("format", "full")]).await } else { get(c, access, &url, &head).await };
        v.ok().and_then(|v| mail(&v, full))
    });
    futures_util::future::join_all(jobs).await.into_iter().flatten().collect()
}

/// Unread mail that may deserve the owner's attention, newest first.
pub async fn unread(c: &Calendar) -> Result<Vec<Value>> {
    let grant = c.mail_grant().await?;
    let mut cache = c.unread.0.lock().await;
    if let Some((at, old, rows)) = cache.as_ref() { if at.elapsed() < FRESH && *old == grant { return Ok(rows.clone()) } }
    *cache = None;
    c.unread.1.store(true, Ordering::Release);
    let rows = tokio::time::timeout(Duration::from_secs(20), async {
        let access = c.google_access(&grant).await?;
        anyhow::Ok(read(c, &access, list(c, &access, UNREAD, "50").await?, false).await)
    }).await??;
    c.unread.1.store(false, Ordering::Release);
    ensure!(c.mail_grant().await? == grant, "Gmail consent changed");
    *cache = Some((Instant::now(), grant, rows.clone()));
    Ok(rows)
}
/// What the owner asked for, with the text of the messages. Same syntax as Gmail's search box.
pub async fn search(c: &Calendar, query: &str) -> Result<Vec<Value>> {
    let query = query.trim().chars().take(256).collect::<String>();
    ensure!(!query.is_empty(), "empty lookup");
    let grant = c.mail_grant().await?;
    tokio::time::timeout(Duration::from_secs(20), async {
        let access = c.google_access(&grant).await?;
        anyhow::Ok(read(c, &access, list(c, &access, &query, "8").await?, true).await)
    }).await?
}
/// Unread mail in the shape of an open loop. Reading it in Gmail closes it.
pub fn loops(rows: &[Value]) -> Vec<Value> {
    rows.iter().filter_map(|m| {
        let title = [m["subject"].as_str()?, m["preview"].as_str().unwrap_or("")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": ");
        Some(json!({"key":format!("mail:{}", m["id"].as_str()?),"kind":"mail","chat_jid":"","person":m["from"],"title":title,
            "at":m["at"],"at_ms":m["at_ms"],"urgent":false,"to_confirm":false}))
    }).collect()
}

/// One message as Bea sees it. Codes and passwords are dropped whole.
fn mail(v: &Value, full: bool) -> Option<Value> {
    let header = |name: &str| v["payload"]["headers"].as_array().into_iter().flatten()
        .find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|h| h["value"].as_str()).unwrap_or("");
    let cut = |t: &str, n: usize| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect::<String>();
    let at = v["internalDate"].as_str()?.parse::<i64>().ok()?;
    let (subject, preview) = (cut(header("Subject"), 200), cut(&entities(v["snippet"].as_str().unwrap_or("")), 250));
    if secret(&subject) || secret(&preview) { return None }
    let text = if full { body(&v["payload"]).unwrap_or_default() } else { String::new() };
    let text = if secret(&text) { "[contenuto riservato]".into() } else { text };
    let mut out = json!({"id":v["id"].as_str()?,"from":sender(header("From")),"subject":subject,"preview":preview,"at_ms":at,
        "at":chrono::DateTime::from_timestamp_millis(at)?.to_rfc3339()});
    if !text.is_empty() { out["text"] = json!(text.chars().take(BODY).collect::<String>()) }
    Some(out)
}
fn secret(text: &str) -> bool {
    if crate::memory_backfill::credential_hint(text) { return true }
    let low = text.to_lowercase();
    ["codice", "code", "otp", "passcode", "pin"].iter().any(|w| low.split(|c: char| !c.is_alphanumeric()).any(|t| t == *w))
        && low.split(|c: char| !c.is_ascii_digit()).any(|n| (4..=8).contains(&n.len()))
        && ["verific", "verify", "accesso", "accedere", "sign in", "login", "log in", "otp", "sicurezza", "security"].iter().any(|w| low.contains(w))
}
/// "Mario Rossi <mario@x.it>" reads as "Mario Rossi"; without a name the address stays.
fn sender(raw: &str) -> String {
    let name = raw.split('<').next().unwrap_or("").trim().trim_matches('"').trim();
    let who = if name.is_empty() { raw.trim().trim_matches(['<', '>']) } else { name };
    who.chars().filter(|c| !c.is_control()).take(120).collect()
}
fn body(part: &Value) -> Option<String> {
    let text = |kind: &str| find(part, kind).and_then(|d| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(d.trim_end_matches('=')).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned()).filter(|t| !t.trim().is_empty());
    text("text/plain").or_else(|| text("text/html").map(|h| plain(&h)))
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n"))
}
fn find<'a>(part: &'a Value, kind: &str) -> Option<&'a str> {
    if part["mimeType"] == kind && part["filename"].as_str().unwrap_or("").is_empty() { if let Some(d) = part["body"]["data"].as_str() { return Some(d) } }
    part["parts"].as_array()?.iter().find_map(|p| find(p, kind))
}
/// Enough of HTML to read a mail: no scripts, no styles, no tags.
fn plain(html: &str) -> String {
    let (mut out, mut rest) = (String::new(), html);
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let name = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if matches!(name.as_str(), "script" | "style" | "head" | "title") {
            let end = format!("</{name}");
            // ASCII lowering keeps every byte offset.
            match rest.to_ascii_lowercase().find(&end) { Some(e) => rest = &rest[e..], None => return entities(&out) }
        }
        out.push(if matches!(name.as_str(), "p" | "br" | "div" | "tr" | "li") { '\n' } else { ' ' });
        match rest.find('>') { Some(e) => rest = &rest[e + 1..], None => return entities(&out) }
    }
    out.push_str(rest);
    entities(&out)
}
fn entities(t: &str) -> String {
    [("&nbsp;", " "), ("&#39;", "'"), ("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&egrave;", "è"), ("&agrave;", "à"), ("&amp;", "&")]
        .into_iter().fold(t.to_owned(), |t, (a, b)| t.replace(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
    fn raw(subject: &str, snippet: &str, payload: Value) -> Value {
        let mut p = payload;
        p["headers"] = json!([{"name":"from","value":"\"Studio Verdi\" <info@example.test>"},{"name":"Subject","value":subject}]);
        json!({"id":"18c","internalDate":"1766700000000","snippet":snippet,"payload":p})
    }
    #[test]
    fn a_mail_becomes_an_open_loop() {
        let m = mail(&raw("Preventivo  caldaia", "L&#39;offerta scade venerd\u{ec}", json!({})), false).unwrap();
        assert_eq!(m["from"], "Studio Verdi");
        assert!(m["text"].is_null());
        let l = loops(&[m]);
        assert_eq!((l[0]["key"].as_str(), l[0]["title"].as_str()), (Some("mail:18c"), Some("Preventivo caldaia: L'offerta scade venerdì")));
    }
    #[test]
    fn codes_and_passwords_are_never_shown() {
        for t in ["Il tuo codice di verifica è 482913", "Your login code: 4821", "password: fixture"] {
            assert!(mail(&raw("Accesso", t, json!({})), false).is_none(), "{t}");
        }
        let p = json!({"mimeType":"text/plain","body":{"data":URL_SAFE.encode("La password è fixture")}});
        assert_eq!(mail(&raw("Benvenuto", "Ciao", p), true).unwrap()["text"], "[contenuto riservato]");
        assert!(mail(&raw("Ordine 48291", "Il pacco arriva domani", json!({})), false).is_some());
    }
    #[test]
    fn text_comes_from_nested_parts_and_attachments_are_ignored() {
        let part = |kind: &str, file: &str, t: &str| json!({"mimeType":kind,"filename":file,"body":{"data":URL_SAFE.encode(t)}});
        let p = json!({"mimeType":"multipart/mixed","parts":[part("text/plain","nota.txt","allegato"),{"mimeType":"multipart/alternative","parts":[part("text/html","","<p>no</p>"),part("text/plain","","Ciao\r\n\r\nci vediamo lunedì")]}]});
        assert_eq!(mail(&raw("a", "b", p), true).unwrap()["text"], "Ciao\nci vediamo lunedì");
        let html = json!({"mimeType":"text/html","body":{"data":URL_SAFE_NO_PAD.encode("<HEAD><style>x{}</style></HEAD><p>Ciao &amp; <b>grazie</b></p><script>1<2</script>Fine")}});
        let t = mail(&raw("a", "b", html), true).unwrap()["text"].as_str().unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(t, "Ciao & grazie Fine");
    }
    #[test]
    fn broken_html_never_panics() {
        for h in ["<", "a<b", "<style>è", "è<p", "<script", "<!-- è -->ok"] { plain(h); }
    }
}
