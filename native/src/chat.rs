//! The Chat page of the dashboard: the conversations in the archive, one of them
//! with who wrote each message and what Ghost decided there, and the owner's own words.
use crate::corrections::{AUTHOR, MS};
use crate::{App, store::Store};
use anyhow::{Context, Result, ensure};
use axum::http::StatusCode;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use diesel::{QueryableByName, RunQueryDsl, SqliteConnection, sql_query};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const PAGE: usize = 50;
/// People, and the groups the owner is in, as in the list of the people page.
const OPEN: &str = "(m.chat LIKE '%@lid' OR m.chat LIKE '%@s.whatsapp.net' OR (m.chat LIKE '%@g.us' AND m.chat IN (SELECT jid FROM group_directory)))";

#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type = Text)] id: String,
    #[diesel(sql_type = Text)] text: String,
    #[diesel(sql_type = Text)] media: String,
    #[diesel(sql_type = Text)] filename: String,
    #[diesel(sql_type = Text)] sender: String,
    #[diesel(sql_type = Text)] sender_name: String,
    #[diesel(sql_type = BigInt)] ms: i64,
    #[diesel(sql_type = Integer)] own: i32,
    #[diesel(sql_type = Integer)] author: i32,
    #[diesel(sql_type = Text)] request: String,
}
impl Row {
    fn value(&self, group: bool) -> Value {
        let who = match (self.own, self.author) { (0, _) => "contact", (_, 1) => "bea", (_, 2) => "asked", _ => "owner" };
        json!({"id":self.id,"text":self.text,"media":self.media,"filename":self.filename,"at_ms":self.ms,"who":who,
            "sender":if group && self.own == 0 { json!(if self.sender_name.is_empty() { number(&self.sender) } else { self.sender_name.clone() }) } else { Value::Null }})
    }
}
/// The name of someone who has none in the archive.
fn number(jid: &str) -> String {
    match jid.split_once('@') { Some((n, "s.whatsapp.net")) => format!("+{}", n.split(':').next().unwrap_or(n)), _ => "Contatto".into() }
}
/// Newest first; a message with neither words nor a file is not shown.
fn rows(c: &mut SqliteConnection, chat: &str, before: &str, n: usize) -> Result<Vec<Row>> {
    Ok(sql_query(format!("SELECT m.id,m.text,COALESCE(x.media_type,'') AS media,COALESCE(x.filename,'') AS filename,m.sender,COALESCE((SELECT NULLIF(name,'') FROM saved_contacts WHERE jid=m.sender),NULLIF(x.sender_name,''),(SELECT name FROM chat_names WHERE jid=m.sender),'') AS sender_name,{MS} AS ms,m.own,{AUTHOR} AS author,COALESCE((SELECT d.request_id FROM dispatch d WHERE m.own=1 AND d.remote_id=m.id AND d.remote_id<>'' LIMIT 1),'') AS request FROM messages m LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id WHERE m.chat=? AND (m.text<>'' OR COALESCE(x.media_type,'')<>'') AND (?='' OR ({MS},m.rowid)<(SELECT {MS},m.rowid FROM messages m WHERE m.chat=? AND m.id=?)) ORDER BY {MS} DESC,m.rowid DESC LIMIT ?"))
        .bind::<Text, _>(chat).bind::<Text, _>(before).bind::<Text, _>(chat).bind::<Text, _>(before).bind::<BigInt, _>(n as i64).load(c)?)
}
#[derive(QueryableByName)]
struct Known { #[diesel(sql_type = Text)] chat: String, #[diesel(sql_type = Nullable<Text>)] name: Option<String>, #[diesel(sql_type = Nullable<Text>)] pn: Option<String> }
/// Every conversation, the last one first. `count` grows as the owner asks for more.
pub fn list(st: &Store, a: &Value) -> Result<Value> {
    let query = a["query"].as_str().unwrap_or("").trim().to_lowercase();
    let count = a["count"].as_u64().map_or(PAGE, |n| (n as usize).max(1));
    let mut c = st.read()?;
    let mut known = sql_query(format!("WITH r AS (SELECT m.chat,MAX({MS}) AS ms FROM messages m WHERE {OPEN} GROUP BY m.chat) SELECT r.chat,p.pn,COALESCE((SELECT NULLIF(name,'') FROM saved_contacts WHERE jid=r.chat),(SELECT NULLIF(name,'') FROM saved_contacts WHERE jid IN (p.pn,p.lid)),(SELECT NULLIF(subject,'') FROM group_directory WHERE jid=r.chat),(SELECT NULLIF(name,'') FROM chat_names WHERE jid=r.chat),(SELECT NULLIF(name,'') FROM chat_names WHERE jid IN (p.pn,p.lid))) AS name FROM r LEFT JOIN people p ON p.pn=r.chat OR p.lid=r.chat ORDER BY r.ms DESC,r.chat"))
        .load::<Known>(&mut *c)?;
    let name = |k: &Known| k.name.clone().unwrap_or_else(|| if k.chat.ends_with("@g.us") { "Gruppo".into() } else { number(k.pn.as_deref().unwrap_or(&k.chat)) });
    if !query.is_empty() { known.retain(|k| name(k).to_lowercase().contains(&query)) }
    let more = known.len() > count;
    known.truncate(count);
    let chats = known.iter().map(|k| {
        let last = rows(&mut c, &k.chat, "", 1)?.pop();
        Ok(json!({"jid":k.chat,"name":name(k),"last":last.map(|m| m.value(k.chat.ends_with("@g.us")))}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!({"chats":chats,"more":more}))
}
#[derive(QueryableByName)]
struct Event { #[diesel(sql_type = Text)] mid: String, #[diesel(sql_type = Text)] state: String, #[diesel(sql_type = Text)] reason: String, #[diesel(sql_type = Text)] remote: String, #[diesel(sql_type = Nullable<Text>)] text: Option<String>, #[diesel(sql_type = Text)] media: String }
/// One stretch of a conversation, oldest first, ending just before the message `before`.
pub fn messages(st: &Store, chat: &str, before: &str) -> Result<Value> {
    let mut c = st.read()?;
    let mut page = rows(&mut c, chat, before, PAGE + 1)?;
    let more = page.len() > PAGE;
    page.truncate(PAGE);
    page.reverse();
    // Ghost's answer comes after the message, so the events of these messages start here.
    let from = page.first().map_or(i64::MAX, |m| m.ms - 60_000);
    let events = sql_query("SELECT e.message_id AS mid,e.state,e.reason,e.remote,m.text,COALESCE(x.media_type,'') AS media FROM auto_reply_events e LEFT JOIN messages m ON m.chat=e.chat AND m.id=e.message_id LEFT JOIN message_meta x ON x.chat=e.chat AND x.id=e.message_id WHERE e.chat=? AND e.updated_ms>=?")
        .bind::<Text, _>(chat).bind::<BigInt, _>(from).load::<Event>(&mut *c)?;
    let by_mid = events.iter().map(|e| (e.mid.as_str(), e)).collect::<HashMap<_, _>>();
    let by_remote = events.iter().filter(|e| !e.remote.is_empty()).map(|e| (e.remote.as_str(), e)).collect::<HashMap<_, _>>();
    // One answer can be several messages: the others share the first part of the request id.
    let by_request = events.iter().map(|e| (crate::live_queue::dispatch_id(chat, &e.mid), e)).collect::<HashMap<_, _>>();
    let group = chat.ends_with("@g.us");
    let items = page.iter().map(|m| {
        let mut v = m.value(group);
        let event = if m.own == 0 { by_mid.get(m.id.as_str()) } else if m.author == 1 { by_remote.get(m.id.as_str()).or_else(|| by_request.get(m.request.get(..69)?)) } else { None };
        if let Some(e) = event {
            v["decision"] = json!({"mid":e.mid,"state":e.state,"reason":e.reason,"to":e.text.as_ref().map(|t| json!({"text":t.chars().take(200).collect::<String>(),"media":e.media}))});
        }
        v
    }).collect::<Vec<_>>();
    Ok(json!({"messages":items,"more":more}))
}
/// Why the owner cannot write here now, if so.
fn closed(s: &App, chat: &str) -> Result<Option<&'static str>> {
    let known = sql_query(format!("SELECT m.chat,NULL AS name,NULL AS pn FROM messages m WHERE m.chat=? AND {OPEN} LIMIT 1")).bind::<Text, _>(chat).load::<Known>(&mut *s.store.read()?)?;
    if known.is_empty() { return Ok(Some("unknown")) }
    // Ghost answers there: what the owner writes is a command, and only the phone gives one.
    if crate::organizer::owner_chat(&s.client, chat) { return Ok(Some("self")) }
    Ok(match crate::allow_write(s) { Ok(()) => None, Err(StatusCode::SERVICE_UNAVAILABLE) => Some("offline"), Err(_) => Some("paused") })
}
/// The request ids the page made are kept apart from every other in the journal.
fn request(id: &str) -> String { format!("owner-{id}") }
/// `sent` are the messages of this page whose outcome it does not know yet.
pub fn open(s: &App, chat: &str, a: &Value) -> Result<Value> {
    let mut v = messages(&s.store, chat, a["before"].as_str().unwrap_or(""))?;
    v["closed"] = json!(closed(s, chat)?);
    let mut sent = json!({});
    for id in a["sent"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(d) = s.store.dispatch(&request(id))? { sent[id] = json!(d.state) }
    }
    v["sent"] = sent;
    Ok(v)
}
/// Words the owner typed on the page, to exactly one conversation of the archive.
/// An error means that nothing left; after the dispatch the answer is always a state.
pub async fn send(s: &Arc<App>, a: &Value) -> Result<Value> {
    ensure!(a["confirmed"] == true, "explicit send confirmation required");
    let chat = a["jid"].as_str().context("recipient required")?;
    let text = a["text"].as_str().context("message required")?;
    let id = a["request_id"].as_str().context("request required")?;
    if let Some(why) = closed(s, chat)? { return Ok(json!({"state":"not_sent","closed":why})) }
    let q = crate::Send { request_id: request(id), recipient: chat.into(), text: text.into(), mentioned_jids: None, quoted_message_id: None };
    match crate::deliver(s.clone(), q, true).await {
        Ok(v) if v["state"] == "blocked_before_dispatch" => Ok(json!({"state":"not_sent","closed":closed(s, chat)?})),
        Ok(v) => Ok(json!({"state":if v["state"] == "accepted" { "accepted" } else { "unknown_no_retry" }})),
        Err(StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE) => Ok(json!({"state":"not_sent","closed":closed(s, chat)?})),
        Err(StatusCode::BAD_REQUEST | StatusCode::CONFLICT) => anyhow::bail!("invalid message"),
        Err(_) => Ok(json!({"state":"unknown_no_retry"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHAT: &str = "390000000001@s.whatsapp.net";
    const GROUP: &str = "120000000000000001@g.us";
    fn sql(st: &Store, q: &str) { sql_query(q).execute(&mut *st.0.lock().unwrap()).unwrap(); }
    fn say(st: &Store, chat: &str, id: &str, ms: i64, own: i32, text: &str) {
        st.ingest(crate::store::Message { chat: chat.into(), id: id.into(), sender: if own == 1 { "me@lid".into() } else { "390000000002@s.whatsapp.net".into() }, timestamp: ms.to_string(), own, text: text.into() }).unwrap();
    }
    fn ids(v: &Value) -> Vec<&str> { v["messages"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect() }
    fn store() -> (Store, i64) { (Store::open(std::path::Path::new(":memory:")).unwrap(), chrono::Utc::now().timestamp_millis()) }

    #[test]
    fn the_page_says_who_wrote_and_what_ghost_decided() {
        let (st, t) = store();
        say(&st, CHAT, "in", t - 50_000, 0, "a che ora?");
        for (id, own, text) in [("g1", 1, "alle otto"), ("g2", 1, "va bene?"), ("asked", 1, "te lo confermo"), ("me", 1, "ci vediamo lì"), ("late", 0, "ok")] { say(&st, CHAT, id, t - 40_000, own, text); }
        let auto = crate::live_queue::dispatch_id(CHAT, "in");
        sql(&st, &format!("INSERT INTO dispatch(request_id,state,remote_id) VALUES('{auto}','accepted','g1'),('{auto}-2','accepted','g2'),('fixture-request-0001','accepted','asked')"));
        sql(&st, &format!("INSERT INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES('{CHAT}','in','accepted','alle otto','g1','',{t},{t}),('{CHAT}','late','skipped','','','no_response_needed',{t},{t})"));
        let v = messages(&st, CHAT, "").unwrap();
        // In the same instant the order is the one of arrival.
        assert_eq!(ids(&v), ["in", "g1", "g2", "asked", "me", "late"]);
        let m = v["messages"].as_array().unwrap();
        assert_eq!(m.iter().map(|m| m["who"].as_str().unwrap()).collect::<Vec<_>>(), ["contact", "bea", "bea", "asked", "owner", "contact"]);
        for i in [1, 2] { assert_eq!((m[i]["decision"]["mid"].as_str(), m[i]["decision"]["to"]["text"].as_str()), (Some("in"), Some("a che ora?"))); }
        assert_eq!(m[5]["decision"]["reason"], "no_response_needed");
        assert!(m[3]["decision"].is_null() && m[4]["decision"].is_null() && v["more"] == false);
        // The correction opens on exactly this decision.
        let one = crate::corrections::decisions(&st, &json!({"jid":CHAT,"mid":"in"})).unwrap();
        assert_eq!((one["items"].as_array().unwrap().len(), one["items"][0]["bea"].as_str()), (1, Some("alle otto")));
    }
    #[test]
    fn older_messages_come_by_stretches_without_gaps() {
        let (st, t) = store();
        for i in 0..120i64 { say(&st, CHAT, &format!("m{i:03}"), t - 1_000_000 + i / 4 * 1000, 0, "ciao"); }
        let (mut all, mut before, mut turns) = (Vec::new(), String::new(), 0);
        loop {
            let v = messages(&st, CHAT, &before).unwrap();
            let got = ids(&v).into_iter().map(str::to_owned).collect::<Vec<_>>();
            before = got[0].clone();
            all.splice(0..0, got);
            turns += 1;
            if v["more"] == false { break }
        }
        assert_eq!((turns, all.len()), (3, 120));
        assert!(all.windows(2).all(|w| w[0] < w[1]));
    }
    #[test]
    fn the_list_has_the_last_message_names_and_only_open_groups() {
        let (st, t) = store();
        say(&st, CHAT, "a", t - 3000, 0, "prima");
        say(&st, GROUP, "b", t - 2000, 0, "nel gruppo");
        say(&st, "120000000000000002@g.us", "c", t - 1000, 0, "gruppo lasciato");
        say(&st, "status@broadcast", "d", t, 0, "stato");
        sql(&st, &format!("INSERT INTO group_directory(jid,subject) VALUES('{GROUP}','Calcetto')"));
        let v = list(&st, &json!({})).unwrap();
        let chats = v["chats"].as_array().unwrap();
        assert_eq!(chats.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Calcetto", "+390000000001"]);
        assert_eq!((chats[0]["last"]["sender"].as_str(), chats[0]["last"]["text"].as_str()), (Some("+390000000002"), Some("nel gruppo")));
        sql(&st, &format!("INSERT INTO saved_contacts(jid,name) VALUES('{CHAT}','Àlex Prova')"));
        assert_eq!(list(&st, &json!({"query":"àlex"})).unwrap()["chats"][0]["jid"], CHAT);
        assert_eq!(list(&st, &json!({"count":1})).unwrap()["more"], true);
    }
    /// What `deliver` leaves in the archive for words the owner typed on the page, beside
    /// an answer of Ghost and a message Ghost sent on request: every reader that tells
    /// Ghost's words from the owner's counts the first as written by hand.
    #[test]
    fn words_typed_on_the_page_are_the_owners_everywhere() {
        let (st, t) = store();
        sql(&st, "INSERT INTO settings(key,value) VALUES('v14_learning_default_since','1')");
        say(&st, CHAT, "in", t - 9000, 0, "vieni stasera?");
        say(&st, CHAT, "ghost", t - 8000, 1, "certo volentieri");
        sql(&st, "INSERT INTO dispatch(request_id,state,remote_id) VALUES('auto-fixture','accepted','ghost')");
        sql(&st, &format!("INSERT INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES('{CHAT}','in','accepted','certo volentieri','ghost','',{t},{t})"));
        assert!(st.owner_hold(CHAT).unwrap() <= t, "Ghost's own answer does not hold the chat");
        let id = request("fixture-request-0002");
        assert!(crate::valid_id(&id) && st.claim_bound(&id, "fp").unwrap());
        st.observe_owner_activity(CHAT, &id, t).unwrap();
        assert!(st.owner_hold(CHAT).unwrap() > t, "an answer being prepared stops before the dispatch");
        st.finish(&id, "accepted", "").unwrap();
        say(&st, CHAT, "me", t - 1000, 1, "no scusa stasera non riesco");
        assert_eq!(st.dispatch(&id).unwrap().unwrap().state, "accepted");
        assert_eq!(messages(&st, CHAT, "").unwrap()["messages"][2]["who"], "owner");
        assert_eq!(crate::corrections::scan(&st, 0).unwrap(), 1, "it corrects Ghost");
        assert_eq!(crate::style_training::rebuild(&st).unwrap()["samples"], 1, "it teaches the style");
        let mut c = st.read().unwrap();
        assert_eq!(crate::brain::lines(&mut c, CHAT, 10).unwrap().iter().map(|l| l.auto).collect::<Vec<_>>(), [0, 1, 0]);
        assert_eq!(crate::rhythm::recent(&mut c, CHAT, "").unwrap().iter().map(|r| r.auto).collect::<Vec<_>>(), [0, 1, 0]);
    }
}
