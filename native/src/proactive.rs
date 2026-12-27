//! Open loops: who is waiting for the owner, who owes the owner something, what
//! is about to expire, what is coming (anticipate.rs). Loops are derived from messages and commitments every time,
//! so an answered chat or a finished commitment disappears by itself. The only
//! stored state is what the owner was already told or asked to drop.
use crate::{App, guardian::Outcome, store::Store};
use anyhow::{Context, Result, ensure};
use diesel::{Connection, QueryableByName, RunQueryDsl, SqliteConnection, sql_query, sql_types::{BigInt, Integer, Text}};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::Ordering}, time::Duration};

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// Give the owner time to answer alone before calling a message unanswered.
const UNANSWERED_AFTER: i64 = 2 * HOUR;
const SILENT_AFTER: i64 = 2 * DAY;
/// Older conversations are history, not something left open.
const CHAT_HORIZON: i64 = 14 * DAY;

pub fn init(c: &mut SqliteConnection) -> Result<()> {
    sql_query("CREATE TABLE IF NOT EXISTS open_loop_notes(key TEXT PRIMARY KEY,chat TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('told','held','dismissed','useful')),message_id TEXT NOT NULL DEFAULT '',at_ms INTEGER NOT NULL,next_ms INTEGER NOT NULL DEFAULT 0)").execute(c)?;
    let old = sql_query("SELECT COUNT(*) AS n FROM sqlite_master WHERE type='table' AND name='v18_initiative'").get_result::<Count>(c)?.n;
    if old > 0 {
        // Keep what the owner had already dropped, then remove the replaced table.
        c.transaction::<_, anyhow::Error, _>(|c| {
            sql_query("INSERT OR IGNORE INTO open_loop_notes(key,chat,state,at_ms) SELECT 'owed:'||work_id||':'||due,chat,'dismissed',discovered_ms FROM v18_initiative WHERE state='dismissed'").execute(c)?;
            sql_query("DROP TABLE v18_initiative").execute(c)?;
            Ok(())
        })?;
    }
    Ok(())
}

#[derive(QueryableByName)]
struct Count { #[diesel(sql_type=BigInt)] n: i64 }
#[derive(QueryableByName)]
struct Work {
    #[diesel(sql_type=Text)] id: String,
    #[diesel(sql_type=Text)] chat: String,
    #[diesel(sql_type=Text)] payload: String,
    #[diesel(sql_type=BigInt)] updated_ms: i64,
    #[diesel(sql_type=Integer)] replied: i32,
}
#[derive(QueryableByName)]
struct Last {
    #[diesel(sql_type=Text)] chat: String,
    #[diesel(sql_type=Text)] id: String,
    #[diesel(sql_type=Text)] text: String,
    #[diesel(sql_type=BigInt)] ms: i64,
    #[diesel(sql_type=Integer)] own: i32,
    #[diesel(sql_type=Text)] media: String,
    #[diesel(sql_type=Text)] task: String,
}
#[derive(QueryableByName)]
struct Note {
    #[diesel(sql_type=Text)] key: String,
    #[diesel(sql_type=Text)] state: String,
    #[diesel(sql_type=BigInt)] at_ms: i64,
    #[diesel(sql_type=BigInt)] next_ms: i64,
}

fn stamp(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.timestamp_millis())
}
fn iso(ms: i64) -> Value {
    chrono::DateTime::from_timestamp_millis(ms).map_or(Value::Null, |t| json!(t.to_rfc3339()))
}

fn work_loop(r: Work, now: i64) -> Result<Option<Value>> {
    let d: Value = serde_json::from_str(&r.payload)?;
    let title = d["title"].as_str().unwrap_or("").chars().take(512).collect::<String>();
    if title.trim().is_empty() { return Ok(None) }
    let (state, theirs) = (d["state"].as_str().unwrap_or(""), d["owner"] == "them");
    let item = |kind: &str, key: String, at: i64, urgent: bool| Some(json!({
        "key":key,"kind":kind,"chat_jid":r.chat,"title":title,"at":iso(at),"at_ms":at,"urgent":urgent,
        "work_id":r.id,"revision":r.updated_ms,"to_confirm":state=="proposed"}));
    if let Some(at) = stamp(&d["remind_at"]).filter(|at| *at <= now && *at > now - 7 * DAY) {
        if d["cancel_on_reply"] != true || r.replied == 0 {
            return Ok(item("reminder", format!("reminder:{}:{}", r.id, d["remind_at"].as_str().unwrap_or("")), at, true));
        }
    }
    let raw = d["due_at"].as_str().unwrap_or("");
    Ok(match stamp(&d["due_at"]) {
        Some(due) if theirs => if due <= now { item("owed", format!("owed:{}:{raw}", r.id), due, false) } else { None },
        // One warning before the deadline, one after it.
        Some(due) if due <= now => item("late", format!("late:{}:{raw}", r.id), due, false),
        Some(due) if due <= now + DAY => item("due", format!("due:{}:{raw}", r.id), due, due <= now + 2 * HOUR),
        Some(_) => None,
        None if state == "snoozed" => None,
        None if theirs => if r.updated_ms <= now - SILENT_AFTER { item("owed", format!("owed:{}:", r.id), r.updated_ms, false) } else { None },
        None => item("promise", format!("promise:{}", r.id), r.updated_ms, false),
    })
}

fn chat_loop(r: Last, now: i64) -> Option<Value> {
    if r.ms > now || r.ms < now - CHAT_HORIZON || matches!(r.task.as_str(), "done" | "skip") || r.text.starts_with(crate::corrections::DELETED) { return None }
    let text = r.text.chars().take(400).collect::<String>();
    let secret = crate::memory_backfill::credential_hint(&r.text);
    let kind = if r.own == 0 {
        let class = crate::triage::classify(&r.text, &r.media, (!r.task.is_empty()).then_some(r.task.as_str())).0;
        if r.ms > now - UNANSWERED_AFTER || matches!(class, "acknowledgment" | "handled") { return None }
        "unanswered"
    } else {
        if r.ms > now - SILENT_AFTER || !r.text.contains('?') { return None }
        "silent"
    };
    Some(json!({"key":format!("{kind}:{}:{}",r.chat,r.id),"kind":kind,"chat_jid":r.chat,"message_id":r.id,
        "title":if secret{"[contenuto riservato]".into()}else if text.trim().is_empty(){format!("[{}]",r.media)}else{text},
        "at":iso(r.ms),"at_ms":r.ms,"urgent":false,"to_confirm":false}))
}

/// Every loop that is open right now, most pressing first. No cap on how many.
pub fn open_loops(st: &Store, now: i64) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    {
        let mut c = st.read()?;
        let work = sql_query("SELECT r.id,r.chat,r.payload,r.updated_ms,CASE WHEN EXISTS(SELECT 1 FROM messages src JOIN messages ans ON ans.chat=src.chat AND ans.own=0 AND CAST(ans.timestamp AS INTEGER)>CAST(src.timestamp AS INTEGER) WHERE src.chat=r.chat AND src.id=json_extract(r.payload,'$.source_message_id') AND src.own<>0) THEN 1 ELSE 0 END AS replied FROM records r WHERE r.kind='work' AND json_extract(r.payload,'$.state') IN ('open','waiting','snoozed','proposed')").load::<Work>(&mut *c)?;
        for r in work { if let Some(v) = work_loop(r, now)? { out.push(v) } }
        let last = sql_query("SELECT m.chat,m.id,m.text,(CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END) AS ms,m.own,COALESCE(x.media_type,'') AS media,COALESCE(t.state,'') AS task FROM (SELECT DISTINCT chat FROM messages) j JOIN messages m ON m.rowid=(SELECT z.rowid FROM messages z WHERE z.chat=j.chat ORDER BY (CASE WHEN CAST(z.timestamp AS INTEGER)<100000000000 THEN CAST(z.timestamp AS INTEGER)*1000 ELSE CAST(z.timestamp AS INTEGER) END) DESC,z.own DESC,z.rowid DESC LIMIT 1) LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id LEFT JOIN conversation_tasks t ON t.chat=m.chat AND t.message_id=m.id").load::<Last>(&mut *c)?;
        out.extend(last.into_iter().filter(|r| crate::autopilot::private_chat(&r.chat)).filter_map(|r| chat_loop(r, now)));
    }
    let zone = crate::companion::zone(st);
    if let Some(t) = chrono::DateTime::from_timestamp_millis(now) { out.extend(crate::anticipate::birthdays(st, t.with_timezone(&zone))?) }
    let open = out.iter().filter(|v| matches!(v["kind"].as_str(), Some("unanswered" | "silent"))).filter_map(|v| v["chat_jid"].as_str().map(str::to_owned)).collect::<HashSet<_>>();
    out.extend(crate::anticipate::quiet(st, now, &open)?);
    for v in out.iter_mut().filter(|v| v["person"].is_null() && (v["kind"] != "birthday" || v["chat_jid"] != "")) { v["person"] = json!(st.memory_contact_name(v["chat_jid"].as_str().unwrap_or(""))?) }
    mark(st, &mut out)?;
    out.sort_by_key(|v| (v["urgent"] != true, if matches!(v["kind"].as_str(), Some("unanswered" | "silent" | "quiet")) { 1 } else { 0 }, -v["at_ms"].as_i64().unwrap_or(0)));
    Ok(out)
}
/// Unread mail as open loops. No consent, or Gmail unreachable: simply none.
pub async fn mail_loops(s: &App) -> Result<Vec<Value>> {
    if crate::plugins::allows(&s.store, "gmail", crate::plugins::Place::Owner, &[]) != crate::plugins::Access::Full { return Ok(vec![]) }
    let mut out = crate::gmail::unread(&s.calendar).await.map(|m| crate::gmail::loops(&m)).unwrap_or_default();
    mark(&s.store, &mut out)?;
    out.retain(|v| !matches!(v["state"].as_str(), Some("dismissed" | "useful")));
    Ok(out)
}
/// Clashes and appointments to prepare, from the owner's calendar. No permission,
/// or no calendar: simply none.
pub async fn agenda_loops(s: &App) -> Result<Vec<Value>> {
    if crate::plugins::allows(&s.store, "calendar", crate::plugins::Place::Owner, &[]) != crate::plugins::Access::Full { return Ok(vec![]) }
    let agenda = crate::calendar::private_agenda(&s.calendar).await;
    let work = s.store.records("work", None, None, 1000)?;
    let mut out = crate::anticipate::from_agenda(&agenda, &work, chrono::Utc::now().with_timezone(&crate::companion::zone(&s.store)));
    for v in out.iter_mut().filter(|v| v["chat_jid"] != "") { v["person"] = json!(s.store.memory_contact_name(v["chat_jid"].as_str().unwrap_or(""))?) }
    mark(&s.store, &mut out)?;
    out.retain(|v| !matches!(v["state"].as_str(), Some("dismissed" | "useful")));
    Ok(out)
}
/// Said once is easily forgotten: a promise or a debt still open comes back, each
/// time after a silence as long as the time it has been open, never under three days.
fn again(v: &Value, told: i64) -> i64 {
    if !matches!(v["kind"].as_str(), Some("promise" | "owed" | "late")) { return 0 }
    told + (told - v["at_ms"].as_i64().unwrap_or(told)).max(3 * DAY)
}
/// Add what the owner was already told or asked to drop.
fn mark(st: &Store, loops: &mut [Value]) -> Result<()> {
    let notes = notes(st)?;
    for v in loops {
        if let Some(n) = notes.get(v["key"].as_str().unwrap_or("")) {
            v["state"] = json!(n.state); v["told_at"] = iso(n.at_ms); v["next_ms"] = json!(if matches!(n.state.as_str(), "told" | "useful") { again(v, n.at_ms) } else { n.next_ms });
        } else { v["state"] = json!("new") }
    }
    Ok(())
}
fn notes(st: &Store) -> Result<HashMap<String, Note>> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT key,state,at_ms,next_ms FROM open_loop_notes").load::<Note>(&mut *c)?.into_iter().map(|n| (n.key.clone(), n)).collect())
}
/// Loops worth thinking about now: new ones, or those whose time has come again.
pub fn pending(loops: &[Value], now: i64) -> Vec<Value> {
    loops.iter().filter(|v| { let next = v["next_ms"].as_i64().unwrap_or(0);
        v["state"] == "new" || v["state"] == "held" && next <= now || matches!(v["state"].as_str(), Some("told" | "useful")) && next > 0 && next <= now }).cloned().collect()
}
pub fn note(st: &Store, key: &str, chat: &str, state: &str, message_id: &str, now: i64, next: i64) -> Result<()> {
    ensure!(!key.is_empty() && key.len() <= 512, "invalid open loop");
    let mut c = st.0.lock()?;
    sql_query("INSERT INTO open_loop_notes(key,chat,state,message_id,at_ms,next_ms) VALUES(?,?,?,?,?,?) ON CONFLICT(key) DO UPDATE SET state=excluded.state,message_id=CASE WHEN excluded.message_id='' THEN open_loop_notes.message_id ELSE excluded.message_id END,at_ms=excluded.at_ms,next_ms=excluded.next_ms")
        .bind::<Text, _>(key).bind::<Text, _>(chat).bind::<Text, _>(state).bind::<Text, _>(message_id).bind::<BigInt, _>(now).bind::<BigInt, _>(next).execute(&mut *c)?;
    Ok(())
}
pub fn forget_note(st: &Store, key: &str) -> Result<()> {
    let mut c = st.0.lock()?;
    sql_query("DELETE FROM open_loop_notes WHERE key=?").bind::<Text, _>(key).execute(&mut *c)?;
    Ok(())
}
/// Things that live outside the archive: here Ghost only remembers what was decided.
fn outside(key: &str) -> bool { ["mail:", "conflict:", "event:"].iter().find_map(|p| key.strip_prefix(p)).is_some_and(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())) }
/// The owner acted on something Ghost had raised about this chat.
pub fn mark_useful(st: &Store, chat: &str) -> Result<()> {
    let mut c = st.0.lock()?;
    sql_query("UPDATE open_loop_notes SET state='useful' WHERE chat=? AND state='told' AND at_ms>CAST(unixepoch()*1000 AS INTEGER)-172800000").bind::<Text, _>(chat).execute(&mut *c)?;
    Ok(())
}
/// An emoji on one of Ghost's messages is the simplest possible feedback.
pub fn react(st: &Store, message_id: &str, emoji: &str) -> Result<usize> {
    let state = match emoji.trim_end_matches(|c: char| ('\u{1F3FB}'..='\u{1F3FF}').contains(&c) || c == '\u{FE0F}') {
        "👎" | "❌" | "🙄" | "😡" | "🚫" => "dismissed",
        "👍" | "❤" | "✅" | "🙏" | "👏" | "🔥" | "💪" => "useful",
        _ => return Ok(0),
    };
    if message_id.is_empty() { return Ok(0) }
    let mut c = st.0.lock()?;
    Ok(sql_query("UPDATE open_loop_notes SET state=? WHERE message_id=? AND state IN ('told','useful','dismissed')").bind::<Text, _>(state).bind::<Text, _>(message_id).execute(&mut *c)?)
}
/// What the owner found useful or not in the last month, by kind of loop.
pub fn feedback(st: &Store, now: i64) -> Result<Value> {
    #[derive(QueryableByName)]
    struct Row { #[diesel(sql_type=Text)] kind: String, #[diesel(sql_type=Text)] state: String, #[diesel(sql_type=BigInt)] n: i64 }
    let mut c = st.read()?;
    let rows = sql_query("SELECT substr(key,1,instr(key,':')-1) AS kind,state,COUNT(*) AS n FROM open_loop_notes WHERE at_ms>? AND state<>'held' GROUP BY kind,state ORDER BY kind,state").bind::<BigInt, _>(now - 30 * DAY).load::<Row>(&mut *c)?;
    let mut out = json!({});
    for r in rows { out[r.kind.as_str()][r.state.as_str()] = json!(r.n) }
    Ok(out)
}
pub fn status(st: &Store, outside: Vec<Value>, now: i64) -> Result<Value> {
    let loops = open_loops(st, now)?.into_iter().chain(outside).filter(|v| v["state"] != "dismissed" && v["kind"] != "event").collect::<Vec<_>>();
    Ok(json!({"loops":loops,"feedback":feedback(st,now)?,"paused":st.pause()?}))
}
pub fn dismiss(st: &Store, key: &str, now: i64) -> Result<Value> {
    if outside(key) { note(st, key, "", "dismissed", "", now, 0)?; return Ok(json!({"dismissed":true})) }
    let v = open_loops(st, now)?.into_iter().find(|v| v["key"] == key).context("open loop already closed")?;
    note(st, key, v["chat_jid"].as_str().unwrap_or(""), "dismissed", "", now, 0)?;
    Ok(json!({"dismissed":true}))
}
/// The owner says it is done: close the commitment, or the conversation.
pub fn complete(st: &Store, key: &str, now: i64) -> Result<Value> {
    // Ghost reads mail and never changes it: a handled one is only remembered here.
    if outside(key) { note(st, key, "", "useful", "", now, 0)?; return Ok(json!({"completed":true,"title":if key.starts_with("mail:") { "email" } else { "calendario" }})) }
    let v = open_loops(st, now)?.into_iter().find(|v| v["key"] == key).context("open loop already closed")?;
    let chat = v["chat_jid"].as_str().unwrap_or("");
    if let Some(id) = v["work_id"].as_str() { st.save_record("work", Some(id), json!({"state":"done"}))?; }
    else if let Some(id) = v["message_id"].as_str() { st.set_task(chat, id, "done", "")?; }
    note(st, key, chat, "useful", "", now, 0)?;
    Ok(json!({"completed":true,"title":v["title"],"person":v["person"]}))
}

pub async fn run(s: Arc<App>) {
    loop {
        if !s.client_running.load(Ordering::Acquire) { return }
        s.guardian.begin("proactive_shadow");
        let outcome = if !s.guardian.maintenance_allowed() { Outcome::Skipped } else {
            let spoke = crate::companion::speak(&s).await;
            let wrote = crate::outreach::turn(&s).await;
            if matches!(spoke, Ok(true)) || matches!(wrote, Ok(true)) { crate::events::publish("work") }
            if spoke.is_ok() && wrote.is_ok() { Outcome::Healthy } else { Outcome::Failed }
        };
        let delay: Duration = s.guardian.finish("proactive_shadow", outcome);
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn msg(st: &Store, chat: &str, id: &str, ms: i64, own: i32, text: &str) {
        let mut c = st.0.lock().unwrap();
        sql_query("INSERT INTO messages(chat,id,sender,timestamp,own,text) VALUES(?,?,?,?,?,?)").bind::<Text, _>(chat).bind::<Text, _>(id).bind::<Text, _>(chat).bind::<Text, _>(ms.to_string()).bind::<Integer, _>(own).bind::<Text, _>(text).execute(&mut *c).unwrap();
    }
    fn kinds(st: &Store, now: i64) -> Vec<String> { open_loops(st, now).unwrap().iter().map(|v| v["kind"].as_str().unwrap().to_owned()).collect() }

    #[test]
    fn unanswered_message_opens_and_a_reply_closes_it() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        msg(&st, "1@lid", "a", now - HOUR, 0, "Ci sei domani?");
        assert!(kinds(&st, now).is_empty());
        assert_eq!(kinds(&st, now + 2 * HOUR), ["unanswered"]);
        msg(&st, "1@lid", "b", now, 1, "Sì, a domani");
        assert!(kinds(&st, now + 3 * HOUR).is_empty());
    }
    #[test]
    fn thanks_groups_and_old_chats_are_not_open() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        msg(&st, "1@lid", "a", now - 5 * HOUR, 0, "Grazie!");
        msg(&st, "2@g.us", "a", now - 5 * HOUR, 0, "Chi viene?");
        msg(&st, "3@lid", "a", now - 20 * DAY, 0, "Ci sei?");
        assert!(kinds(&st, now).is_empty());
    }
    #[test]
    fn own_question_without_answer_becomes_silent() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        msg(&st, "1@lid", "a", now - 3 * DAY, 1, "Mi mandi il file?");
        msg(&st, "2@lid", "a", now - 3 * DAY, 1, "Ok a dopo");
        assert_eq!(kinds(&st, now), ["silent"]);
    }
    #[test]
    fn commitments_warn_before_and_after_the_deadline() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        let due = chrono::DateTime::from_timestamp_millis(now + 3 * HOUR).unwrap().to_rfc3339();
        let r = st.save_record("work", None, json!({"chat_jid":"1@lid","title":"Mandare il preventivo","owner":"me","state":"open","due_at":due})).unwrap();
        let first = open_loops(&st, now).unwrap(); assert_eq!(first[0]["kind"], "due"); assert_eq!(first[0]["urgent"], false);
        note(&st, first[0]["key"].as_str().unwrap(), "1@lid", "told", "", now, 0).unwrap();
        assert!(pending(&open_loops(&st, now).unwrap(), now).is_empty());
        let late = open_loops(&st, now + 4 * HOUR).unwrap(); assert_eq!(late[0]["kind"], "late"); assert_eq!(pending(&late, now).len(), 1);
        complete(&st, late[0]["key"].as_str().unwrap(), now + 4 * HOUR).unwrap();
        assert!(open_loops(&st, now + 4 * HOUR).unwrap().is_empty());
        assert_eq!(st.record("work", r["record_id"].as_str().unwrap()).unwrap()["data"]["state"], "done");
    }
    #[test]
    fn an_open_promise_comes_back_later_and_later_until_dropped() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        st.save_record("work", None, json!({"chat_jid":"1@lid","title":"Mandarle le foto","owner":"me","state":"open"})).unwrap();
        let ready = |at: i64| pending(&open_loops(&st, at).unwrap(), at).len();
        let key = open_loops(&st, now + HOUR).unwrap()[0]["key"].as_str().unwrap().to_owned();
        let tell = |at: i64| note(&st, &key, "1@lid", "told", "", at, 0).unwrap();
        tell(now + HOUR);
        assert_eq!((ready(now + 2 * DAY), ready(now + 4 * DAY)), (0, 1));
        tell(now + 10 * DAY);
        assert_eq!((ready(now + 19 * DAY), ready(now + 21 * DAY)), (0, 1));
        dismiss(&st, &key, now + 21 * DAY).unwrap();
        assert_eq!(ready(now + 90 * DAY), 0);
    }
    #[test]
    fn what_is_coming_joins_the_open_loops_and_can_be_dropped() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        for i in 0..10 { msg(&st, "1@lid", &format!("m{i}"), now - (8 + i) * DAY, 1, "ok") }
        st.save_record("memory", None, json!({"chat_jid":"2@lid","text":format!("Il compleanno è il {}", chrono::Utc::now().with_timezone(&chrono_tz::Europe::Rome).format("%d/%m"))})).unwrap();
        let mut k = kinds(&st, now); k.sort();
        assert_eq!(k, ["birthday", "quiet"]);
        for v in open_loops(&st, now).unwrap() { complete(&st, v["key"].as_str().unwrap(), now).unwrap(); }
        assert!(pending(&open_loops(&st, now).unwrap(), now).is_empty());
        dismiss(&st, "conflict:abc1", now).unwrap();
        assert_eq!(feedback(&st, now).unwrap()["conflict"]["dismissed"], 1);
    }
    #[test]
    fn reminder_is_urgent_and_waits_for_nobody() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        let at = chrono::DateTime::from_timestamp_millis(now - 1000).unwrap().to_rfc3339();
        st.save_record("work", None, json!({"title":"Chiamare il dentista","owner":"me","state":"open","remind_at":at})).unwrap();
        let v = open_loops(&st, now).unwrap(); assert_eq!(v[0]["kind"], "reminder"); assert_eq!(v[0]["urgent"], true);
    }
    #[test]
    fn dismissal_survives_restart_and_legacy_table_is_replaced() {
        let dir = tempfile::tempdir().unwrap(); let path = dir.path().join("loops.db"); let now = chrono::Utc::now().timestamp_millis();
        let id;
        {
            let st = Store::open(&path).unwrap();
            id = st.save_record("work", None, json!({"chat_jid":"1@lid","title":"Aspetto il contratto","owner":"them","state":"waiting","due_at":"2026-01-01T00:00:00Z"})).unwrap()["record_id"].as_str().unwrap().to_owned();
            let mut c = st.0.lock().unwrap();
            sql_query("CREATE TABLE v18_initiative(work_id TEXT PRIMARY KEY,chat TEXT NOT NULL,due TEXT NOT NULL,source_revision INTEGER NOT NULL,state TEXT NOT NULL,discovered_ms INTEGER NOT NULL)").execute(&mut *c).unwrap();
            sql_query("INSERT INTO v18_initiative VALUES(?,'1@lid','2026-01-01T00:00:00Z',1,'dismissed',1)").bind::<Text, _>(&id).execute(&mut *c).unwrap();
        }
        let st = Store::open(&path).unwrap();
        assert_eq!(open_loops(&st, now).unwrap()[0]["state"], "dismissed");
        assert!(status(&st, vec![], now).unwrap()["loops"].as_array().unwrap().is_empty());
        let mut c = st.0.lock().unwrap();
        assert_eq!(sql_query("SELECT COUNT(*) AS n FROM sqlite_master WHERE name='v18_initiative'").get_result::<Count>(&mut *c).unwrap().n, 0);
    }
    #[test]
    fn a_handled_mail_is_only_remembered_here() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        complete(&st, "mail:18c", now).unwrap(); dismiss(&st, "mail:18d", now).unwrap();
        assert!(complete(&st, "mail:", now).is_err() && dismiss(&st, "mail:a:b", now).is_err());
        let mut l = vec![json!({"key":"mail:18c"}), json!({"key":"mail:18d"}), json!({"key":"mail:18e"})];
        mark(&st, &mut l).unwrap();
        assert_eq!(l.iter().map(|v| v["state"].as_str().unwrap()).collect::<Vec<_>>(), ["useful", "dismissed", "new"]);
        assert_eq!(feedback(&st, now).unwrap()["mail"], json!({"useful":1,"dismissed":1}));
    }
    #[test]
    fn reactions_teach_what_is_useful() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis();
        note(&st, "silent:1@lid:a", "1@lid", "told", "ghost-1", now, 0).unwrap();
        assert_eq!(react(&st, "ghost-1", "👎🏻").unwrap(), 1);
        assert_eq!(feedback(&st, now).unwrap()["silent"]["dismissed"], 1);
        assert_eq!(react(&st, "ghost-1", "👍").unwrap(), 1);
        assert_eq!(feedback(&st, now).unwrap()["silent"]["useful"], 1);
        assert_eq!(react(&st, "ghost-1", "🤔").unwrap(), 0);
    }
}
