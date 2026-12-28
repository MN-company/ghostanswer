//! Ghost writing first to a contact. Only chats the owner put on "risponde", only
//! when the last exchange is over, and never twice without an answer. The model
//! judges whether there is a reason; this file decides what happens then: the owner
//! is asked, and only somebody the owner trusted by name, and still talks to, is
//! written to without asking.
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
/// Longer than this without both writing, and a message out of nowhere needs the owner's yes.
const IN_TOUCH: i64 = 21 * DAY;
/// Set by the owner for one person: Ghost may write first without asking.
pub const ALONE: &str = "writes_first";

#[derive(QueryableByName)]
struct Grant { #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] payload: String }
#[derive(QueryableByName)]
struct Count { #[diesel(sql_type=BigInt)] n: i64 }

pub(crate) fn policies(st: &Store) -> Result<Vec<(String, Value)>> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT chat,payload FROM conversation_policies ORDER BY chat").load::<Grant>(&mut *c)?.into_iter()
        .filter_map(|r| Some((r.chat, serde_json::from_str::<Value>(&r.payload).ok()?))).collect())
}
pub(crate) fn grants_first_message(chat: &str, p: &Value) -> bool {
    crate::autopilot::private_chat(chat) && crate::contact_profile::level(p, false) == "risponde" && p["allow_freeform"] == true
        && p["scope"].as_str().is_some_and(|v| !v.trim().is_empty())
}
/// Chats where the owner already lets Ghost answer alone.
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
    // Ghost spoke last: whoever got no answer does not insist.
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
/// Both wrote lately, the owner by hand: what Ghost sent is not the owner keeping in touch.
fn in_touch(rows: &[Row], now: i64) -> bool {
    let lately = |own: bool| rows.iter().any(|r| (r.own != 0) == own && r.auto == 0 && r.ms <= now && now - r.ms <= IN_TOUCH);
    lately(true) && lately(false)
}
fn alone(st: &Store, chat: &str, p: &Value, now: i64) -> Result<bool> {
    if p[ALONE] != true || !grants_first_message(chat, p) { return Ok(false) }
    let mut c = st.read()?;
    Ok(in_touch(&crate::rhythm::recent(&mut c, chat, "")?, now))
}
/// The question to the owner, with how long it has been when that is the point.
fn question(rows: &[Row], now: i64) -> String {
    if in_touch(rows, now) { return "Vorrei scrivere io adesso, senza aspettare: ti sta bene?".into() }
    let last = |own: bool| rows.iter().rev().find(|r| (r.own != 0) == own && r.auto == 0).map(|r| r.ms);
    match last(true).zip(last(false)) {
        Some((a, b)) => format!("Non vi scrivete da {} giorni. Vorrei scrivere io: ti sta bene?", (now - a.min(b)) / DAY),
        None => "Non vi scrivete da molto. Vorrei scrivere io: ti sta bene?".into(),
    }
}
/// Ghost has already raised this person with the owner: the answer is the owner's. A draft
/// still waits for "invia", or the owner was told about this chat in the last hours.
fn raised(st: &Store, own: &str, chat: &str, now: i64) -> Result<bool> {
    let ids = crate::anticipate::identities(st, chat);
    let focus = st.self_focus(own)?.and_then(|f| f["draft_id"].as_str().map(str::to_owned));
    let drafts = st.side_drafts(own)?.into_iter().map(|(id, _)| id).chain(focus).filter(|id| !id.is_empty());
    for id in drafts {
        if st.draft_status(&id, false).is_ok_and(|d| d["status"] == "pending" && ids.iter().any(|i| d["chat_jid"] == i.as_str())) { return Ok(true) }
    }
    let mut c = st.read()?;
    Ok(sql_query("SELECT COUNT(*) AS n FROM open_loop_notes WHERE chat IN (SELECT value FROM json_each(?)) AND state<>'held' AND at_ms>?")
        .bind::<Text, _>(json!(ids).to_string()).bind::<BigInt, _>(now - crate::self_context::DRAFT_TTL).get_result::<Count>(&mut *c)?.n > 0)
}
/// The owner still has something to decide in this chat.
fn left_to_owner(st: &Store, chat: &str, ctx: &Value) -> Result<bool> {
    if crate::brain::asks_if_bot(ctx) { return Ok(true) }
    let Some(id) = ctx["reply_to"].as_str() else { return Ok(false) };
    let mut c = st.read()?;
    Ok(sql_query("SELECT COUNT(*) AS n FROM auto_reply_events WHERE chat=? AND message_id=? AND state IN ('draft_ready','needs_owner')").bind::<Text, _>(chat).bind::<Text, _>(id).get_result::<Count>(&mut *c)?.n > 0)
}
/// Ghost's opinion on one chat, with what is needed to act on it. Sends nothing.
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
    ensure!(s.store.policy(chat)? == *p && grants_first_message(chat, p)
        && crate::policy_window::allows(&p["active_window"], now), "policy changed");
    ensure!(s.store.owner_hold(chat)? <= now, "owner active");
    if let Some(own) = crate::companion::own_chat(s) { ensure!(!raised(&s.store, &own, chat, now)?, "waiting for the owner"); }
    Ok(())
}
async fn deliver(s: &Arc<App>, chat: &str, p: &Value, fp: &Value, memory: &[Value], text: &str) -> Result<bool> {
    let ready = || -> Result<()> {
        permitted(s, chat, p)?;
        ensure!(alone(&s.store, chat, p, chrono::Utc::now().timestamp_millis())?, "owner not asked");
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
    let sent = tokio::time::timeout(std::time::Duration::from_secs(30), crate::disappearing::send(&s.store, &s.client, jid, wa::Message::text(text))).await;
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
            "write" if alone(&s.store, &chat, &p, chrono::Utc::now().timestamp_millis())? => {
                later(24.0)?;
                // Something changed meanwhile: not a fault, just no longer the moment.
                let sent = match deliver(s, &chat, &p, &fp, &memory, text).await { Ok(v) => v, Err(_) => { later(1.0)?; false } };
                eprintln!("v20_first outcome={}", if sent { "sent" } else { "stopped" });
                if sent { if let Some(own) = crate::companion::own_chat(s) {
                    let _ = crate::companion::say(s, &own, &format!("Ho scritto io a {}: «{text}»", s.store.memory_contact_name(&chat)?), &[]).await;
                } }
                return Ok(sent)
            }
            _ => {
                later(72.0)?;
                // While the model was thinking the owner may have written, or been asked already.
                if permitted(s, &chat, &p).is_err() || !s.store.context_matches(&chat, &fp)? { later(1.0)?; return Ok(false) }
                let question = { let mut c = s.store.read()?; question(&crate::rhythm::recent(&mut c, &chat, "")?, chrono::Utc::now().timestamp_millis()) };
                let asked = crate::companion::ask_owner(s, &chat, "", "", &json!({"question":question,"draft":text}), fp.as_str().unwrap_or("")).await?.is_some();
                eprintln!("v20_first outcome={}", if asked { "asked" } else { "not_delivered" });
                if !asked { later(1.0)?; }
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
    fn without_the_owners_word_or_recent_messages_ghost_asks() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        let (chat, now) = ("1@lid", chrono::Utc::now().timestamp_millis());
        let write = |id: &str, own: i32, days: i64| { st.ingest(crate::store::Message { chat: chat.into(), id: id.into(), sender: chat.into(), timestamp: (now - days * DAY).to_string(), own, text: "ciao".into() }).unwrap(); };
        let rev = || crate::assistant::hash(&st.policy(chat).unwrap());
        let free = || { let p = st.policy(chat).unwrap(); alone(&st, chat, &p, now).unwrap() };
        st.set_person_level(chat, "risponde", &rev()).unwrap();
        write("a", 1, 2); write("b", 0, 1);
        // Answering alone is not writing first alone.
        assert!(!free());
        st.save_person_settings(chat, &json!({ALONE:true}), &rev()).unwrap();
        assert!(free());
        // Only for a person, only with the owner's consent, and gone with the level.
        assert!(st.change_policy_checked("9@g.us", &json!({ALONE:true,"confirmed_by_user":true}), None).is_err());
        assert!(st.change_policy_checked("9@lid", &json!({ALONE:true}), None).is_err());
        st.set_person_level(chat, "propone", &rev()).unwrap();
        assert_eq!(st.set_person_level(chat, "risponde", &rev()).unwrap()[ALONE], false);
        assert!(!free());
    }
    #[test]
    fn in_touch_means_both_wrote_by_hand_in_three_weeks() {
        let now = noon().timestamp_millis();
        let r = |days: i64, own: i32, auto: i32| Row { ms: now - days * DAY, own, auto };
        assert!(in_touch(&[r(21, 1, 0), r(3, 0, 0)], now));
        for rows in [vec![], vec![r(22, 1, 0), r(3, 0, 0)], vec![r(3, 1, 0), r(22, 0, 0)], vec![r(40, 1, 0), r(2, 1, 1), r(1, 0, 0)]] { assert!(!in_touch(&rows, now)) }
        assert!(question(&[r(40, 1, 0), r(30, 0, 0)], now).contains("da 40 giorni"));
        assert!(!question(&[r(2, 1, 0), r(1, 0, 0)], now).contains("giorni"));
    }
    #[test]
    fn what_the_owner_was_asked_is_not_sent_meanwhile() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        let (own, now) = ("9@lid", chrono::Utc::now().timestamp_millis());
        let raised = |chat: &str| raised(&st, own, chat, now).unwrap();
        assert!(!raised("1@lid"));
        // The draft in front of the owner, and one waiting beside it.
        for (chat, side) in [("1@lid", false), ("2@lid", true)] {
            let id = st.prepare_for(chat, "", "", "ciao", "", crate::self_context::DRAFT_TTL).unwrap()["draft_id"].as_str().unwrap().to_owned();
            if side { st.stage_side_draft(own, &id, "fp", "side").unwrap(); st.self_preview_accepted(own, "Ghost — side").unwrap(); }
            else { st.set_self_focus(own, chat).unwrap(); st.stage_self_draft(own, chat, &id, "fp", "main").unwrap(); }
            assert!(raised(chat), "{chat}"); assert!(!raised("3@lid"));
            st.draft_status(&id, true).unwrap(); assert!(!raised(chat), "{chat}");
        }
        // Only told about, without a draft.
        crate::proactive::note(&st, "silent:4@lid:a", "4@lid", "told", "", now - HOUR, 0).unwrap();
        crate::proactive::note(&st, "silent:5@lid:a", "5@lid", "told", "", now - 13 * HOUR, 0).unwrap();
        crate::proactive::note(&st, &key("6@lid"), "6@lid", "held", "", now, 0).unwrap();
        assert!(raised("4@lid") && !raised("5@lid") && !raised("6@lid"));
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
