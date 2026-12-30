//! Ghost for other programs: n8n, Zapier, Make, a script. One key, kept only as a
//! digest, opens `/api/v1`; what it opens is up to the "api" plugin. Writing to
//! somebody needs the same consent Ghost needs to write first. Events go out to one
//! address and never say more than the key could read.
use crate::{App, plugins, store::Store};
use anyhow::{Context, Result, ensure};
use axum::{Json, Router, extract::{DefaultBodyLimit, Query, Request, State, rejection::{JsonRejection, QueryRejection}}, http::{StatusCode, header}, middleware::{self, Next}, response::{IntoResponse, Response}, routing::get};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use diesel::{QueryableByName, RunQueryDsl, sql_query, sql_types::{BigInt, Nullable, Text}};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{sync::{Arc, atomic::Ordering}, time::Duration};
use subtle::ConstantTimeEq;

/// `{digest, created, url}`: all there is to configure besides the permissions.
const SETTING: &str = "api";
const CURSOR: &str = "api_cursor";
const LAST: &str = "api_last";
/// Undelivered events are tried again for a day, then they are old news.
const FRESH_MS: i64 = 24 * 3_600_000;
const HIDDEN: &str = "[contenuto riservato]";

fn now() -> i64 { chrono::Utc::now().timestamp_millis() }
fn digest(s: &str) -> String { format!("{:x}", Sha256::digest(s.as_bytes())) }
fn time(ms: i64) -> Value { json!(chrono::DateTime::from_timestamp_millis(ms).map(|t| t.to_rfc3339())) }
/// Codes and passwords stay inside Ghost, as everywhere else.
fn safe(text: &str) -> &str { if crate::memory_backfill::credential_hint(text) { HIDDEN } else { text } }
fn key_digest(st: &Store) -> Option<String> { st.dash_setting(SETTING).ok()?["digest"].as_str().filter(|d| d.len() == 64).map(str::to_owned) }

// ---- what the key may do ----

/// One person has two addresses: a permission given to either holds for both.
fn identities(st: &Store, chat: &str) -> Vec<String> {
    let mut ids = vec![chat.to_owned()];
    if let Ok(Some(p)) = st.known_person(chat) {
        ids.extend(p["verified_identities"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|j| *j != chat).map(str::to_owned));
    }
    ids
}
fn level(st: &Store, chat: &str) -> &'static str { st.policy(chat).map_or("osserva", |p| crate::contact_profile::level(&p, crate::autopilot::group_chat(chat))) }
fn readable(st: &Store, chat: &str) -> bool { opens(st, chat, plugins::setting(st, "api", "read")) }
/// The same choice of chats, for whoever has it: "none", "approved" (where Ghost works) or "full".
pub(crate) fn opens(st: &Store, chat: &str, read: &str) -> bool {
    if !crate::autopilot::private_chat(chat) && !crate::autopilot::group_chat(chat) { return false }
    match read {
        "full" => true,
        "approved" => identities(st, chat).iter().any(|id| level(st, id) != "osserva"),
        _ => false,
    }
}
/// The address where Ghost may write by itself now, or why not.
fn writable(st: &Store, chat: &str, at: i64) -> std::result::Result<String, Problem> {
    let ids = identities(st, chat);
    let grants = ids.iter().filter_map(|id| st.policy(id).ok().filter(|p| crate::outreach::grants_first_message(id, p)).map(|p| (id, p))).collect::<Vec<_>>();
    if let Some((id, _)) = grants.iter().find(|(_, p)| crate::policy_window::allows(&p["active_window"], at)) { return Ok((*id).clone()) }
    if !grants.is_empty() { return Err(OUTSIDE_HOURS) }
    Err(NOT_AUTHORISED)
}

// ---- answers ----

#[derive(Clone, Copy, Debug, PartialEq)]
struct Problem(StatusCode, &'static str, &'static str);
const NO_KEY: Problem = Problem(StatusCode::UNAUTHORIZED, "invalid_key", "Chiave mancante o non valida. Mandala così: Authorization: Bearer LA_TUA_CHIAVE");
const OFF: Problem = Problem(StatusCode::FORBIDDEN, "permission_off", "Questo permesso è spento nella pagina Plugin.");
const NOT_AUTHORISED: Problem = Problem(StatusCode::FORBIDDEN, "chat_not_authorised", "Qui Ghost non può scrivere da solo. Apri la persona nella dashboard e scegli «risponde». Nei gruppi non è possibile.");
const OUTSIDE_HOURS: Problem = Problem(StatusCode::FORBIDDEN, "outside_hours", "Adesso Ghost non può scrivere a questa persona: è fuori dalla sua fascia oraria.");
const NOT_READABLE: Problem = Problem(StatusCode::FORBIDDEN, "chat_not_readable", "Questa chat non è tra quelle che la chiave può leggere.");
const BAD_CHAT: Problem = Problem(StatusCode::BAD_REQUEST, "invalid_chat", "Usa un numero con prefisso internazionale, l'id di una chat oppure \"me\".");
const BAD_REQUEST: Problem = Problem(StatusCode::BAD_REQUEST, "invalid_request", "Dati mancanti o non validi.");
const PAUSED: Problem = Problem(StatusCode::FORBIDDEN, "paused", "Ghost è in pausa.");
const OFFLINE: Problem = Problem(StatusCode::SERVICE_UNAVAILABLE, "whatsapp_offline", "WhatsApp non è collegato. Il messaggio non è partito.");
const CONFLICT: Problem = Problem(StatusCode::CONFLICT, "request_id_used", "Questo request_id è già servito per un altro messaggio.");
const BROKEN: Problem = Problem(StatusCode::INTERNAL_SERVER_ERROR, "unavailable", "Ghost non riesce a rispondere adesso.");
impl IntoResponse for Problem {
    fn into_response(self) -> Response { (self.0, Json(json!({"error":self.1,"message":self.2}))).into_response() }
}
impl From<anyhow::Error> for Problem { fn from(_: anyhow::Error) -> Self { BROKEN } }
type Answer = std::result::Result<Response, Problem>;

async fn guard(State(s): State<Arc<App>>, req: Request, next: Next) -> Response {
    let given = crate::auth_headers::bearer(req.headers()).map(digest);
    let known = key_digest(&s.store).zip(given).is_some_and(|(a, b)| bool::from(a.as_bytes().ct_eq(b.as_bytes())));
    let mut r = if known { next.run(req).await } else { NO_KEY.into_response() };
    r.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    r
}
pub fn routes(s: Arc<App>) -> Router {
    Router::new().route("/api/v1", get(about)).route("/api/v1/", get(about))
        .route("/api/v1/chats", get(chats)).route("/api/v1/messages", get(messages).post(send)).route("/api/v1/memories", get(memories))
        .layer(DefaultBodyLimit::max(64 * 1024)).layer(middleware::from_fn_with_state(s.clone(), guard)).with_state(s)
}
fn allowed(st: &Store, key: &str) -> std::result::Result<(), Problem> { if plugins::setting(st, "api", key) == "none" { Err(OFF) } else { Ok(()) } }
fn number(raw: &str) -> String { raw.trim().trim_start_matches('+').chars().filter(|c| !matches!(c, ' ' | '-' | '.' | '(' | ')')).collect() }
fn chat_id(s: &App, raw: &str) -> std::result::Result<String, Problem> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("me") { return crate::companion::own_chat(s).ok_or(OFFLINE) }
    let id = crate::normalize_recipient(&if raw.contains('@') { raw.to_owned() } else { number(raw) }).map_err(|_| BAD_CHAT)?;
    if crate::autopilot::private_chat(&id) || crate::autopilot::group_chat(&id) { Ok(id) } else { Err(BAD_CHAT) }
}

async fn about(State(s): State<Arc<App>>) -> Response {
    let can = |k| plugins::setting(&s.store, "api", k) != "none";
    Json(json!({"connected":s.connected.load(Ordering::Acquire),"paused":s.store.pause().unwrap_or(true) || !s.writes,
        "can":{"send":can("send"),"read":can("read"),"memories":can("memories"),"events":can("events")}})).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Find { q: Option<String>, chat: Option<String>, after: Option<String>, before: Option<String>, limit: Option<i32>, page: Option<i32> }
type Found = std::result::Result<Query<Find>, QueryRejection>;

async fn chats(State(s): State<Arc<App>>, f: Found) -> Answer {
    let Query(f) = f.map_err(|_| BAD_REQUEST)?;
    allowed(&s.store, "read")?;
    let (limit, page) = (f.limit.unwrap_or(50), f.page.unwrap_or(0));
    if f.chat.is_some() || f.after.is_some() || f.before.is_some() || !(1..=100).contains(&limit) || !(0..=10_000).contains(&page) { return Err(BAD_REQUEST) }
    let at = now();
    let rows = crate::outreach::policies(&s.store).and_then(|known| list(&s.store, known, f.q.as_deref(), limit, page))?;
    let rows = rows.into_iter().filter_map(|r| {
        let id = r["jid"].as_str()?;
        if !readable(&s.store, id) { return None }
        Some(json!({"id":id,"name":s.store.memory_contact_name(id).ok(),"group":r["is_group"],"level":level(&s.store, id),"can_write":writable(&s.store, id, at).is_ok(),"last_message_at":r["last_message_time"]}))
    }).collect::<Vec<_>>();
    Ok(Json(json!({"chats":rows})).into_response())
}
/// With every chat open the archive pages by itself; otherwise only the chosen chats are looked at.
fn list(st: &Store, known: Vec<(String, Value)>, q: Option<&str>, limit: i32, page: i32) -> Result<Vec<Value>> {
    let ask = |v: Value, chat: Option<&str>| -> Result<Vec<Value>> { Ok(st.chats(serde_json::from_value(v)?, chat)?.as_array().cloned().unwrap_or_default()) };
    if plugins::setting(st, "api", "read") == "full" { return ask(json!({"query":q,"limit":limit,"page":page}), None) }
    let mut rows = Vec::new();
    for (chat, _) in known.into_iter().filter(|(chat, p)| crate::contact_profile::level(p, crate::autopilot::group_chat(chat)) != "osserva") {
        if q.is_some_and(|q| !st.memory_contact_name(&chat).unwrap_or_default().to_lowercase().contains(&q.to_lowercase()) && !chat.contains(q)) { continue }
        rows.extend(ask(json!({"limit":1}), Some(&chat))?);
    }
    rows.sort_by(|a, b| b["last_message_time"].as_str().cmp(&a["last_message_time"].as_str()));
    Ok(rows.into_iter().skip((page * limit) as usize).take(limit as usize).collect())
}

async fn messages(State(s): State<Arc<App>>, f: Found) -> Answer {
    let Query(f) = f.map_err(|_| BAD_REQUEST)?;
    allowed(&s.store, "read")?;
    let chat = chat_id(&s, f.chat.as_deref().ok_or(BAD_REQUEST)?)?;
    if !readable(&s.store, &chat) { return Err(NOT_READABLE) }
    for id in identities(&s.store, &chat) {
        let ask = serde_json::from_value(json!({"chat_jid":id,"query":f.q,"after":f.after,"before":f.before,"limit":f.limit,"page":f.page})).map_err(|_| BAD_REQUEST)?;
        let rows = s.store.query_messages(ask).map_err(|_| BAD_REQUEST)?;
        let rows = rows.as_array().into_iter().flatten().map(|m| message(&s.store, m)).collect::<Vec<_>>();
        if !rows.is_empty() { return Ok(Json(json!({"chat":id,"messages":rows})).into_response()) }
    }
    Ok(Json(json!({"chat":chat,"messages":[]})).into_response())
}
fn message(st: &Store, m: &Value) -> Value {
    let (sender, own) = (m["sender"].as_str().unwrap_or(""), m["is_from_me"] == true);
    json!({"id":m["id"],"at":m["timestamp"],"from_me":own,"sender":if own { Value::Null } else { json!(sender) },
        "sender_name":if own { Value::Null } else { m["sender_name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| json!(st.memory_contact_name(sender).ok()), |n| json!(n)) },
        "text":safe(m["content"].as_str().unwrap_or("")),"media":m["media_type"].as_str().filter(|v| !v.is_empty()),"file":m["filename"].as_str().filter(|v| !v.is_empty())})
}

async fn memories(State(s): State<Arc<App>>, f: Found) -> Answer {
    let Query(f) = f.map_err(|_| BAD_REQUEST)?;
    allowed(&s.store, "memories")?;
    let limit = f.limit.unwrap_or(50);
    if f.after.is_some() || f.before.is_some() || f.page.is_some() || !(1..=500).contains(&limit) { return Err(BAD_REQUEST) }
    let chat = f.chat.as_deref().map(|c| chat_id(&s, c)).transpose()?;
    if chat.as_deref().is_some_and(|c| !readable(&s.store, c)) { return Err(NOT_READABLE) }
    Ok(Json(json!({"memories":recall(&s.store, chat.as_deref(), f.q.as_deref(), limit as usize)?})).into_response())
}
/// What Ghost holds for true now: the owner's own facts, and those of readable chats.
fn recall(st: &Store, chat: Option<&str>, q: Option<&str>, limit: usize) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    match chat { Some(c) => for id in identities(st, c) { rows.extend(st.records("memory", None, Some(&id), i32::MAX)?) }, None => rows = st.records("memory", None, None, i32::MAX)? }
    let mut open = std::collections::HashMap::new();
    Ok(rows.into_iter().filter(crate::workspace::usable).filter_map(|r| {
        let (d, id) = (&r["data"], r["chat_jid"].as_str().unwrap_or("").to_owned());
        let text = d["text"].as_str().filter(|t| !crate::memory_backfill::credential_hint(t) && q.is_none_or(|q| t.to_lowercase().contains(&q.to_lowercase())))?;
        if !id.is_empty() && !*open.entry(id.clone()).or_insert_with(|| readable(st, &id)) { return None }
        Some(json!({"id":r["record_id"],"text":text,"about":if d["subject"] == "owner" { "me" } else { "chat" },"chat":if id.is_empty() { Value::Null } else { json!(id) },
            "name":if id.is_empty() { None } else { st.memory_contact_name(&id).ok() },"confirmed":d["confirmed_by_user"] == true,"updated_at":time(r["updated_ms"].as_i64().unwrap_or(0))}))
    }).take(limit).collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outgoing { to: String, text: String, #[serde(default)] request_id: Option<String> }
async fn send(State(s): State<Arc<App>>, q: std::result::Result<Json<Outgoing>, JsonRejection>) -> Answer {
    let Json(q) = q.map_err(|_| BAD_REQUEST)?;
    allowed(&s.store, "send")?;
    let text = q.text.trim();
    if text.is_empty() || text.len() > 5000 || q.request_id.as_deref().is_some_and(|r| r.is_empty() || r.len() > 200) { return Err(BAD_REQUEST) }
    let chat = chat_id(&s, &q.to)?;
    // The owner's own chat is the way to reach the owner: it needs no consent.
    let to = if crate::organizer::owner_chat(&s.client, &chat) { chat } else { writable(&s.store, &chat, now())? };
    // The name also tells learning that these are not the owner's own words.
    let id = format!("api-{}", q.request_id.as_deref().map_or_else(|| URL_SAFE_NO_PAD.encode(rand::random::<[u8; 24]>()), digest));
    let sent = crate::send(State(s.clone()), Json(crate::Send { request_id: id, recipient: to.clone(), text: text.into(), mentioned_jids: None, quoted_message_id: None })).await;
    let Json(v) = sent.map_err(|e| match e { StatusCode::FORBIDDEN if s.store.pause().unwrap_or(true) || !s.writes => PAUSED, StatusCode::SERVICE_UNAVAILABLE => OFFLINE, StatusCode::CONFLICT => CONFLICT, StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN => BAD_REQUEST, _ => BROKEN })?;
    Ok(match v["state"].as_str() {
        Some("accepted") => Json(json!({"state":"sent","chat":to,"id":v["message_id"]})).into_response(),
        Some("blocked_before_dispatch") => return Err(OFFLINE),
        // Not an error code: a workflow that retries by itself would write twice.
        _ => (StatusCode::ACCEPTED, Json(json!({"state":"unknown","chat":to,"message":"Non so se il messaggio è partito. Guarda la chat prima di rimandarlo."}))).into_response(),
    })
}

// ---- the owner's side, from the dashboard ----

/// Public HTTPS only: Ghost must not be a way into the network it runs in.
pub(crate) fn address(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw.trim()).ok().context("invalid event address")?;
    let host = url.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    let named = host.contains('.') && host.rsplit('.').next().is_some_and(|t| t.starts_with(|c: char| c.is_ascii_alphabetic()))
        && ![".local", ".internal", ".localhost", ".localdomain", ".home.arpa"].iter().any(|t| host.ends_with(t));
    ensure!(url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && raw.len() <= 2048 && named, "invalid event address");
    Ok(url.into())
}
pub fn configured(st: &Store) -> bool { key_digest(st).is_some() }
pub fn failing(st: &Store) -> bool { target(st).is_some() && st.dash_setting(LAST).is_ok_and(|v| v["ok"] == false) }
pub fn status(st: &Store) -> Result<Value> {
    let v = st.dash_setting(SETTING)?;
    Ok(json!({"key":configured(st),"created":v["created"],"events_url":v["url"],"last":st.dash_setting(LAST)?}))
}
pub async fn invoke(s: &App, action: &str, a: &Value) -> Result<Value> {
    let st = &s.store;
    let mut v = st.dash_setting(SETTING)?;
    if !v.is_object() { v = json!({}) }
    match action {
        "api_key_create" => {
            ensure!(a["confirmed"] == true, "explicit confirmation required");
            let key = format!("ghost_{}", URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>()));
            v["digest"] = json!(digest(&key)); v["created"] = json!(now() / 1000);
            st.dash_save(SETTING, &v)?;
            let mut out = status(st)?;
            out["secret"] = json!(key);
            Ok(out)
        }
        "api_key_remove" => {
            ensure!(a["confirmed"] == true, "explicit confirmation required");
            v["digest"] = Value::Null; v["created"] = Value::Null;
            st.dash_save(SETTING, &v)?;
            status(st)
        }
        "api_events_save" => {
            let raw = a["url"].as_str().context("invalid event address")?;
            v["url"] = if raw.trim().is_empty() { Value::Null } else { json!(address(raw)?) };
            // A new address starts from now and with a clean slate.
            st.dash_save(LAST, &Value::Null)?; st.dash_save(CURSOR, &Value::Null)?; st.dash_save(SETTING, &v)?;
            status(st)
        }
        "api_events_test" => {
            let (url, secret) = v["url"].as_str().map(str::to_owned).zip(key_digest(st)).context("event address missing")?;
            let code = post(&http()?, &url, &secret, &json!({"id":format!("test:{}", now()),"type":"test","at":time(now())})).await;
            note(st, &code)?;
            status(st)
        }
        _ => anyhow::bail!("unknown dashboard action"),
    }
}

// ---- events ----

fn http() -> Result<reqwest::Client> { Ok(reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(15)).build()?) }
fn signature(secret: &str, body: &[u8]) -> String {
    ring::hmac::sign(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes()), body).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
/// The receiver's status code, or an error when nobody answered.
async fn post(client: &reqwest::Client, url: &str, secret: &str, event: &Value) -> Result<u16> {
    let body = event.to_string();
    // Receivers from before the new name check the old header.
    let signed = signature(secret, body.as_bytes());
    let r = client.post(url).header("Content-Type", "application/json").header("X-Ghost-Signature", &signed).header("X-Bea-Signature", &signed).body(body).send().await.map_err(|_| anyhow::anyhow!("no answer"))?;
    Ok(r.status().as_u16())
}
fn accepted(r: &Result<u16>) -> bool { r.as_ref().is_ok_and(|c| (200..300).contains(c)) }
/// Written only when something changed: every save redraws the owner's page.
fn note(st: &Store, r: &Result<u16>) -> Result<()> {
    let (old, code) = (st.dash_setting(LAST)?, json!(r.as_ref().ok()));
    if old.is_null() || old["ok"] != accepted(r) || old["status"] != code { st.dash_save(LAST, &json!({"ok":accepted(r),"status":code,"at":now() / 1000}))? }
    Ok(())
}
fn target(st: &Store) -> Option<(String, String)> {
    if plugins::setting(st, "api", "events") == "none" { return None }
    st.dash_setting(SETTING).ok()?["url"].as_str().map(str::to_owned).zip(key_digest(st))
}

/// How far the messages and Ghost's own journal have been read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cursor { pub messages: i64, pub activity: i64 }
#[derive(QueryableByName)]
struct Ends { #[diesel(sql_type=BigInt)] messages: i64, #[diesel(sql_type=BigInt)] activity: i64 }
#[derive(QueryableByName)]
struct Incoming {
    #[diesel(sql_type=BigInt)] seq: i64, #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] id: String, #[diesel(sql_type=Text)] sender: String,
    #[diesel(sql_type=BigInt)] ms: i64, #[diesel(sql_type=Text)] text: String, #[diesel(sql_type=Text)] sender_name: String, #[diesel(sql_type=Text)] media: String, #[diesel(sql_type=Text)] filename: String,
}
#[derive(QueryableByName)]
struct Done { #[diesel(sql_type=BigInt)] seq: i64, #[diesel(sql_type=Text)] kind: String, #[diesel(sql_type=Text)] record_id: String, #[diesel(sql_type=Text)] state: String, #[diesel(sql_type=BigInt)] at_ms: i64 }
#[derive(QueryableByName)]
struct Reply { #[diesel(sql_type=Text)] state: String, #[diesel(sql_type=Text)] reply: String, #[diesel(sql_type=Nullable<Text>)] incoming: Option<String> }

pub(crate) fn ends(st: &Store) -> Result<Cursor> {
    let mut c = st.read()?;
    let e = sql_query("SELECT COALESCE((SELECT MAX(rowid) FROM messages),0) AS messages,COALESCE((SELECT MAX(seq) FROM activity),0) AS activity").get_result::<Ends>(&mut *c)?;
    Ok(Cursor { messages: e.messages, activity: e.activity })
}
/// The next event to tell, with the cursor to keep once it is told. Without an
/// event the cursor has simply moved past what nobody asked to know.
pub(crate) fn next(st: &Store, from: Cursor, at: i64, read: &str) -> Result<(Cursor, Option<Value>)> {
    let end = ends(st)?;
    let incoming = { let mut c = st.read()?;
        sql_query("SELECT * FROM (SELECT m.rowid AS seq,m.chat,m.id,m.sender,(CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END) AS ms,m.text,COALESCE(x.sender_name,'') AS sender_name,COALESCE(x.media_type,'') AS media,COALESCE(x.filename,'') AS filename FROM messages m LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id WHERE m.rowid>? AND m.rowid<=? AND m.own=0) WHERE ms>? ORDER BY seq LIMIT 100")
            .bind::<BigInt, _>(from.messages).bind::<BigInt, _>(end.messages).bind::<BigInt, _>(at - FRESH_MS).load::<Incoming>(&mut *c)? };
    let full = incoming.len() == 100;
    let mut to = from;
    for m in incoming {
        to.messages = m.seq;
        if !opens(st, &m.chat, read) || m.text.is_empty() && m.media.is_empty() { continue }
        let raw = json!({"id":m.id,"timestamp":time(m.ms),"is_from_me":false,"sender":m.sender,"sender_name":m.sender_name,"content":m.text,"media_type":m.media,"filename":m.filename});
        return Ok((to, Some(json!({"id":format!("message:{}:{}", m.chat, m.id),"type":"message","at":time(m.ms),"chat":place(st, &m.chat),"message":message(st, &raw)}))))
    }
    if full { return Ok((to, None)) }
    to.messages = end.messages;
    let journal = { let mut c = st.read()?;
        sql_query("SELECT seq,kind,record_id,state,created_ms AS at_ms FROM activity WHERE seq>? AND seq<=? AND created_ms>? AND (kind='bark_auto' AND state IN ('accepted','draft_ready','needs_owner') OR kind='bark_call') ORDER BY seq LIMIT 100")
            .bind::<BigInt, _>(from.activity).bind::<BigInt, _>(end.activity).bind::<BigInt, _>(at - FRESH_MS).load::<Done>(&mut *c)? };
    let full = journal.len() == 100;
    for d in journal {
        to.activity = d.seq;
        if let Some(event) = told(st, &d, read)? { return Ok((to, Some(event))) }
    }
    if !full { to.activity = end.activity }
    Ok((to, None))
}
fn place(st: &Store, chat: &str) -> Value { json!({"id":chat,"name":st.memory_contact_name(chat).ok(),"group":crate::autopilot::group_chat(chat)}) }
fn told(st: &Store, d: &Done, read: &str) -> Result<Option<Value>> {
    if d.kind == "bark_call" {
        let Some(c) = st.calls(Some(&d.record_id), 1)?.pop().filter(|c| opens(st, &c.peer, read)) else { return Ok(None) };
        return Ok(Some(json!({"id":format!("call:{}", c.call_id),"type":"call_ended","at":time(d.at_ms),"chat":place(st, &c.peer),
            "call":{"id":c.call_id,"direction":c.direction,"seconds":(c.ended_ms.unwrap_or(c.created_ms) - c.created_ms).max(0) / 1000,"connected":c.media_connected != 0}})))
    }
    let v: Value = serde_json::from_str(&d.record_id).unwrap_or(Value::Null);
    let (Some(chat), Some(id)) = (v["chat"].as_str(), v["id"].as_str()) else { return Ok(None) };
    if !opens(st, chat, read) { return Ok(None) }
    let row = { let mut c = st.read()?;
        sql_query("SELECT e.state,e.reply,m.text AS incoming FROM auto_reply_events e LEFT JOIN messages m ON m.chat=e.chat AND m.id=e.message_id WHERE e.chat=? AND e.message_id=?").bind::<Text, _>(chat).bind::<Text, _>(id).load::<Reply>(&mut *c)?.pop() };
    let Some(r) = row.filter(|r| r.state == d.state) else { return Ok(None) };
    // `bea_replied` is what receivers already look for.
    Ok(Some(json!({"id":format!("{}:{chat}:{id}", d.state),"type":if d.state == "accepted" { "bea_replied" } else { "needs_you" },"at":time(d.at_ms),"chat":place(st, chat),
        "incoming":safe(r.incoming.as_deref().unwrap_or("")),"reply":if r.reply.is_empty() { Value::Null } else { json!(safe(&r.reply)) }})))
}
fn saved(st: &Store) -> Result<Option<Cursor>> {
    let v = st.dash_setting(CURSOR)?;
    Ok(v["messages"].as_i64().zip(v["activity"].as_i64()).map(|(messages, activity)| Cursor { messages, activity }))
}
fn keep(st: &Store, c: Cursor) -> Result<()> { st.dash_save(CURSOR, &json!({"messages":c.messages,"activity":c.activity})) }

/// One turn: true when an event went out and another may be waiting.
/// `ahead` is how far uninteresting rows have been skipped since the last save.
async fn turn(st: &Store, client: &reqwest::Client, ahead: &mut Option<Cursor>) -> Result<bool> {
    let stored = saved(st)?;
    let Some((url, secret)) = target(st) else {
        // Switched off: what happens meanwhile is not told later.
        *ahead = None;
        if stored.is_some() { st.dash_save(CURSOR, &Value::Null)? }
        return Ok(false)
    };
    let Some(stored) = stored else { let c = ends(st)?; keep(st, c)?; *ahead = Some(c); return Ok(false) };
    let from = ahead.map_or(stored, |a| Cursor { messages: a.messages.max(stored.messages), activity: a.activity.max(stored.activity) });
    let (to, event) = next(st, from, now(), plugins::setting(st, "api", "read"))?;
    let Some(event) = event else { *ahead = Some(to); return Ok(false) };
    let r = post(client, &url, &secret, &event).await;
    // The owner may have changed the address meanwhile.
    if target(st) != Some((url, secret)) || saved(st)?.is_none() { *ahead = None; return Ok(false) }
    note(st, &r)?;
    ensure!(accepted(&r), "event refused");
    keep(st, to)?;
    *ahead = Some(to);
    Ok(true)
}
pub async fn run(s: Arc<App>) {
    let Ok(client) = http() else { return };
    let (mut ahead, mut failed) = (None, 0u32);
    while s.client_running.load(Ordering::Acquire) {
        let wait = match turn(&s.store, &client, &mut ahead).await {
            Ok(more) => { failed = 0; if more { Duration::ZERO } else { Duration::from_secs(2) } }
            // Somebody else's server being down is not a fault for the guardian.
            Err(_) => { failed += 1; Duration::from_secs((5u64 << failed.min(8)).min(900)) }
        };
        // A new address, or a test, is tried at once.
        let was = s.store.dash_setting(SETTING).unwrap_or(Value::Null);
        let until = tokio::time::Instant::now() + wait;
        while tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_secs(2).min(until - tokio::time::Instant::now())).await;
            if wait > Duration::from_secs(2) && s.store.dash_setting(SETTING).unwrap_or(Value::Null) != was { break }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Message;
    const PN: &str = "393330000000@s.whatsapp.net";
    const LID: &str = "456@lid";
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn allow(st: &Store, permissions: Value) { st.dash_save("plugins", &json!({"api":permissions})).unwrap() }
    fn set(st: &Store, chat: &str, level: &str) { let r = crate::assistant::hash(&st.policy(chat).unwrap()); st.set_person_level(chat, level, &r).unwrap(); }
    fn write(st: &Store, chat: &str, id: &str, own: i32, ms: i64, text: &str) {
        st.ingest_meta(Message { chat: chat.into(), id: id.into(), sender: chat.into(), timestamp: ms.to_string(), own, text: text.into() }, "Fixture", "", "").unwrap()
    }
    fn journal(st: &Store, chat: &str, id: &str, state: &str, reply: &str) {
        let mut c = st.0.lock().unwrap();
        sql_query("INSERT INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES(?,?,?,?,'','',1,1)").bind::<Text, _>(chat).bind::<Text, _>(id).bind::<Text, _>(state).bind::<Text, _>(reply).execute(&mut *c).unwrap();
        sql_query("INSERT INTO activity(kind,record_id,state,created_ms) VALUES('bark_auto',?,?,?)").bind::<Text, _>(json!({"chat":chat,"id":id}).to_string()).bind::<Text, _>(state).bind::<BigInt, _>(now()).execute(&mut *c).unwrap();
    }

    #[test]
    fn writing_needs_the_consent_ghost_needs_to_write_first() {
        let st = store();
        assert_eq!(writable(&st, PN, now()), Err(NOT_AUTHORISED));
        set(&st, PN, "propone");
        assert_eq!(writable(&st, PN, now()), Err(NOT_AUTHORISED));
        set(&st, PN, "risponde");
        assert_eq!(writable(&st, PN, now()).unwrap(), PN);
        assert_eq!(writable(&st, LID, now()), Err(NOT_AUTHORISED));
        st.remember_verified_person(PN, LID).unwrap();
        assert_eq!(writable(&st, LID, now()).unwrap(), PN);
        st.change_policy_checked(PN, &json!({"paused":true}), None).unwrap();
        assert_eq!(writable(&st, LID, now()), Err(NOT_AUTHORISED));
        assert_eq!(writable(&st, "123@g.us", now()), Err(NOT_AUTHORISED));
    }
    #[test]
    fn hours_chosen_for_a_person_hold_here_too() {
        let st = store();
        set(&st, PN, "risponde");
        st.change_policy_checked(PN, &json!({"active_window":{"start":"09:00","end":"17:00","timezone":"UTC","days":[1,2,3,4,5,6,7]},"confirmed_by_user":true}), None).unwrap();
        let at = |h: i64| 1_796_083_200_000 / 86_400_000 * 86_400_000 + h * 3_600_000;
        assert!(writable(&st, PN, at(12)).is_ok());
        assert_eq!(writable(&st, PN, at(3)), Err(OUTSIDE_HOURS));
    }
    #[test]
    fn the_key_reads_only_what_the_owner_opened() {
        let st = store();
        set(&st, LID, "propone");
        assert!(readable(&st, LID) && !readable(&st, PN) && !readable(&st, "status@broadcast"));
        allow(&st, json!({"read":"full"}));
        assert!(readable(&st, PN) && !readable(&st, "status@broadcast"));
        for off in [json!({"read":"none"}), json!({"read":true})] { allow(&st, off); assert!(!readable(&st, LID)) }
    }
    #[test]
    fn the_list_of_chats_follows_the_same_rule() {
        let st = store();
        write(&st, PN, "a", 0, now(), "ciao"); write(&st, LID, "b", 0, now(), "ciao");
        set(&st, LID, "propone");
        let ids = |st: &Store, q: Option<&str>| list(st, crate::outreach::policies(st).unwrap(), q, 50, 0).unwrap().iter().map(|r| r["jid"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(&st, None), [LID]);
        assert_eq!(ids(&st, Some("fixture")), [LID]);
        assert!(ids(&st, Some("altro")).is_empty());
        allow(&st, json!({"read":"full"}));
        assert_eq!(ids(&st, None).len(), 2);
    }
    #[test]
    fn memories_come_from_the_owner_and_from_readable_chats_without_secrets() {
        let st = store();
        let save = |d: Value| { st.save_record("memory", None, d).unwrap(); };
        save(json!({"text":"Preferisce la mattina","subject":"owner","confirmed_by_user":true}));
        save(json!({"text":"Abita a Trento","subject":"contact","chat_jid":LID,"confirmed_by_user":true}));
        save(json!({"text":"Suona il piano","subject":"contact","chat_jid":PN,"confirmed_by_user":true}));
        save(json!({"text":"La password è fixture","subject":"owner","confirmed_by_user":true}));
        set(&st, LID, "propone");
        let mut all = recall(&st, None, None, 50).unwrap().iter().map(|m| m["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>(); all.sort();
        assert_eq!(all, ["Abita a Trento", "Preferisce la mattina"]);
        assert_eq!(recall(&st, Some(LID), None, 50).unwrap().len(), 1);
        assert_eq!(recall(&st, None, Some("trento"), 50).unwrap().len(), 1);
    }
    #[test]
    fn events_tell_new_things_once_and_only_from_readable_chats() {
        let st = store();
        set(&st, LID, "propone");
        write(&st, LID, "before", 0, now(), "prima");
        let mut at = ends(&st).unwrap();
        write(&st, PN, "x", 0, now(), "di un altro"); write(&st, LID, "mine", 1, now(), "mio"); write(&st, LID, "old", 0, now() - 2 * FRESH_MS, "vecchio");
        write(&st, LID, "m1", 0, now(), "ci vediamo?"); write(&st, LID, "m2", 0, now(), "il codice di verifica è 123456");
        journal(&st, LID, "m1", "draft_ready", "sì"); journal(&st, PN, "x", "accepted", "ok");
        let mut out = Vec::new();
        for _ in 0..10 { let (to, e) = next(&st, at, now(), "approved").unwrap(); at = to; if let Some(e) = e { out.push(e) } }
        assert_eq!(out.iter().map(|e| e["type"].as_str().unwrap()).collect::<Vec<_>>(), ["message", "message", "needs_you"]);
        assert_eq!((out[0]["message"]["text"].as_str(), out[1]["message"]["text"].as_str()), (Some("ci vediamo?"), Some(HIDDEN)));
        assert_eq!((out[2]["reply"].as_str(), out[2]["incoming"].as_str()), (Some("sì"), Some("ci vediamo?")));
        assert_eq!(at, ends(&st).unwrap());
    }
    #[test]
    fn only_public_https_addresses_receive_events() {
        for ok in ["https://n8n.example.com/webhook/abc?x=1", "https://hooks.zapier.com/hooks/catch/1/a/"] { assert!(address(ok).is_ok(), "{ok}") }
        for no in ["http://n8n.example.com/a", "https://localhost/a", "https://127.0.0.1/a", "https://[::1]/a", "https://2130706433/a", "https://ghost.railway.internal/a", "https://u:p@example.com/a", "ftp://example.com", "example.com"] { assert!(address(no).is_err(), "{no}") }
    }
    async fn receiver(code: Arc<std::sync::atomic::AtomicU16>) -> (String, Arc<std::sync::Mutex<Vec<(String, String)>>>) {
        let got = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = got.clone();
        let app = Router::new().route("/", axum::routing::post(move |h: axum::http::HeaderMap, body: String| async move {
            assert_eq!(h["x-ghost-signature"], h["x-bea-signature"]);
            seen.lock().unwrap().push((h["x-bea-signature"].to_str().unwrap().to_owned(), body));
            StatusCode::from_u16(code.load(Ordering::SeqCst)).unwrap()
        }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (url, got)
    }
    #[tokio::test]
    async fn a_refused_event_is_kept_and_nothing_from_before_or_while_off_is_told() {
        let st = store();
        let code = Arc::new(std::sync::atomic::AtomicU16::new(500));
        let (url, got) = receiver(code.clone()).await;
        let (client, mut ahead) = (http().unwrap(), None);
        set(&st, LID, "propone");
        write(&st, LID, "before", 0, now(), "prima");
        st.dash_save(SETTING, &json!({"digest":digest("fixture"),"url":url})).unwrap();
        assert!(!turn(&st, &client, &mut ahead).await.unwrap());
        write(&st, LID, "m1", 0, now(), "uno");
        assert!(turn(&st, &client, &mut ahead).await.is_err());
        assert!(failing(&st));
        code.store(204, Ordering::SeqCst);
        // Also after a restart, which forgets what was only in memory.
        ahead = None;
        assert!(turn(&st, &client, &mut ahead).await.unwrap());
        assert!(!turn(&st, &client, &mut ahead).await.unwrap() && !failing(&st));
        allow(&st, json!({"events":"none"}));
        assert!(!turn(&st, &client, &mut ahead).await.unwrap());
        write(&st, LID, "m2", 0, now(), "due");
        allow(&st, json!({}));
        for _ in 0..3 { assert!(!turn(&st, &client, &mut ahead).await.unwrap()) }
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], got[1], "the same event, with the same id");
        assert_eq!(got[1].0, signature(&digest("fixture"), got[1].1.as_bytes()));
        assert!(got[1].1.contains("\"uno\""));
    }
}
