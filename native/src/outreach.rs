//! Bea writing first to a contact. Only chats the owner put on "risponde", only
//! when the last exchange is over, and never twice without an answer. The model
//! judges whether there is a reason; this file decides whether it may be sent.
use crate::{App, rhythm::Row, store::Store};
use anyhow::{Result, ensure};
use chrono::Timelike;
use diesel::{QueryableByName, RunQueryDsl, sql_query, sql_types::{BigInt, Text}};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, atomic::Ordering};
use whatsapp_rust::prelude::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// Until then it is still the same conversation, and answering is autopilot's job.
const OVER: i64 = 20 * HOUR;

#[derive(QueryableByName)]
struct Grant { #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] payload: String }
#[derive(QueryableByName)]
struct Count { #[diesel(sql_type=BigInt)] n: i64 }

fn policies(st: &Store) -> Result<Vec<(String, Value)>> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT chat,payload FROM conversation_policies ORDER BY chat").load::<Grant>(&mut *c)?.into_iter()
        .filter_map(|r| Some((r.chat, serde_json::from_str::<Value>(&r.payload).ok()?))).collect())
}
fn grants_first_message(chat: &str, p: &Value) -> bool {
    crate::autopilot::private_chat(chat) && crate::contact_profile::level(p, false) == "risponde" && p["allow_freeform"] == true
        && p["scope"].as_str().is_some_and(|v| !v.trim().is_empty())
}
/// Chats where the owner already lets Bea answer alone.
pub fn authorised(st: &Store) -> Result<Vec<(String, Value)>> {
    Ok(policies(st)?.into_iter().filter(|(chat, p)| grants_first_message(chat, p)).collect())
}
/// How many chats are at each level, for the log. No names, no numbers.
pub fn grants(st: &Store) -> Result<Value> {
    let (mut risponde, mut fixed, mut propone, mut suspended) = (0, 0, 0, 0);
    for (chat, p) in policies(st)? {
        match crate::contact_profile::level(&p, crate::autopilot::group_chat(&chat)) {
            "risponde" if p["allow_freeform"] == true => risponde += 1,
            "risponde" => fixed += 1,
            "propone" => propone += 1,
            _ if p["mode"] == "automatic" => suspended += 1,
            _ => {}
        }
    }
    Ok(json!({"risponde":risponde,"fixed_replies":fixed,"propone":propone,"automatic_suspended":suspended,"paused":st.pause()?}))
}

/// What the archive says about writing first here: None when it is not the moment.
fn moment(rows: &[Row], now: chrono::DateTime<chrono_tz::Tz>) -> Option<String> {
    let last = rows.last()?;
    let silence = now.timestamp_millis() - last.ms;
    // Bea spoke last: whoever got no answer does not insist.
    if silence < OVER || last.own != 0 && last.auto != 0 { return None }
    let at = |ms: i64| chrono::DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&now.timezone()));
    let mine = rows.iter().filter(|r| r.own != 0 && r.auto == 0).filter_map(|r| at(r.ms)).collect::<Vec<_>>();
    if mine.len() < 5 { return None }
    // An hour at which the owner does write to this person.
    let near = mine.iter().filter(|t| { let d = (t.hour() as i64 - now.hour() as i64).abs(); d.min(24 - d) <= 1 }).count();
    if near < 2 { return None }
    let mut days = rows.iter().map(|r| r.ms / DAY).collect::<Vec<_>>();
    days.dedup();
    let mut gaps = days.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    gaps.sort_unstable();
    let usual = gaps.get(gaps.len() / 2).map_or("unknown".to_owned(), |g| format!("every {g} days"));
    Some(format!("LAST EXCHANGE: {:.1} days ago, last word from {}. They usually write to each other {usual}.", silence as f64 / DAY as f64, if last.own != 0 { "TU" } else { "LORO" }))
}
/// The owner still has something to decide in this chat.
fn left_to_owner(st: &Store, chat: &str, ctx: &Value) -> Result<bool> {
    if crate::brain::asks_if_bot(ctx) { return Ok(true) }
    let Some(id) = ctx["reply_to"].as_str() else { return Ok(false) };
    let mut c = st.read()?;
    Ok(sql_query("SELECT COUNT(*) AS n FROM auto_reply_events WHERE chat=? AND message_id=? AND state IN ('draft_ready','needs_owner')").bind::<Text, _>(chat).bind::<Text, _>(id).get_result::<Count>(&mut *c)?.n > 0)
}
/// Bea's opinion on one chat, with what is needed to act on it. Sends nothing.
pub async fn consider(s: &App, chat: &str, p: &Value) -> Result<(Value, Value, Vec<Value>)> {
    let now = chrono::Utc::now().with_timezone(&crate::companion::zone(&s.store));
    let rows = { let mut c = s.store.read()?; crate::rhythm::recent(&mut c, chat, "")? };
    let Some(mut why) = moment(&rows, now) else { return Ok((json!({"decision":"not_now"}), Value::Null, vec![])) };
    let ctx = s.store.conversation(chat, 60)?;
    if left_to_owner(&s.store, chat, &ctx)? || crate::stop_signals::matches(p, ctx["messages"][0]["content"].as_str().unwrap_or(""), ctx["messages"][0]["media_type"].as_str().unwrap_or("")) {
        return Ok((json!({"decision":"not_now"}), Value::Null, vec![]))
    }
    for v in crate::proactive::open_loops(&s.store, now.timestamp_millis())?.iter().filter(|v| v["chat_jid"] == chat && v["to_confirm"] != true && v["state"] != "dismissed") {
        match v["kind"].as_str() {
            Some("silent") => why += &format!("\nQUESTION OF THE OWNER WITHOUT AN ANSWER: {}", v["title"].as_str().unwrap_or("")),
            Some("owed") => why += &format!("\nTHEY OWE THE OWNER: {}", v["title"].as_str().unwrap_or("")),
            _ => {}
        }
    }
    let memory = crate::context_engine::approved_memory(s, chat, &ctx).await?;
    let out = crate::brain::start(s, p, &ctx, &memory, &why).await?;
    Ok((out, ctx["context_fingerprint"].clone(), memory))
}
fn permitted(s: &App, chat: &str, p: &Value) -> Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    ensure!(crate::autopilot::enabled() && crate::allow_write(s).is_ok() && !s.store.pause()?, "writes paused");
    ensure!(s.store.policy(chat)? == *p && grants_first_message(chat, p) && crate::global_mode::permits_chat(&s.store, "messages", chat)
        && crate::policy_window::allows(&p["active_window"], now), "policy changed");
    ensure!(s.store.owner_hold(chat)? <= now, "owner active");
    Ok(())
}
async fn deliver(s: &Arc<App>, chat: &str, p: &Value, fp: &Value, memory: &[Value], text: &str) -> Result<bool> {
    let ready = || -> Result<()> {
        permitted(s, chat, p)?;
        ensure!(s.store.context_matches(chat, fp)? && crate::context_engine::grants_current(&s.store, chat, memory), "stale context");
        Ok(())
    };
    ready()?;
    crate::rhythm::before_next(s, chat, text).await;
    if let Err(e) = ready() { crate::rhythm::stop_typing(s, chat).await; return Err(e) }
    // Bound to the state of the chat: the same silence can be broken only once.
    let id = format!("auto-start-{:x}", Sha256::digest(format!("{chat}\0{fp}").as_bytes()));
    let jid: whatsapp_rust::Jid = chat.parse().map_err(|_| anyhow::anyhow!("invalid chat"))?;
    ensure!(s.store.claim_bound(&id, &crate::store::fingerprint("first_message", &json!({"chat":chat,"context":fp,"text":text})))?, "already written");
    // Nothing is awaited between this check and the dispatch.
    if let Err(e) = ready() { s.store.finish(&id, "blocked_before_dispatch", "")?; crate::rhythm::stop_typing(s, chat).await; return Err(e) }
    let sent = tokio::time::timeout(std::time::Duration::from_secs(30), s.client.send_message(jid, wa::Message::text(text))).await;
    let (state, remote) = match sent { Ok(Ok(r)) => ("accepted", r.message_id.to_string()), _ => ("unknown_no_retry", String::new()) };
    s.store.finish(&id, state, &remote)?;
    if state == "accepted" { if let Some(own) = s.client.pn().or_else(|| s.client.lid()) {
        let _ = s.store.ingest(crate::store::Message { chat: chat.into(), id: remote.clone(), sender: own.to_string(), timestamp: chrono::Utc::now().timestamp_millis().to_string(), own: 1, text: text.into() });
    } }
    let now = chrono::Utc::now().timestamp_millis();
    { let mut c = s.store.0.lock()?;
      sql_query("INSERT OR IGNORE INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES(?,?,?,?,?,'started_by_bea',?,?)")
        .bind::<Text, _>(chat).bind::<Text, _>(&id).bind::<Text, _>(state).bind::<Text, _>(text).bind::<Text, _>(remote).bind::<BigInt, _>(now).bind::<BigInt, _>(now).execute(&mut *c)?; }
    crate::events::publish("decisions");
    Ok(state == "accepted")
}
fn key(chat: &str) -> String { format!("first:{chat}") }
fn due(st: &Store, chat: &str, now: i64) -> Result<bool> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT COUNT(*) AS n FROM open_loop_notes WHERE key=? AND next_ms>?").bind::<Text, _>(key(chat)).bind::<BigInt, _>(now).get_result::<Count>(&mut *c)?.n == 0)
}
/// One chat per turn, so people are not written to all at the same minute.
pub async fn turn(s: &Arc<App>) -> Result<bool> {
    if !crate::autopilot::enabled() || crate::allow_write(s).is_err() || !s.connected.load(Ordering::Acquire) || s.store.pause()? { return Ok(false) }
    let cfg = crate::organizer::settings(&s.store);
    let now = chrono::Utc::now().with_timezone(&crate::companion::zone(&s.store));
    if cfg["proactive"] != true || crate::companion::quiet(&cfg, now.hour() as u64) { return Ok(false) }
    let ms = now.timestamp_millis();
    for (chat, p) in authorised(&s.store)? {
        if !due(&s.store, &chat, ms)? || permitted(s, &chat, &p).is_err() || crate::organizer::owner_chat(&s.client, &chat) { continue }
        // Written first: a crash can lose a message, never repeat it.
        let later = |hours: f64| crate::proactive::note(&s.store, &key(&chat), &chat, "held", "", ms, ms + (hours * HOUR as f64) as i64);
        later(1.0)?;
        let (out, fp, memory) = consider(s, &chat, &p).await?;
        let text = out["message"].as_str().unwrap_or("");
        match out["decision"].as_str().unwrap_or("") {
            // Free: the archive alone said no.
            "not_now" => continue,
            "wait" => later(out["hours"].as_f64().unwrap_or(24.0))?,
            "write" => {
                later(24.0)?;
                // Something changed meanwhile: not a fault, just no longer the moment.
                let sent = match deliver(s, &chat, &p, &fp, &memory, text).await { Ok(v) => v, Err(_) => { later(1.0)?; false } };
                if sent { if let Some(own) = crate::companion::own_chat(s) {
                    let _ = crate::companion::say(s, &own, &format!("Ho scritto io a {}: «{text}»", s.store.memory_contact_name(&chat)?), &[]).await;
                } }
                return Ok(sent)
            }
            _ => {
                later(72.0)?;
                crate::companion::ask_owner(s, &chat, "", "", &json!({"question":"Vorrei scrivere io adesso, senza aspettare: ti sta bene?","draft":text}), fp.as_str().unwrap_or("")).await?;
            }
        }
        return Ok(true)
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    fn noon() -> chrono::DateTime<chrono_tz::Tz> { chrono_tz::Europe::Rome.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap() }
    /// The owner writes at noon every two days, `last` closes the list.
    fn rows(last: Row) -> Vec<Row> {
        let mut r = (2..9).rev().map(|i| Row { ms: noon().timestamp_millis() - i * 2 * DAY, own: 1, auto: 0 }).collect::<Vec<_>>();
        r.push(last); r
    }
    fn at(hours: i64, own: i32, auto: i32) -> Row { Row { ms: noon().timestamp_millis() - hours * HOUR, own, auto } }
    #[test]
    fn writes_first_only_when_the_exchange_is_over_and_the_hour_is_usual() {
        assert!(moment(&rows(at(30, 0, 0)), noon()).unwrap().contains("every 2 days"));
        assert!(moment(&rows(at(30, 1, 0)), noon()).is_some());
        assert!(moment(&rows(at(3, 0, 0)), noon()).is_none());
        assert!(moment(&rows(at(30, 0, 0)), noon() + chrono::Duration::hours(6)).is_none());
        assert!(moment(&[at(30, 0, 0)], noon()).is_none());
    }
    #[test]
    fn never_insists_without_an_answer() {
        assert!(moment(&rows(at(24 * 9, 1, 1)), noon()).is_none());
    }
    #[test]
    fn only_chats_that_answer_alone_are_written_to() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        for (chat, level) in [("1@lid", "risponde"), ("2@lid", "propone"), ("3@lid", "osserva"), ("4@lid", "risponde"), ("5@lid", "risponde")] {
            let rev = crate::assistant::hash(&st.policy(chat).unwrap()); st.set_person_level(chat, level, &rev).unwrap();
        }
        st.change_policy_checked("4@lid", &json!({"paused":true}), None).unwrap();
        { let mut c = st.0.lock().unwrap(); sql_query("UPDATE conversation_policies SET payload=json_set(payload,'$.expires_at','2020-01-01T00:00:00Z') WHERE chat='5@lid'").execute(&mut *c).unwrap(); }
        assert_eq!(authorised(&st).unwrap().into_iter().map(|(c, _)| c).collect::<Vec<_>>(), ["1@lid"]);
        let g = grants(&st).unwrap();
        assert_eq!((g["risponde"].as_i64(), g["propone"].as_i64(), g["automatic_suspended"].as_i64()), (Some(1), Some(1), Some(2)));
        assert!(!g.to_string().contains("@lid"));
    }
    #[test]
    fn a_considered_chat_waits_and_leaves_no_feedback() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        assert!(due(&st, "1@lid", 10).unwrap());
        crate::proactive::note(&st, &key("1@lid"), "1@lid", "held", "", 10, 50).unwrap();
        assert!(!due(&st, "1@lid", 20).unwrap() && due(&st, "1@lid", 60).unwrap());
        assert_eq!(crate::proactive::feedback(&st, 60).unwrap(), json!({}));
    }
    #[test]
    fn what_waits_for_the_owner_is_left_alone() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        let ctx = |t: &str| json!({"reply_to":"m","messages":[{"id":"m","is_from_me":false,"content":t}]});
        assert!(!left_to_owner(&st, "1@lid", &ctx("a dopo")).unwrap());
        assert!(left_to_owner(&st, "1@lid", &ctx("ma sei un bot?")).unwrap());
        { let mut c = st.0.lock().unwrap(); sql_query("INSERT INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES('1@lid','m','needs_owner','','','x',1,1)").execute(&mut *c).unwrap(); }
        assert!(left_to_owner(&st, "1@lid", &ctx("a dopo")).unwrap());
    }
}
