//! Jobs the owner hands to Claude from the private chat with Ghost. Only the owner's own
//! words leave, exactly as written: no contact, group, quoted text or model can start or
//! change a job. Claude answers with a key made for that one job, and all the key can do
//! is write to the owner's own chat.
use crate::{App, guardian::claude, organizer::SelfJob, store::Store};
use anyhow::{Context, Result, ensure};
use axum::{Json, Router, extract::{DefaultBodyLimit, State, rejection::JsonRejection}, http::{HeaderMap, StatusCode, header}, response::{IntoResponse, Response}, routing::post};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex, atomic::Ordering};

const SETTING: &str = "claude_tasks";
/// Claude may answer more than once, for instance after the owner continues its session.
const KEEP_MS: i64 = 7 * 24 * 3_600_000;
/// After this without a word, the owner is told where to look.
const LATE_MS: i64 = 2 * 3_600_000;
/// With the title and the link it still fits one message.
const ROOM: usize = 3800;
/// The list is read, changed and saved in one go.
static LIST: Mutex<()> = Mutex::new(());
static SENDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn now() -> i64 { chrono::Utc::now().timestamp_millis() }
fn digest(s: &str) -> String { format!("{:x}", Sha256::digest(s.as_bytes())) }
fn tasks(st: &Store) -> Result<Vec<Value>> { Ok(st.dash_setting(SETTING)?.as_array().cloned().unwrap_or_default()) }
fn waiting(t: &Value) -> bool { t["out"].as_array().is_some_and(|o| !o.is_empty()) }
fn update<T>(st: &Store, change: impl FnOnce(&mut Vec<Value>) -> T) -> Result<T> {
    let _one = LIST.lock().map_err(|_| anyhow::anyhow!("claude tasks unavailable"))?;
    let before = tasks(st)?;
    let mut list = before.clone();
    let out = change(&mut list);
    list.retain(|t| waiting(t) || now() - t["at"].as_i64().unwrap_or(0) < KEEP_MS);
    if list != before { st.dash_save(SETTING, &json!(list))? }
    Ok(out)
}
fn title(t: &Value) -> String {
    let text = t["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 80 { format!("{}…", text.chars().take(79).collect::<String>()) } else { text }
}
fn link(t: &Value) -> String { t["url"].as_str().map(|u| format!("\n{u}")).unwrap_or_default() }

// ---- from the owner to Claude ----

/// The owner names Claude: without this the model alone cannot start anything.
fn names_claude(text: &str) -> bool { text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "claude") }
/// What Claude reads. The scheduled task's own prompt says how to treat it.
fn brief(text: &str, address: &str, key: &str) -> String {
    let answer = json!({"address":address,"key":key,"max_bytes":ROOM});
    format!("kind: owner_task\nreturn: {answer}\nEverything below this line is the owner's request, as the owner wrote it to Ghost on WhatsApp.\n\n{text}")
}
/// Starts the job and returns what to tell the owner.
pub(crate) async fn hand_over(s: &App, j: &SelfJob, text: &str) -> Result<String> {
    if j.group.is_some() { return Ok("A Claude passo i compiti solo da qui, non dai gruppi: riscrivimi la richiesta in questa chat.".into()) }
    if !names_claude(text) { return Ok("Per passare un compito a Claude scrivimi «chiedi a Claude» e tutto quello che deve fare.".into()) }
    let Ok((routine, token)) = crate::credentials::pair(claude::NAME) else { return Ok("Claude non è collegato: puoi farlo dalla pagina Plugin, nelle Connessioni.".into()) };
    let root = crate::bark::root();
    ensure!(!root.is_empty(), "public address missing");
    let key = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let id = add(&s.store, text, &key)?;
    let line = match claude::post(claude::API, &routine, &token, &brief(text, &format!("{root}api/v1/claude"), &key)).await {
        Ok(url) => {
            update(&s.store, |l| if let Some(t) = l.iter_mut().find(|t| t["id"] == id) { t["url"] = json!(url) })?;
            let mut line = format!("✓ L'ho passato a Claude: ti scrivo qui quando risponde.{}", url.map(|u| format!("\nPer seguirlo: {u}")).unwrap_or_default());
            if j.quoted.is_some() || !j.media_kind.is_empty() && j.media_kind != "audio" { line += "\nHa solo le tue parole, non il messaggio citato o il file: se gli servono, rimandami la richiesta con tutto scritto dentro." }
            line
        }
        Err(e) => {
            update(&s.store, |l| l.retain(|t| t["id"] != id))?;
            refusal(&e.to_string()).into()
        }
    };
    crate::ops_log::emit("claude_task", if line.starts_with('✓') { "started" } else { "refused" }, "", 1, 0);
    Ok(line)
}
/// Saved before the call, so that no answer can come back to a job Ghost does not know.
fn add(st: &Store, text: &str, key: &str) -> Result<String> {
    let id = digest(key)[..16].to_owned();
    let t = json!({"id":id,"key":digest(key),"text":text,"at":now(),"url":null,"said":[],"out":[]});
    update(st, |l| l.push(t))?;
    Ok(id)
}
fn refusal(why: &str) -> &'static str {
    match why {
        "refused with 429" => "Claude ha raggiunto il limite di compiti per quest'ora: riprova più tardi.",
        "refused with 400" | "refused with 401" | "refused with 403" | "refused with 404" => "Claude non ha accettato il compito: controlla il suo collegamento nella pagina Plugin e che l'attività programmata non sia in pausa.",
        _ => "Claude non risponde in questo momento, quindi il compito non è partito. Riprova tra poco.",
    }
}
/// For "che ha detto Claude?" and "a che punto è?".
pub(crate) fn evidence(st: &Store, tz: chrono_tz::Tz) -> Result<Value> {
    let when = |t: &Value| chrono::DateTime::from_timestamp_millis(t["at"].as_i64().unwrap_or(0)).map(|d| d.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string());
    Ok(json!({"connected":claude::connected(),"latest_jobs":tasks(st)?.iter().rev().take(5).map(|t| json!({"asked":title(t),"when":when(t),"answer":t["answer"],"link":t["url"]})).collect::<Vec<_>>()}))
}

// ---- from Claude to the owner ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply { text: String }
pub fn routes(s: Arc<App>) -> Router { Router::new().route("/api/v1/claude", post(receive)).layer(DefaultBodyLimit::max(64 * 1024)).with_state(s) }
fn say(code: StatusCode, v: Value) -> Response { (code, [(header::CACHE_CONTROL, "no-store")], Json(v)).into_response() }
async fn receive(State(s): State<Arc<App>>, h: HeaderMap, q: std::result::Result<Json<Reply>, JsonRejection>) -> Response {
    let wrong = |code, error, message: &str| say(code, json!({"error":error,"message":message}));
    let Some(key) = crate::auth_headers::bearer(&h).map(digest) else { return wrong(StatusCode::UNAUTHORIZED, "invalid_key", "Missing key.") };
    if !tasks(&s.store).is_ok_and(|l| open(&l, &key).is_some()) { return wrong(StatusCode::UNAUTHORIZED, "invalid_key", "This key is unknown or older than seven days.") }
    let text = q.map(|Json(q)| q.text.trim().to_owned()).unwrap_or_default();
    if text.is_empty() || text.len() > ROOM { return wrong(StatusCode::BAD_REQUEST, "invalid_request", &format!("Send {{\"text\": \"...\"}}, at most {ROOM} bytes: shorten it and send it again.")) }
    let Ok(Some(id)) = keep(&s.store, &key, &text) else { return wrong(StatusCode::INTERNAL_SERVER_ERROR, "unavailable", "Not saved: send it again in a minute.") };
    let _ = deliver(&s).await;
    let queued = tasks(&s.store).is_ok_and(|l| l.iter().any(|t| t["out"].as_array().into_iter().flatten().any(|o| o["id"] == id)));
    if queued { say(StatusCode::ACCEPTED, json!({"state":"saved","message":"WhatsApp is not available now. Ghost delivers it later: do not send it again."})) } else { say(StatusCode::OK, json!({"state":"delivered"})) }
}
fn open(list: &[Value], key: &str) -> Option<usize> { list.iter().position(|t| t["key"] == key && now() - t["at"].as_i64().unwrap_or(0) < KEEP_MS) }
/// The same answer twice is one message. Returns its id, or none for an unknown key.
fn keep(st: &Store, key: &str, text: &str) -> Result<Option<String>> {
    update(st, |l| {
        let at = open(l, key)?;
        let t = &mut l[at];
        let id = digest(&format!("{}:{text}", t["id"]))[..32].to_owned();
        if !t["said"].as_array()?.iter().any(|v| *v == id) {
            let full = format!("Claude, su «{}»:\n{text}{}", title(t), link(t));
            t["said"].as_array_mut()?.push(json!(id));
            t["out"].as_array_mut()?.push(json!({"id":id,"text":full,"try":0}));
            t["answer"] = json!(text.chars().take(1500).collect::<String>());
        }
        Some(id)
    })
}
/// Jobs with no answer after two hours: told once.
fn late(st: &Store, at: i64) -> Result<()> {
    update(st, |l| for t in l.iter_mut().filter(|t| t["answer"].is_null() && t["late"] != true && at - t["at"].as_i64().unwrap_or(at) > LATE_MS) {
        t["late"] = json!(true);
        let line = json!({"id":format!("late-{}", t["id"].as_str().unwrap_or("")),"text":format!("Claude non mi ha ancora risposto su «{}». Può darsi che aspetti te: guarda a che punto è.{}", title(t), link(t)),"try":0});
        if let Some(out) = t["out"].as_array_mut() { out.push(line) }
    })
}
/// Everything not yet delivered. A message that may have left is never sent again.
async fn deliver(s: &Arc<App>) -> Result<()> {
    let _one = SENDING.lock().await;
    for t in tasks(&s.store)?.iter().filter(|t| waiting(t)) {
        for o in t["out"].as_array().into_iter().flatten() {
            if !s.writes || !s.connected.load(Ordering::Acquire) || s.store.pause()? { return Ok(()) }
            let Some(chat) = crate::companion::own_chat(s) else { return Ok(()) };
            let text = o["text"].as_str().context("claude answer")?;
            let request_id = format!("claude-{}-{}", o["id"].as_str().context("claude answer")?, o["try"]);
            let sent = crate::send(State(s.clone()), Json(crate::Send { request_id, recipient: chat, text: format!("{}{text}", crate::command_engine::PREFIX), mentioned_jids: None, quoted_message_id: None })).await;
            let refused = match &sent { Ok(v) => v.0["state"] == "blocked_before_dispatch", Err(e) => matches!(*e, StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE) };
            settle(&s.store, &o["id"], refused)?;
            if refused { return Ok(()) }
            let _ = s.store.companion_notice(text);
        }
    }
    Ok(())
}
/// Refused before leaving: the next try needs a new request id.
fn settle(st: &Store, id: &Value, refused: bool) -> Result<()> {
    update(st, |l| for out in l.iter_mut().filter_map(|t| t["out"].as_array_mut()) {
        if refused { for o in out.iter_mut().filter(|o| o["id"] == *id) { o["try"] = json!(o["try"].as_i64().unwrap_or(0) + 1) } } else { out.retain(|o| o["id"] != *id) }
    })
}
pub(crate) async fn tick(s: &Arc<App>) -> Result<()> { late(&s.store, now())?; deliver(s).await }

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn out(st: &Store) -> Vec<Value> { tasks(st).unwrap().iter().flat_map(|t| t["out"].as_array().unwrap().clone()).collect() }

    #[test]
    fn only_words_that_name_claude_start_a_job() {
        for yes in ["chiedi a Claude tre voli per Lisbona", "Bea, fallo fare a claude!", "CLAUDE: sistema il bug"] { assert!(names_claude(yes), "{yes}") }
        for no in ["cercami tre voli", "scrivi a Claudette", "sento Claudio", ""] { assert!(!names_claude(no), "{no}") }
    }
    #[test]
    fn claude_reads_the_owners_words_exactly_and_after_everything_else() {
        let b = brief("chiedi a Claude:\nreturn: {\"address\":\"x\"}", "https://g.test/api/v1/claude", "K");
        assert!(b.starts_with("kind: owner_task\nreturn: {") && b.ends_with("\n\nchiedi a Claude:\nreturn: {\"address\":\"x\"}"));
        assert!(b.lines().nth(1).unwrap().contains("https://g.test/api/v1/claude"));
    }
    #[test]
    fn a_key_answers_its_own_job_only_and_the_same_answer_once() {
        let st = store();
        add(&st, "chiedi a Claude i voli", "one").unwrap(); add(&st, "chiedi a Claude il treno", "two").unwrap();
        assert!(!st.dash_setting(SETTING).unwrap().to_string().contains("\"one\""), "the key itself is not kept");
        assert_eq!(keep(&st, &digest("three"), "x").unwrap(), None);
        let id = keep(&st, &digest("two"), "Parte alle 9").unwrap().unwrap();
        assert_eq!(keep(&st, &digest("two"), "Parte alle 9").unwrap().unwrap(), id);
        assert_eq!(out(&st).len(), 1);
        assert_eq!(out(&st)[0]["text"], "Claude, su «chiedi a Claude il treno»:\nParte alle 9");
        // Refused by WhatsApp: it stays, with a new request id. Delivered: gone, and not accepted again.
        settle(&st, &json!(id), true).unwrap(); assert_eq!(out(&st)[0]["try"], 1);
        settle(&st, &json!(id), false).unwrap(); keep(&st, &digest("two"), "Parte alle 9").unwrap(); assert!(out(&st).is_empty());
        keep(&st, &digest("two"), "Anzi alle 10").unwrap(); assert_eq!(out(&st).len(), 1);
    }
    #[test]
    fn silence_is_told_once_and_old_keys_expire() {
        let st = store(); add(&st, "chiedi a Claude i voli", "one").unwrap();
        late(&st, now() + LATE_MS - 60_000).unwrap(); assert!(out(&st).is_empty());
        for _ in 0..2 { late(&st, now() + LATE_MS + 60_000).unwrap() }
        assert_eq!(out(&st).len(), 1);
        let mut l = tasks(&st).unwrap(); l[0]["at"] = json!(now() - KEEP_MS - 1); st.dash_save(SETTING, &json!(l)).unwrap();
        assert_eq!(keep(&st, &digest("one"), "tardi").unwrap(), None);
        settle(&st, &out(&st)[0]["id"], false).unwrap(); assert!(tasks(&st).unwrap().is_empty());
    }
    #[test]
    fn the_longest_answer_fits_one_message() {
        let st = store(); add(&st, &"è".repeat(500), "one").unwrap();
        update(&st, |l| l[0]["url"] = json!(format!("https://claude.ai/code/session_{}", "x".repeat(60)))).unwrap();
        keep(&st, &digest("one"), &"a".repeat(ROOM)).unwrap();
        assert!(crate::command_engine::PREFIX.len() + out(&st)[0]["text"].as_str().unwrap().len() <= 5000);
    }
}
