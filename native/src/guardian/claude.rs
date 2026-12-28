//! The last resort: when a fault outlasts Ghost's own repairs, or it keeps restarting,
//! it calls Claude once. The call opens a session that looks for the cause and proposes
//! a fix; it can publish nothing. No fault, no call, no cost.
use super::problems::{Kind, lasted};
use anyhow::{Context, ensure};
use diesel::{QueryableByName, RunQueryDsl, sql_query, sql_types::{BigInt, Text}};
use serde_json::{Value, json};
use std::time::Duration;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// The same fault is not worth a second call before someone could have fixed it.
const SAME_REASON: i64 = 3 * DAY;
const PER_DAY: usize = 2;
const AFTER_REFUSAL: i64 = 6 * HOUR;
pub(crate) const NAME: &str = "CLAUDE_GUARDIAN";
const REPEATED: &str = "restarts_repeated";
pub(crate) const API: &str = "https://api.anthropic.com";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call { pub reason: String, pub at: i64, pub refused: bool }

/// Why Claude should be called now, if there is a reason.
pub(crate) fn due(open: &[(&'static Kind, i64)], restarts: &[i64], past: &[Call], now: i64) -> Option<&'static str> {
    if past.iter().any(|c| c.refused && now - c.at < AFTER_REFUSAL) { return None }
    let sent = || past.iter().filter(|c| !c.refused);
    if sent().filter(|c| now - c.at < DAY).count() >= PER_DAY { return None }
    let fresh = |reason: &str, since: i64| sent().filter(|c| c.reason == reason).all(|c| c.at < since && now - c.at >= SAME_REASON);
    if restarts.iter().filter(|t| now - **t < 6 * HOUR).count() >= 3 && fresh(REPEATED, now) { return Some(REPEATED) }
    open.iter().find(|(k, since)| k.call.is_some_and(|after| now - since >= after) && fresh(k.key, *since)).map(|(k, _)| k.key)
}
/// What Claude reads: codes, durations and counts. Never a name, a number or a message.
pub(crate) fn report(reason: &str, open: &[(&'static Kind, i64)], restarts: &[i64], failing: &[String], now: i64) -> String {
    let mut out = format!("reason: {reason}\nversion: {}\ncommit: {}\n", env!("CARGO_PKG_VERSION"), std::env::var("RAILWAY_GIT_COMMIT_SHA").unwrap_or_else(|_| "unknown".into()));
    for (k, since) in open { out += &format!("open: {} for {} (blocks replies: {})\n", k.key, lasted(now - since), k.blocks); }
    let recent = restarts.iter().filter(|t| now - **t < DAY).map(|t| format!("{} ago", lasted(now - t))).collect::<Vec<_>>();
    out += &format!("automatic restarts in the last day: {}{}\n", recent.len(), if recent.is_empty() { String::new() } else { format!(" ({})", recent.join(", ")) });
    if !failing.is_empty() { out += &format!("background jobs failing: {}\n", failing.join(", ")); }
    out
}

#[derive(QueryableByName)] struct Row { #[diesel(sql_type=Text)] details: String, #[diesel(sql_type=BigInt)] at_ms: i64 }
pub(crate) fn past(st: &crate::store::Store) -> anyhow::Result<Vec<Call>> {
    let rows = sql_query("SELECT details,at_ms FROM guardian_repairs WHERE kind='claude_call' ORDER BY seq DESC LIMIT 32").load::<Row>(&mut *st.read()?)?;
    Ok(rows.into_iter().map(|r| {
        let v = serde_json::from_str::<Value>(&r.details).unwrap_or_default();
        Call { reason: v["reason"].as_str().unwrap_or("").into(), at: r.at_ms / 1000, refused: v["state"] == "refused" }
    }).collect())
}
/// Written before the call: if Ghost dies halfway it does not call twice.
pub(crate) fn record(st: &crate::store::Store, reason: &str, now: i64) -> anyhow::Result<()> {
    let mut c = st.0.lock().map_err(|_| anyhow::anyhow!("store unavailable"))?;
    super::record_repair(&mut c, "claude_call", 1, &json!({"reason":reason,"state":"sent"}), now * 1000)
}
pub(crate) fn refused(st: &crate::store::Store, reason: &str, now: i64) -> anyhow::Result<()> {
    let mut c = st.0.lock().map_err(|_| anyhow::anyhow!("store unavailable"))?;
    sql_query("UPDATE guardian_repairs SET details=? WHERE kind='claude_call' AND at_ms=?").bind::<Text, _>(json!({"reason":reason,"state":"refused"}).to_string()).bind::<BigInt, _>(now * 1000).execute(&mut *c)?;
    Ok(())
}

pub(crate) fn connected() -> bool { crate::credentials::pair(NAME).is_ok() }
/// The owner pastes the address Claude shows, or only its `trig_…` part.
pub(crate) fn routine(raw: &str) -> anyhow::Result<String> {
    let id = &raw[raw.find("trig_").context("missing routine")?..];
    let id = id.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
    ensure!((10..=80).contains(&id.len()), "invalid routine");
    Ok(id.into())
}
/// The link to the session. Ok also when the answer got lost on the way back: calling again could open a second session.
pub(crate) async fn post(base: &str, routine: &str, token: &str, text: &str) -> anyhow::Result<Option<String>> {
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(30)).build()?;
    let sent = client.post(format!("{base}/v1/claude_code/routines/{routine}/fire")).bearer_auth(token)
        .header("anthropic-version", "2023-06-01").header("anthropic-beta", "experimental-cc-routine-2026-04-01").json(&json!({"text":text})).send().await;
    match sent {
        Ok(r) if r.status().is_success() => Ok(r.json::<Value>().await.ok().and_then(|v| v["claude_code_session_url"].as_str().filter(|u| u.starts_with("https://claude.ai/") && u.len() <= 200).map(str::to_owned))),
        Ok(r) => anyhow::bail!("refused with {}", r.status().as_u16()),
        Err(e) if e.is_connect() || e.is_builder() => anyhow::bail!("not reachable"),
        Err(_) => Ok(None),
    }
}
/// A real call, so that "Collegato" means it works.
pub(crate) async fn verify(address: &str, token: &str) -> anyhow::Result<Value> {
    post(API, &routine(address)?, token, "reason: connection_test\nThe owner has just connected Ghost. There is no fault.\n").await?;
    Ok(json!({"verified":true,"claude_called":true}))
}
pub(crate) async fn call(s: std::sync::Arc<crate::App>, reason: &'static str, text: String, now: i64) {
    let Ok((id, token)) = crate::credentials::pair(NAME) else { return };
    let st = s.store.clone();
    if !tokio::task::spawn_blocking(move || record(&st, reason, now).is_ok()).await.unwrap_or(false) { return }
    let ok = post(API, &id, &token, &text).await.is_ok();
    crate::ops_log::emit("guardian", if ok { "claude_called" } else { "claude_refused" }, reason, 1, 0);
    if !ok { let st = s.store.clone(); let _ = tokio::task::spawn_blocking(move || refused(&st, reason, now)).await; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::problems::kind;
    const NOW: i64 = 10_000_000;
    fn open(key: &str, since: i64) -> Vec<(&'static Kind, i64)> { vec![(kind(key).unwrap(), since)] }
    fn sent(reason: &str, at: i64) -> Call { Call { reason: reason.into(), at, refused: false } }

    #[test]
    fn calls_only_when_her_own_repairs_were_not_enough() {
        assert_eq!(due(&[], &[], &[], NOW), None);
        assert_eq!(due(&open("whatsapp_disconnected", NOW - 1200), &[], &[], NOW), None);
        assert_eq!(due(&open("whatsapp_disconnected", NOW - 2 * HOUR), &[], &[], NOW), Some("whatsapp_disconnected"));
        // Only the owner can solve these: Claude would find nothing to fix.
        for key in ["whatsapp_logged_out", "disk_low", "calendar_unreachable"] { assert_eq!(due(&open(key, NOW - 30 * DAY), &[], &[], NOW), None); }
        assert_eq!(due(&[], &[NOW - 300, NOW - 200], &[], NOW), None);
        assert_eq!(due(&[], &[NOW - 300, NOW - 200, NOW - 100], &[], NOW), Some(REPEATED));
    }
    #[test]
    fn one_fault_is_one_call() {
        let o = open("whatsapp_disconnected", NOW - 30 * DAY);
        assert_eq!(due(&o, &[], &[sent("whatsapp_disconnected", NOW - 20 * DAY)], NOW), None);
        let again = open("whatsapp_disconnected", NOW - 2 * HOUR);
        assert_eq!(due(&again, &[], &[sent("whatsapp_disconnected", NOW - DAY - 1)], NOW), None);
        assert_eq!(due(&again, &[], &[sent("whatsapp_disconnected", NOW - 4 * DAY)], NOW), Some("whatsapp_disconnected"));
    }
    #[test]
    fn never_more_than_two_a_day_and_a_refusal_waits() {
        let o = open("whatsapp_disconnected", NOW - 2 * HOUR);
        assert_eq!(due(&o, &[], &[sent("backup_stale", NOW - 60)], NOW), Some("whatsapp_disconnected"));
        assert_eq!(due(&o, &[], &[sent("backup_stale", NOW - 60), sent("messages_dropped", NOW - 90)], NOW), None);
        let no = |at| Call { reason: "whatsapp_disconnected".into(), at, refused: true };
        assert_eq!(due(&o, &[], &[no(NOW - 60)], NOW), None);
        assert_eq!(due(&o, &[], &[no(NOW - 7 * HOUR)], NOW), Some("whatsapp_disconnected"));
    }
    #[test]
    fn a_call_is_remembered_before_it_leaves() {
        let st = crate::store::Store::open(std::path::Path::new(":memory:")).unwrap();
        super::super::init(&mut st.0.lock().unwrap()).unwrap();
        record(&st, "backup_stale", NOW).unwrap();
        assert_eq!(past(&st).unwrap(), [sent("backup_stale", NOW)]);
        refused(&st, "backup_stale", NOW).unwrap();
        assert!(past(&st).unwrap()[0].refused);
    }
    #[test]
    fn takes_the_address_as_claude_shows_it() {
        for raw in ["trig_01ABCdef234", "https://api.anthropic.com/v1/claude_code/routines/trig_01ABCdef234/fire", " trig_01ABCdef234 "] { assert_eq!(routine(raw).unwrap(), "trig_01ABCdef234"); }
        for raw in ["", "trig_", "https://example.invalid/"] { assert!(routine(raw).is_err()); }
    }
    #[test]
    fn the_report_holds_codes_only() {
        let t = report("whatsapp_disconnected", &open("whatsapp_disconnected", NOW - 2 * HOUR), &[NOW - HOUR], &["style_training".into()], NOW);
        assert!(t.contains("open: whatsapp_disconnected for 2 ore (blocks replies: true)") && t.contains("last day: 1") && t.contains("style_training"));
    }
    #[tokio::test]
    async fn sends_the_request_claude_documents() {
        use axum::{Router, http::{HeaderMap, StatusCode}, routing::post as route, extract::Path, Json};
        let app = Router::new().route("/v1/claude_code/routines/{id}/fire", route(|Path(id): Path<String>, h: HeaderMap, Json(b): Json<Value>| async move {
            if id == "trig_01ABCdef234" && h["authorization"] == "Bearer fixture" && h.contains_key("anthropic-version") && b["text"] == "hello" { (StatusCode::OK, Json(json!({"claude_code_session_url":"https://claude.ai/code/session_1"}))) } else { (StatusCode::UNAUTHORIZED, Json(Value::Null)) }
        }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        assert_eq!(post(&base, "trig_01ABCdef234", "fixture", "hello").await.unwrap().unwrap(), "https://claude.ai/code/session_1");
        assert!(post(&base, "trig_01ABCdef234", "wrong", "hello").await.is_err());
        assert!(post("http://127.0.0.1:1", "trig_01ABCdef234", "fixture", "hello").await.is_err());
    }
}
