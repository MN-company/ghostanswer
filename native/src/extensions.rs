//! Plugins written by anybody: a folder with `plugin.json`, which says what the plugin does and
//! asks for, and `index.js`, its code. The code runs in extension_sandbox.rs; this file keeps
//! it, starts it (an action, an event, a time) and answers what it asks. A plugin gets only
//! what its description names AND the owner turned on, checked here at every request.
use crate::{App, api, extension_sandbox as sandbox, store::Store};
use anyhow::{Context, Result, bail, ensure};
use chrono::TimeZone;
use diesel::{Connection, QueryableByName, RunQueryDsl, SqliteConnection, sql_query, sql_types::{BigInt, Text}};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, net::IpAddr, sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}}, time::Duration};

const CODE: usize = 100_000;
const DATA: i64 = 1_000_000;
const PAGE: usize = 1_000_000;
/// After this many failures in a row a plugin no longer wakes up by itself, until the owner turns it on again.
const TIRED: u64 = 5;
/// Prefix of a plugin's secrets in the vault: "PLUGIN:<id>:<setting>".
pub(crate) const SECRET: &str = "PLUGIN:";
/// Where the plugins of the community live, one folder each.
const COMMUNITY: (&str, &str) = ("MN-company/ghostanswer", "plugins/community");
/// Few at a time: each is a process.
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

// ---- the description ----

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    /// The version of this format.
    ghost: u8,
    pub id: String, pub name: String, pub about: String, pub version: String,
    #[serde(default)] author: String,
    #[serde(default)] homepage: String,
    #[serde(default)] permissions: Asks,
    #[serde(default)] on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] schedule: Option<Schedule>,
    #[serde(default)] settings: Vec<Setting>,
    #[serde(default)] pub actions: Vec<Action>,
}
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields, default)]
struct Asks { #[serde(skip_serializing_if = "Option::is_none")] network: Option<Network>, messages: bool, tell: bool, draft: bool }
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Network { hosts: Vec<String>, #[serde(default)] write: bool }
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Schedule { #[serde(default, skip_serializing_if = "Option::is_none")] every_minutes: Option<i64>, #[serde(default, skip_serializing_if = "Option::is_none")] at: Option<String> }
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Setting {
    key: String, label: String,
    /// "text", "number", "boolean", "choice" or "secret".
    #[serde(rename = "type")] kind: String,
    #[serde(default, skip_serializing_if = "Value::is_null")] default: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] options: Vec<String>,
    #[serde(default)] optional: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")] help: String,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Action {
    pub id: String, pub name: String,
    /// For the model: what it does and when it helps.
    pub about: String,
    /// It creates, changes, sends or deletes: the owner sees it first and confirms it.
    pub changes: bool,
    /// JSON Schema of the input object.
    #[serde(default)] pub input: Value,
}
fn word(v: &str, more: char) -> bool { (2..=40).contains(&v.len()) && v.starts_with(|c: char| c.is_ascii_lowercase()) && v.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == more) }
fn line(v: &str, max: usize) -> bool { !v.trim().is_empty() && v.chars().count() <= max && !v.chars().any(char::is_control) }
fn clock(v: &str) -> Option<chrono::NaiveTime> { (v.len() == 5).then(|| chrono::NaiveTime::parse_from_str(v, "%H:%M").ok()).flatten() }
/// What is wrong is said in English, to whoever writes the plugin.
pub(crate) fn parse(raw: &str) -> Result<Manifest> {
    ensure!(raw.len() <= 32_000, "plugin.json is longer than 32 KB");
    let mut m: Manifest = serde_json::from_str(raw).map_err(|e| anyhow::anyhow!("plugin.json: {e}"))?;
    ensure!(m.ghost == 1, "ghost: this version reads only format 1");
    ensure!(word(&m.id, '-'), "id: 2 to 40 lower case letters, digits or \"-\", starting with a letter");
    ensure!(!crate::plugins::built_in(&m.id), "id: \"{}\" is a plugin of Ghost itself", m.id);
    ensure!(line(&m.name, 40), "name: 1 to 40 characters");
    ensure!(line(&m.about, 160), "about: 1 to 160 characters, on one line");
    ensure!(m.version.split('.').count() == 3 && m.version.len() <= 20 && m.version.split('.').all(|n| n.parse::<u32>().is_ok()), "version: three numbers, as in 1.0.0");
    ensure!(m.author.chars().count() <= 60 && !m.author.chars().any(char::is_control), "author: at most 60 characters");
    ensure!(m.homepage.is_empty() || api::address(&m.homepage).is_ok(), "homepage: a public https address");
    if let Some(n) = &mut m.permissions.network {
        ensure!((1..=10).contains(&n.hosts.len()), "permissions.network.hosts: 1 to 10 names");
        for h in &mut n.hosts {
            *h = h.to_ascii_lowercase();
            ensure!(h.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) && api::address(&format!("https://{h}/")).is_ok(), "permissions.network.hosts: \"{h}\" is not a public host name");
        }
    }
    ensure!(m.on.iter().all(|e| EVENTS.contains(&e.as_str())), "on: one or more of {}", EVENTS.join(", "));
    m.on.sort(); m.on.dedup();
    ensure!(m.on.is_empty() || m.permissions.messages, "on: events carry what people write, so \"messages\" must be true in permissions");
    ensure!(!m.permissions.draft || m.permissions.messages, "permissions.draft needs \"messages\" too");
    if let Some(s) = &m.schedule {
        ensure!(match (s.every_minutes, &s.at) { (Some(n), None) => (5..=10_080).contains(&n), (None, Some(t)) => clock(t).is_some(), _ => false }, "schedule: either \"every_minutes\", from 5 to 10080, or \"at\", as in \"07:30\"");
    }
    ensure!(m.settings.len() <= 20 && m.actions.len() <= 20, "at most 20 settings and 20 actions");
    let mut seen = std::collections::HashSet::new();
    for s in &m.settings {
        ensure!(word(&s.key, '_') && seen.insert(s.key.clone()), "settings: \"{}\" is not a valid key, or is there twice", s.key);
        ensure!(line(&s.label, 60) && s.help.chars().count() <= 200, "settings.{}: label up to 60 characters, help up to 200", s.key);
        ensure!(["text", "number", "boolean", "choice", "secret"].contains(&s.kind.as_str()), "settings.{}: type is text, number, boolean, choice or secret", s.key);
        ensure!((s.kind == "choice") == !s.options.is_empty() && s.options.len() <= 30 && s.options.iter().all(|o| line(o, 60)), "settings.{}: \"options\" goes with type choice", s.key);
        ensure!(s.default.is_null() || s.kind != "secret" && fits(s, &s.default), "settings.{}: the default does not fit the type", s.key);
    }
    seen.clear();
    for a in &mut m.actions {
        ensure!(word(&a.id, '_') && seen.insert(a.id.clone()), "actions: \"{}\" is not a valid id, or is there twice", a.id);
        ensure!(line(&a.name, 60) && line(&a.about, 400), "actions.{}: name up to 60 characters, about up to 400", a.id);
        if a.input.is_null() { a.input = json!({"type":"object","properties":{}}) }
        ensure!(a.input["type"] == "object" && a.input["properties"].is_object() && a.input.to_string().len() <= 8000, "actions.{}: input is a JSON Schema with type object and properties", a.id);
        ensure!(!a.changes || m.permissions.network.as_ref().is_none_or(|n| n.write), "actions.{}: it changes things, so permissions.network needs \"write\": true", a.id);
    }
    ensure!(!m.actions.is_empty() || !m.on.is_empty() || m.schedule.is_some(), "a plugin needs at least one of actions, on, schedule");
    Ok(m)
}
const EVENTS: [&str; 4] = ["message", "replied", "needs_you", "call_ended"];
fn fits(s: &Setting, v: &Value) -> bool {
    match s.kind.as_str() {
        "text" => v.as_str().is_some_and(|t| t.len() <= 2000), "number" => v.is_number(), "boolean" => v.is_boolean(),
        "choice" => v.as_str().is_some_and(|t| s.options.iter().any(|o| o == t)), _ => false,
    }
}

// ---- what is kept ----

pub fn init(c: &mut SqliteConnection) -> Result<()> {
    sql_query("CREATE TABLE IF NOT EXISTS extensions(id TEXT PRIMARY KEY,manifest TEXT NOT NULL,code TEXT NOT NULL,origin TEXT NOT NULL,granted TEXT NOT NULL DEFAULT '{}',settings TEXT NOT NULL DEFAULT '{}',runtime TEXT NOT NULL DEFAULT '{}')").execute(c)?;
    sql_query("CREATE TABLE IF NOT EXISTS extension_data(extension TEXT NOT NULL,key TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(extension,key))").execute(c)?;
    Ok(())
}
#[derive(QueryableByName)]
struct Row { #[diesel(sql_type=Text)] manifest: String, #[diesel(sql_type=Text)] code: String, #[diesel(sql_type=Text)] origin: String, #[diesel(sql_type=Text)] granted: String, #[diesel(sql_type=Text)] settings: String, #[diesel(sql_type=Text)] runtime: String }
#[derive(QueryableByName)]
struct Text1 { #[diesel(sql_type=Text)] value: String }
#[derive(QueryableByName)]
struct Size { #[diesel(sql_type=BigInt)] n: i64 }
#[derive(Clone)]
struct Extension { m: Manifest, code: String, origin: String, granted: Value, settings: Value, runtime: Value }
fn all(st: &Store) -> Result<Vec<Extension>> {
    let mut c = st.read()?;
    let rows = sql_query("SELECT manifest,code,origin,granted,settings,runtime FROM extensions ORDER BY id").load::<Row>(&mut *c)?;
    let read = |t: &str| serde_json::from_str(t).unwrap_or_else(|_| json!({}));
    // A description this version can no longer read is a plugin that does nothing.
    Ok(rows.into_iter().filter_map(|r| Some(Extension { m: parse(&r.manifest).ok()?, code: r.code, origin: r.origin, granted: read(&r.granted), settings: read(&r.settings), runtime: read(&r.runtime) })).collect())
}
fn find(st: &Store, id: &str) -> Result<Extension> { all(st)?.into_iter().find(|x| x.m.id == id).context("unknown plugin") }
pub(crate) fn installed(st: &Store, id: &str) -> bool { find(st, id).is_ok() }
/// `column` is one of the three JSON columns, always written whole.
fn keep(st: &Store, id: &str, column: &str, v: &Value) -> Result<()> {
    let sql = match column { "granted" => "UPDATE extensions SET granted=? WHERE id=?", "settings" => "UPDATE extensions SET settings=? WHERE id=?", _ => "UPDATE extensions SET runtime=? WHERE id=?" };
    let mut c = st.0.lock()?;
    ensure!(sql_query(sql).bind::<Text, _>(v.to_string()).bind::<Text, _>(id).execute(&mut *c)? == 1, "unknown plugin");
    Ok(())
}

/// The permissions this plugin asks for, as the page shows them. The first option is always the no.
fn permissions(m: &Manifest) -> Vec<(&'static str, String, &'static str, Vec<(&'static str, &'static str)>)> {
    const YES: [(&str, &str); 2] = [("none", "No"), ("full", "Sì")];
    let mut out = vec![("use", "Attivo".to_owned(), "none", YES.to_vec())];
    if let Some(n) = &m.permissions.network {
        let mut o = vec![("none", "No"), ("read", if n.write { "Solo in lettura" } else { "Sì, in sola lettura" })];
        if n.write { o.push(("full", "Legge e modifica")) }
        out.push(("network", format!("Si collega a {}{}", n.hosts.join(", "), if n.write { ", anche per modificare" } else { "" }), if n.write { "full" } else { "read" }, o));
    }
    if m.permissions.messages { out.push(("messages", match &m.permissions.network { Some(n) => format!("Legge i messaggi, e può mandarli a {}", n.hosts.join(", ")), None => "Legge i messaggi".into() }, "none", vec![("none", "No"), ("approved", "Chat di Ghost"), ("full", "Tutte le chat")])) }
    if m.permissions.tell { out.push(("tell", "Ti scrive nella chat personale".into(), "full", YES.to_vec())) }
    if m.permissions.draft { out.push(("draft", "Ti propone messaggi, che partono solo con il tuo «invia»".into(), "full", YES.to_vec())) }
    out
}
/// What holds now: nothing at all while the plugin is off, and a no for what it never asked.
fn granted(x: &Extension, key: &str) -> &'static str {
    let value = |key: &str| permissions(&x.m).into_iter().find(|p| p.0 == key).map_or("none", |p| if x.granted[key].is_null() { p.2 } else { p.3.iter().find(|o| x.granted[key] == o.0).map_or("none", |o| o.0) });
    if value("use") != "full" { "none" } else { value(key) }
}
fn secret(id: &str, key: &str) -> String { format!("{SECRET}{id}:{key}") }
/// A name the vault may keep: a secret that the description of an installed plugin declares.
pub(crate) fn owns_secret(st: &Store, name: &str) -> bool {
    name.strip_prefix(SECRET).and_then(|r| r.split_once(':')).is_some_and(|(id, key)| find(st, id).is_ok_and(|x| x.m.settings.iter().any(|s| s.kind == "secret" && s.key == key)))
}
/// The settings as the plugin reads them, and whether a needed one is missing.
fn effective(x: &Extension) -> (Map<String, Value>, bool) {
    let (mut out, mut missing) = (Map::new(), false);
    for s in &x.m.settings {
        let v = if s.kind == "secret" { crate::credentials::var(&secret(&x.m.id, &s.key)).map_or(Value::Null, Value::from) } else { Some(&x.settings[&s.key]).filter(|v| fits(s, v)).unwrap_or(&s.default).clone() };
        missing |= !s.optional && (v.is_null() || v == "");
        out.insert(s.key.clone(), v);
    }
    (out, missing)
}

// ---- the owner's side, from the dashboard ----

/// One row of the page for each installed plugin, in the shape of the others.
pub(crate) fn status(st: &Store) -> Result<Vec<Value>> {
    all(st)?.iter().map(|x| {
        let (values, missing) = effective(x);
        let on = granted(x, "use") == "full";
        let tired = x.runtime["failures"].as_u64().unwrap_or(0) >= TIRED;
        let state = if !on { "off" } else if missing || x.runtime["error"].is_string() { "attention" } else { "on" };
        let rows = permissions(&x.m).into_iter().map(|(key, label, default, options)| {
            let value = options.iter().find(|o| x.granted[key] == o.0).map_or(if x.granted[key].is_null() { default } else { "none" }, |o| o.0);
            json!({"key":key,"label":label,"value":value,"options":options.iter().map(|(v, l)| json!({"value":v,"label":l})).collect::<Vec<_>>()})
        }).collect::<Vec<_>>();
        let settings = x.m.settings.iter().map(|s| {
            let name = secret(&x.m.id, &s.key);
            let mut v = json!({"key":s.key,"label":s.label,"type":s.kind,"options":s.options,"help":s.help,"optional":s.optional});
            if s.kind == "secret" { v["configured"] = json!(!values[&s.key].is_null()); v["connection"] = json!(name); v["revision"] = json!(crate::credentials::revision(&name)) } else { v["value"] = values[&s.key].clone() }
            v
        }).collect::<Vec<_>>();
        Ok(json!({"api":null,"id":x.m.id,"name":x.m.name,"about":x.m.about,"state":state,"accounts":[],"permissions":rows,"people":null,
            "extension":{"version":x.m.version,"author":x.m.author,"homepage":x.m.homepage,"origin":x.origin,"settings":settings,"missing":missing,
                // On, but with nothing to start it.
                "waits":on && !x.m.on.is_empty() && granted(x, "messages") == "none",
                "actions":x.m.actions.iter().map(|a| json!({"name":a.name,"changes":a.changes})).collect::<Vec<_>>(),"starts":starts(&x.m),
                "error":x.runtime["error"],"error_at":x.runtime["error_at"],"stopped":tired,"last_run":x.runtime["last"]}}))
    }).collect()
}
/// When it runs without being asked, in the owner's words.
fn starts(m: &Manifest) -> Vec<String> {
    let mut out = m.on.iter().map(|e| match e.as_str() { "message" => "quando arriva un messaggio", "replied" => "quando Ghost risponde", "needs_you" => "quando serve una tua decisione", _ => "quando finisce una telefonata" }.to_owned()).collect::<Vec<_>>();
    if let Some(s) = &m.schedule { out.push(match (&s.at, s.every_minutes) { (Some(t), _) => format!("ogni giorno alle {t}"), (_, Some(n)) => format!("ogni {n} minuti"), _ => String::new() }) }
    out
}
/// The permissions of one plugin, from the same action that saves those of the others.
pub(crate) fn save(st: &Store, a: &Value) -> Result<()> {
    let x = find(st, a["id"].as_str().unwrap_or(""))?;
    let (mut next, known) = (x.granted.clone(), permissions(&x.m));
    ensure!(a["people"].is_null(), "this plugin has no people");
    for (k, v) in a["permissions"].as_object().context("invalid permissions")? {
        let p = known.iter().find(|p| p.0 == k).context("unknown permission")?;
        ensure!(p.3.iter().any(|o| *v == o.0), "invalid permission value");
        next[k] = v.clone();
    }
    keep(st, &x.m.id, "granted", &next)?;
    // Turned on or off: it starts from now, with a clean slate.
    if !a["permissions"]["use"].is_null() { keep(st, &x.m.id, "runtime", &json!({}))? }
    Ok(())
}
fn refused(e: &anyhow::Error) -> Value { json!({"refused":e.to_string()}) }
pub(crate) async fn invoke(s: &Arc<App>, action: &str, a: &Value) -> Result<Value> {
    let id = a["id"].as_str().unwrap_or("");
    match action {
        "extension_catalog" => return Ok(json!({"plugins":catalog(&s.store).await?})),
        // Read before it is installed: what it asks for, in words.
        "extension_check" => return Ok(match parse(a["manifest"].as_str().unwrap_or("")) { Ok(m) => described(&m), Err(e) => refused(&e) }),
        "extension_install" => {
            ensure!(a["confirmed"] == true, "explicit confirmation required");
            let (manifest, code, origin) = if a["community"].is_string() { community(a["community"].as_str().unwrap_or(""), a["at"].as_str().unwrap_or("")).await? }
                else { (a["manifest"].as_str().unwrap_or("").to_owned(), a["code"].as_str().unwrap_or("").to_owned(), "file") };
            if let Err(e) = install(&s.store, &manifest, &code, origin) { return Ok(refused(&e)) }
        }
        "extension_settings" => {
            let x = find(&s.store, id)?;
            let mut next = x.settings.clone();
            for (k, v) in a["settings"].as_object().context("invalid settings")? {
                let known = x.m.settings.iter().find(|s| s.key == *k && s.kind != "secret").context("unknown setting")?;
                ensure!(v.is_null() || fits(known, v), "invalid setting"); next[k] = v.clone();
            }
            keep(&s.store, id, "settings", &next)?;
        }
        "extension_remove" => { ensure!(a["confirmed"] == true, "explicit confirmation required"); remove(&s.store, id)? }
        _ => bail!("unknown dashboard action"),
    }
    crate::events::publish("integrations");
    crate::plugins::status(s).await
}
fn described(m: &Manifest) -> Value {
    json!({"id":m.id,"name":m.name,"about":m.about,"version":m.version,"author":m.author,"homepage":m.homepage,"starts":starts(m),
        "asks":permissions(m).into_iter().filter(|p| p.0 != "use").map(|p| p.1).collect::<Vec<_>>(),"actions":m.actions.iter().map(|a| json!({"name":a.name,"changes":a.changes})).collect::<Vec<_>>()})
}
/// A new plugin starts off. A new version keeps settings and data, and stays on only if it
/// asks for nothing it did not have.
fn install(st: &Store, manifest: &str, code: &str, origin: &str) -> Result<()> {
    let m = parse(manifest)?;
    ensure!(!code.trim().is_empty() && code.len() <= CODE, "index.js: missing, or longer than {} KB", CODE / 1000);
    let old = find(st, &m.id).ok();
    let same = old.as_ref().is_some_and(|x| x.m.permissions == m.permissions && x.m.on == m.on && x.m.schedule == m.schedule && x.origin == origin
        // An action that used to be shown first must not become silent.
        && x.m.actions.iter().all(|a| !a.changes || m.actions.iter().all(|b| b.id != a.id || b.changes)));
    let granted = old.as_ref().filter(|_| same).map_or_else(|| json!({}), |x| x.granted.clone());
    // A secret given for some hosts must not reach others.
    if old.as_ref().is_some_and(|x| x.m.permissions.network != m.permissions.network || x.origin != origin) { crate::credentials::forget(st, &format!("{SECRET}{}:", m.id))? }
    let mut c = st.0.lock()?;
    sql_query("INSERT INTO extensions(id,manifest,code,origin,granted) VALUES(?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET manifest=excluded.manifest,code=excluded.code,origin=excluded.origin,granted=excluded.granted,runtime='{}'")
        .bind::<Text, _>(&m.id).bind::<Text, _>(manifest).bind::<Text, _>(code).bind::<Text, _>(origin).bind::<Text, _>(granted.to_string()).execute(&mut *c)?;
    Ok(())
}
fn remove(st: &Store, id: &str) -> Result<()> {
    find(st, id)?;
    crate::credentials::forget(st, &format!("{SECRET}{id}:"))?;
    let mut c = st.0.lock()?;
    c.transaction::<_, anyhow::Error, _>(|c| {
        for sql in ["DELETE FROM extension_data WHERE extension=?", "DELETE FROM extensions WHERE id=?"] { sql_query(sql).bind::<Text, _>(id).execute(c)?; }
        Ok(())
    })
}

// ---- the community folder ----

async fn page(url: &str, accept: &str, limit: usize) -> Result<String> {
    let r = crate::provider_http::client()?.get(url).header("User-Agent", "GhostAnswer").header("Accept", accept).send().await.map_err(|_| anyhow::anyhow!("community unavailable"))?;
    ensure!(r.status().is_success(), "community unavailable");
    let (body, whole) = bounded(r, limit).await?;
    ensure!(whole, "community unavailable");
    Ok(String::from_utf8(body)?)
}
async fn bounded(mut r: reqwest::Response, limit: usize) -> Result<(Vec<u8>, bool)> {
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| anyhow::anyhow!("the answer broke off"))? {
        if body.len() + chunk.len() > limit { return Ok((body, false)) }
        body.extend_from_slice(&chunk);
    }
    Ok((body, true))
}
fn commit(v: &str) -> bool { v.len() == 40 && v.bytes().all(|b| b.is_ascii_hexdigit()) }
fn raw(at: &str, id: &str, file: &str) -> String { format!("https://raw.githubusercontent.com/{}/{at}/{}/{id}/{file}", COMMUNITY.0, COMMUNITY.1) }
/// Everything in the folder at one commit, kept for ten minutes: GitHub counts the requests.
async fn catalog(st: &Store) -> Result<Vec<Value>> {
    static KEPT: Mutex<Option<(std::time::Instant, Vec<Value>)>> = Mutex::new(None);
    let kept = KEPT.lock().ok().and_then(|k| k.as_ref().filter(|k| k.0.elapsed() < Duration::from_secs(600)).map(|k| k.1.clone()));
    let mut list = match kept {
        Some(l) => l,
        None => {
            let at = page(&format!("https://api.github.com/repos/{}/commits/main", COMMUNITY.0), "application/vnd.github.sha", 100).await?;
            ensure!(commit(at.trim()), "community unavailable");
            let at = at.trim().to_owned();
            let tree: Value = serde_json::from_str(&page(&format!("https://api.github.com/repos/{}/git/trees/{at}:{}?recursive=1", COMMUNITY.0, COMMUNITY.1), "application/vnd.github+json", 4_000_000).await?)?;
            let ids = tree["tree"].as_array().into_iter().flatten().filter_map(|f| f["path"].as_str()?.strip_suffix("/plugin.json")).filter(|id| word(id, '-')).map(str::to_owned).collect::<Vec<_>>();
            let found = futures_util::stream::StreamExt::collect::<Vec<_>>(futures_util::stream::StreamExt::buffered(futures_util::stream::iter(ids.into_iter().map(|id| { let at = at.clone(); async move {
                let m = parse(&page(&raw(&at, &id, "plugin.json"), "*/*", 32_000).await.ok()?).ok().filter(|m| m.id == id)?;
                let mut v = described(&m); v["at"] = json!(at); Some(v)
            } })), 8)).await.into_iter().flatten().collect::<Vec<_>>();
            if let Ok(mut k) = KEPT.lock() { *k = Some((std::time::Instant::now(), found.clone())) }
            found
        }
    };
    for v in &mut list { v["installed"] = find(st, v["id"].as_str().unwrap_or("")).map_or(Value::Null, |x| json!(x.m.version)) }
    Ok(list)
}
/// The files of the commit the owner was looking at, not of a later one.
async fn community(id: &str, at: &str) -> Result<(String, String, &'static str)> {
    ensure!(word(id, '-') && commit(at), "unknown plugin");
    let (manifest, code) = futures_util::future::try_join(page(&raw(at, id, "plugin.json"), "*/*", 32_000), page(&raw(at, id, "index.js"), "*/*", CODE)).await?;
    ensure!(parse(&manifest).is_ok_and(|m| m.id == id), "unknown plugin");
    Ok((manifest, code, "community"))
}

// ---- running ----

/// A plugin that is on and has something Ghost can do for the owner. `edition` is this very code.
#[derive(Clone)]
pub(crate) struct Ready { pub id: String, pub name: String, pub edition: String, pub changes: bool, pub actions: Vec<Action> }
pub(crate) fn ready(st: &Store) -> Result<Vec<Ready>> {
    Ok(all(st)?.into_iter().filter(|x| !x.m.actions.is_empty() && granted(x, "use") == "full" && !effective(x).1).map(|x| Ready {
        edition: crate::store::fingerprint("extension", &json!([x.m, x.code])), changes: granted(&x, "network") != "read", id: x.m.id, name: x.m.name, actions: x.m.actions }).collect())
}
/// For the owner's request. An action that changes things gets here only after the owner's yes.
/// "unknown" when something outside may have changed, "failed: ..." when surely nothing did.
pub(crate) async fn act(s: &Arc<App>, plugin: &Ready, action: &str, input: &Value) -> Result<Value> {
    let a = plugin.actions.iter().find(|a| a.id == action).context("gone")?;
    let touched = Arc::new(AtomicBool::new(false));
    run(s, &plugin.id, Some(&plugin.edition), a.changes, json!({"kind":"action","action":action,"input":input}), touched.clone()).await
        .map_err(|e| if touched.load(Ordering::Acquire) { anyhow::anyhow!("unknown") } else { anyhow::anyhow!("failed: {}", e.to_string().chars().take(300).collect::<String>()) })
}
fn lane(id: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LANES: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    LANES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_owned()).or_default().clone()
}
/// One job at a time for each plugin, so that what it keeps cannot be mixed up.
async fn run(s: &Arc<App>, id: &str, edition: Option<&str>, may_change: bool, mut job: Value, touched: Arc<AtomicBool>) -> Result<Value> {
    let turn = lane(id); let _turn = turn.lock().await;
    let _slot = SLOTS.acquire().await?;
    let x = find(&s.store, id)?;
    ensure!(granted(&x, "use") == "full", "the plugin is off");
    ensure!(edition.is_none_or(|e| e == crate::store::fingerprint("extension", &json!([x.m, x.code]))), "the plugin was updated");
    let (settings, missing) = effective(&x);
    ensure!(!missing, "a setting is missing");
    let tz = crate::companion::zone(&s.store);
    job["settings"] = json!(settings); job["code"] = json!(x.code); job["timezone"] = json!(tz.name());
    job["now"] = json!(chrono::Utc::now().with_timezone(&tz).to_rfc3339());
    let mut host = Host { s: s.clone(), id: id.to_owned(), may_change, touched, fetched: 0, written: 0, seen: None };
    let rt = tokio::runtime::Handle::current();
    let out = tokio::task::spawn_blocking(move || sandbox::run(&job, |q| rt.block_on(host.answer(q)))).await.map_err(|_| anyhow::anyhow!("stopped"))?;
    outcome(&s.store, id, &out)?;
    crate::ops_log::emit("plugin", if out.is_ok() { "done" } else { "failed" }, "", 1, 0);
    out
}
fn outcome(st: &Store, id: &str, out: &Result<Value>) -> Result<()> {
    let Ok(x) = find(st, id) else { return Ok(()) };
    let (mut r, now) = (x.runtime.clone(), chrono::Utc::now().timestamp());
    r["last"] = json!(now);
    match out {
        Ok(_) => { r["failures"] = json!(0); r["error"] = Value::Null }
        Err(e) => { r["failures"] = json!(r["failures"].as_u64().unwrap_or(0) + 1); r["error"] = json!(e.to_string().chars().take(400).collect::<String>()); r["error_at"] = json!(now) }
    }
    keep(st, id, "runtime", &r)?;
    if x.runtime["error"] != r["error"] { crate::events::publish("integrations") }
    Ok(())
}
/// Answers one running plugin. The permissions are read again at every request.
struct Host { s: Arc<App>, id: String, may_change: bool, touched: Arc<AtomicBool>, fetched: u8, written: u8, seen: Option<Extension> }
impl Host {
    async fn answer(&mut self, q: &Value) -> Result<Value> {
        let x = find(&self.s.store, &self.id)?;
        ensure!(granted(&x, "use") == "full", "the plugin was turned off");
        // Updated while it runs: this is no longer the code the owner has.
        ensure!(self.seen.get_or_insert_with(|| x.clone()).code == x.code, "the plugin was updated");
        let st = &self.s.store;
        let text = |k: &str| q[k].as_str().unwrap_or("");
        match text("op") {
            "log" => Ok(Value::Null),
            "fetch" => {
                self.fetched += 1; ensure!(self.fetched <= 30, "at most 30 requests each time");
                let level = granted(&x, "network");
                ensure!(level != "none", "the owner has not allowed the network");
                fetch(x.m.permissions.network.as_ref().map_or(&[][..], |n| &n.hosts), level == "full" && self.may_change, q, &self.touched).await
            }
            "tell" => {
                self.written += 1; ensure!(self.written <= 5, "at most 5 messages each time");
                ensure!(granted(&x, "tell") == "full", "the owner has not allowed \"tell\"");
                let said = text("text").trim(); ensure!(!said.is_empty() && said.len() <= 4000, "a message has 1 to 4000 bytes");
                ensure!(crate::companion::tell(&self.s, &format!("{}: {said}", x.m.name)).await?, "not delivered: WhatsApp is off, or Ghost is paused");
                Ok(json!(true))
            }
            "draft" => {
                self.written += 1; ensure!(self.written <= 5, "at most 5 messages each time");
                ensure!(granted(&x, "draft") == "full", "the owner has not allowed \"draft\"");
                let (chat, said) = (text("chat"), text("text").trim());
                ensure!(crate::autopilot::private_chat(chat) && !crate::organizer::owner_chat(&self.s.client, chat) && api::opens(st, chat, granted(&x, "messages")), "this chat is not one the plugin may read");
                ensure!(!said.is_empty() && said.len() <= 3000, "a message has 1 to 3000 bytes");
                let fp = st.conversation(chat, 20)?["context_fingerprint"].clone();
                let why = format!("{}: {}", x.m.name, text("why").chars().take(300).collect::<String>());
                let asked = crate::companion::ask_owner(&self.s, chat, "", "", &json!({"question":why,"draft":said}), fp.as_str().unwrap_or("")).await?;
                ensure!(asked.is_some(), "not the moment: it is night, Ghost is paused or may not write first to the owner");
                Ok(json!(true))
            }
            "get" => st.extension_get(&self.id, text("key")),
            "set" => st.extension_set(&self.id, text("key"), &q["value"]).map(|()| json!(true)),
            "keys" => st.extension_keys(&self.id),
            _ => bail!("unknown request"),
        }
    }
}
impl Store {
    fn extension_get(&self, id: &str, key: &str) -> Result<Value> {
        let mut c = self.read()?;
        let row = sql_query("SELECT value FROM extension_data WHERE extension=? AND key=?").bind::<Text, _>(id).bind::<Text, _>(key).load::<Text1>(&mut *c)?.pop();
        Ok(row.map(|r| serde_json::from_str(&r.value)).transpose()?.unwrap_or(Value::Null))
    }
    /// Null takes the key away.
    fn extension_set(&self, id: &str, key: &str, value: &Value) -> Result<()> {
        ensure!((1..=200).contains(&key.len()), "a key has 1 to 200 bytes");
        let text = value.to_string();
        let mut c = self.0.lock()?;
        c.transaction::<_, anyhow::Error, _>(|c| {
            sql_query("DELETE FROM extension_data WHERE extension=? AND key=?").bind::<Text, _>(id).bind::<Text, _>(key).execute(c)?;
            if value.is_null() { return Ok(()) }
            let used = sql_query("SELECT COALESCE(SUM(LENGTH(CAST(key AS BLOB))+LENGTH(CAST(value AS BLOB))),0) AS n FROM extension_data WHERE extension=?").bind::<Text, _>(id).get_result::<Size>(c)?.n;
            ensure!(used + (key.len() + text.len()) as i64 <= DATA, "the store is full: 1 MB for each plugin");
            sql_query("INSERT INTO extension_data(extension,key,value) VALUES(?,?,?)").bind::<Text, _>(id).bind::<Text, _>(key).bind::<Text, _>(&text).execute(c)?;
            Ok(())
        })
    }
    fn extension_keys(&self, id: &str) -> Result<Value> {
        let mut c = self.read()?;
        Ok(json!(sql_query("SELECT key AS value FROM extension_data WHERE extension=? ORDER BY key").bind::<Text, _>(id).load::<Text1>(&mut *c)?.into_iter().map(|r| r.value).collect::<Vec<_>>()))
    }
}

// ---- the network ----

/// An address of the internet: not this machine, not the network it runs in.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => { let [a, b, c, _] = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_broadcast() || v.is_documentation() || v.is_multicast() || a == 0 || a >= 240 || (a, b & 0xc0) == (100, 64) || (a, b, c) == (192, 0, 0) || (a, b & 0xfe) == (198, 18)) }
        IpAddr::V6(v) => { let s = v.segments(); s[0] & 0xe000 == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] == 0 || s[1] == 0xdb8)) }
    }
}
/// The name is resolved once, here, so what was checked is what is reached.
struct Outside;
impl reqwest::dns::Resolve for Outside {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| public(a.ip())).collect::<Vec<_>>();
            if found.is_empty() { return Err("not a public address".into()) }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
fn client() -> Result<reqwest::Client> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() { return Ok(c.clone()) }
    let c = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(15)).user_agent("GhostAnswer-plugin").dns_resolver(Arc::new(Outside)).build().map_err(|_| anyhow::anyhow!("network unavailable"))?;
    Ok(CLIENT.get_or_init(|| c).clone())
}
fn request(hosts: &[String], write: bool, q: &Value) -> Result<reqwest::Request> {
    let mut url = reqwest::Url::parse(q["url"].as_str().unwrap_or("")).map_err(|_| anyhow::anyhow!("invalid address"))?;
    let host = url.host_str().unwrap_or("").to_owned();
    ensure!(url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none(), "only https addresses, without a port or a user");
    ensure!(hosts.contains(&host), "host not allowed: {host}. Name it in permissions.network.hosts");
    for (k, v) in q["query"].as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) { url.query_pairs_mut().append_pair(k, v.as_str().map_or_else(|| v.to_string(), str::to_owned).as_str()); }
    let method = q["method"].as_str().unwrap_or("GET").to_ascii_uppercase();
    ensure!(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str()), "method not allowed: {method}");
    ensure!(write || matches!(method.as_str(), "GET" | "HEAD"), "{method} changes things: here only GET is allowed. Mark the action with \"changes\": true, ask for permissions.network.write, and let the owner allow it");
    let mut r = client()?.request(reqwest::Method::from_bytes(method.as_bytes())?, url);
    let headers = q["headers"].as_object().cloned().unwrap_or_default();
    ensure!(headers.len() <= 30, "at most 30 headers");
    for (k, v) in &headers {
        ensure!(!["host", "content-length", "transfer-encoding", "connection", "upgrade", "te", "trailer"].contains(&k.to_ascii_lowercase().as_str()), "header not allowed: {k}");
        r = r.header(k, v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    }
    if let Some(b) = q["body"].as_str() { ensure!(b.len() <= PAGE, "the body is longer than 1 MB"); r = r.body(b.to_owned()) }
    r.build().map_err(|_| anyhow::anyhow!("invalid request"))
}
async fn fetch(hosts: &[String], write: bool, q: &Value, touched: &AtomicBool) -> Result<Value> {
    let r = request(hosts, write, q)?;
    let reads = matches!(*r.method(), reqwest::Method::GET | reqwest::Method::HEAD);
    let r = client()?.execute(r).await;
    // Only a refusal, or a server never reached, surely left things as they were.
    if !reads && match &r { Ok(r) => !r.status().is_client_error(), Err(e) => !e.is_connect() } { touched.store(true, Ordering::Release) }
    let r = r.map_err(|e| anyhow::anyhow!("{}", if e.is_timeout() { "the server did not answer in time" } else { "the server cannot be reached" }))?;
    let status = r.status().as_u16();
    let headers = r.headers().iter().filter(|(k, _)| k.as_str() != "set-cookie").filter_map(|(k, v)| Some((k.to_string(), json!(v.to_str().ok()?)))).collect::<Map<_, _>>();
    let (body, whole) = bounded(r, PAGE).await?;
    ensure!(whole, "the answer is longer than 1 MB");
    Ok(json!({"status":status,"headers":headers,"body":String::from_utf8_lossy(&body)}))
}

// ---- events and times ----

/// The next time after `from`, in the owner's day.
fn upcoming(s: &Schedule, from: i64, tz: chrono_tz::Tz) -> Option<i64> {
    if let Some(n) = s.every_minutes { return Some(from + n * 60_000) }
    let (at, day) = (clock(s.at.as_deref()?)?, chrono::DateTime::from_timestamp_millis(from)?.with_timezone(&tz).date_naive());
    // The hour that does not exist when the clocks change: that day it is skipped.
    (0..3).filter_map(|n| tz.from_local_datetime(&(day + chrono::Duration::days(n)).and_time(at)).earliest()).map(|t| t.timestamp_millis()).find(|t| *t > from)
}
fn cursor(v: &Value) -> Option<api::Cursor> { v["messages"].as_i64().zip(v["activity"].as_i64()).map(|(messages, activity)| api::Cursor { messages, activity }) }
/// What this plugin has to do now, noted before it is done: a crash can lose a job, never repeat it.
fn due(st: &Store, x: &Extension, ahead: &mut HashMap<String, api::Cursor>, now: i64, tz: chrono_tz::Tz) -> Result<Vec<Value>> {
    let (mut r, mut jobs) = (x.runtime.clone(), vec![]);
    if let Some(s) = &x.m.schedule {
        match r["next"].as_i64() {
            Some(t) if t > now => {}
            // Long past, after a stop: a morning message does not belong in the evening.
            t => { r["next"] = json!(upcoming(s, now, tz)); if t.is_some_and(|t| s.at.is_none() || now - t < 3 * 3_600_000) { jobs.push(json!({"kind":"schedule"})) } }
        }
    }
    let read = granted(x, "messages");
    if !x.m.on.is_empty() && read != "none" {
        let saved = cursor(&r["cursor"]);
        let mut at = match (saved, ahead.get(&x.m.id)) { (Some(s), Some(a)) => api::Cursor { messages: s.messages.max(a.messages), activity: s.activity.max(a.activity) }, (Some(s), None) => s, (None, _) => api::ends(st)? };
        for _ in 0..20 {
            let (to, event) = api::next(st, at, now, read)?;
            let end = to == at; at = to;
            // The API keeps an older name for this one.
            let event = event.map(|mut e| { if e["type"] == "bea_replied" { e["type"] = json!("replied") } e });
            match event { Some(e) if x.m.on.iter().any(|o| e["type"] == **o) => jobs.push(json!({"kind":"event","event":e})), None if end => break, _ => {} }
        }
        ahead.insert(x.m.id.clone(), at);
        if saved.is_none() || jobs.iter().any(|j| j["kind"] == "event") { r["cursor"] = json!({"messages":at.messages,"activity":at.activity}) }
    } else { ahead.remove(&x.m.id); if !r["cursor"].is_null() { r["cursor"] = Value::Null } }
    if r != x.runtime { keep(st, &x.m.id, "runtime", &r)? }
    Ok(jobs)
}
async fn wake(s: &Arc<App>, ahead: &mut HashMap<String, api::Cursor>) -> Result<()> {
    if s.store.pause()? { return Ok(()) }
    let (now, tz) = (chrono::Utc::now().timestamp_millis(), crate::companion::zone(&s.store));
    let mut work = vec![];
    for x in all(&s.store)? {
        let ready = granted(&x, "use") == "full" && x.runtime["failures"].as_u64().unwrap_or(0) < TIRED && (!x.m.on.is_empty() || x.m.schedule.is_some());
        if ready && !effective(&x).1 { work.push((x.m.id.clone(), due(&s.store, &x, ahead, now, tz)?)) } else { ahead.remove(&x.m.id); }
    }
    futures_util::future::join_all(work.into_iter().map(|(id, jobs)| async move {
        // Nobody asked for these: what they may change outside is what the owner allowed in advance.
        for job in jobs { let _ = run(s, &id, None, true, job, Arc::default()).await; }
    })).await;
    Ok(())
}
pub async fn events(s: Arc<App>) {
    let mut ahead = HashMap::new();
    while s.client_running.load(Ordering::Acquire) {
        let _ = wake(&s, &mut ahead).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn base() -> Value { json!({"ghost":1,"id":"meteo-casa","name":"Meteo","about":"Le previsioni.","version":"1.0.0","actions":[{"id":"previsioni","name":"Previsioni","about":"Il tempo dei prossimi giorni","changes":false}]}) }
    fn with(k: &str, v: Value) -> Value { let mut m = base(); m[k] = v; m }
    fn put(st: &Store, m: &Value, origin: &str) { install(st, &m.to_string(), "export default{}", origin).unwrap() }
    fn grant(st: &Store, v: Value) { save(st, &json!({"id":"meteo-casa","permissions":v})).unwrap() }

    #[test]
    fn a_description_is_read_whole_or_refused_with_the_reason() {
        let m = parse(&base().to_string()).unwrap();
        assert_eq!(m.actions[0].input, json!({"type":"object","properties":{}}));
        // The same cases hold for the command that checks a plugin outside Ghost: plugins/test.mjs.
        let cases: Value = serde_json::from_str(include_str!("extension_cases.json")).unwrap();
        for c in cases["cases"].as_array().unwrap() {
            let mut m = cases["base"].clone();
            for (k, v) in c["with"].as_object().unwrap() { m[k] = v.clone() }
            match (parse(&m.to_string()), c["wrong"].as_str()) { (Ok(_), None) => {}, (Err(e), Some(w)) if e.to_string().contains(w) => {}, (r, w) => panic!("{}: {w:?}, {r:?}", c["with"]) }
        }
    }
    #[test]
    fn a_plugin_starts_off_and_gets_only_what_it_asked_and_was_given() {
        let st = store(); put(&st, &with("permissions", json!({"network":{"hosts":["a.example.com"],"write":true},"messages":true,"tell":true})), "file");
        let x = || find(&st, "meteo-casa").unwrap();
        for k in ["use", "network", "messages", "tell", "draft"] { assert_eq!(granted(&x(), k), "none", "{k}") }
        assert!(ready(&st).unwrap().is_empty());
        grant(&st, json!({"use":"full"}));
        assert_eq!(["network", "messages", "tell", "draft"].map(|k| granted(&x(), k)), ["full", "none", "full", "none"]);
        assert_eq!(ready(&st).unwrap()[0].actions.len(), 1);
        grant(&st, json!({"network":"read","messages":"approved"}));
        assert_eq!((granted(&x(), "network"), granted(&x(), "messages")), ("read", "approved"));
        for bad in [json!({"draft":"full"}), json!({"messages":"yes"}), json!({"root":"full"})] { assert!(save(&st, &json!({"id":"meteo-casa","permissions":bad})).is_err()) }
        grant(&st, json!({"use":"none"})); assert_eq!(granted(&x(), "network"), "none");
    }
    #[test]
    fn a_new_version_that_asks_more_is_off_again_and_keeps_its_data() {
        let st = store(); let mut m = with("permissions", json!({"tell":true})); put(&st, &m, "file");
        grant(&st, json!({"use":"full"})); st.extension_set("meteo-casa", "k", &json!([1])).unwrap();
        m["version"] = json!("1.0.1"); put(&st, &m, "file");
        assert_eq!(granted(&find(&st, "meteo-casa").unwrap(), "use"), "full");
        m["permissions"]["network"] = json!({"hosts":["a.example.com"]}); put(&st, &m, "file");
        assert_eq!(granted(&find(&st, "meteo-casa").unwrap(), "use"), "none");
        grant(&st, json!({"use":"full"})); put(&st, &m, "community");
        assert_eq!(granted(&find(&st, "meteo-casa").unwrap(), "use"), "none", "same name from somewhere else");
        assert_eq!(st.extension_get("meteo-casa", "k").unwrap(), json!([1]));
        remove(&st, "meteo-casa").unwrap();
        assert!(!installed(&st, "meteo-casa") && st.extension_get("meteo-casa", "k").unwrap().is_null());
    }
    #[test]
    fn an_action_that_stops_saying_it_changes_things_is_off_again() {
        let st = store(); let mut m = base(); m["actions"][0]["changes"] = json!(true); put(&st, &m, "file"); grant(&st, json!({"use":"full"}));
        m["actions"][0]["changes"] = json!(false); put(&st, &m, "file");
        assert_eq!(granted(&find(&st, "meteo-casa").unwrap(), "use"), "none");
    }
    #[test]
    fn requests_leave_only_for_the_named_hosts_and_change_nothing_by_surprise() {
        let hosts = ["api.example.com".to_owned()];
        let r = request(&hosts, false, &json!({"url":"https://api.example.com/v1?a=1","query":{"città":"Roma","n":2,"x":null},"headers":{"x-key":"k"}})).unwrap();
        assert_eq!((r.url().as_str(), r.headers()["x-key"].to_str().unwrap()), ("https://api.example.com/v1?a=1&citt%C3%A0=Roma&n=2", "k"));
        for url in ["http://api.example.com/", "https://api.example.com:8443/", "https://evil.example.com/", "https://api.example.com@evil.example.com/", "https://u:p@api.example.com/", "https://api.example.com.evil.com/", "file:///etc/passwd", "https://127.0.0.1/", ""] { assert!(request(&hosts, true, &json!({"url":url})).is_err(), "{url}") }
        let post = json!({"url":"https://api.example.com/","method":"post","body":"x"});
        assert!(request(&hosts, false, &post).unwrap_err().to_string().contains("changes") && request(&hosts, true, &post).is_ok());
        assert!(request(&hosts, true, &json!({"url":"https://api.example.com/","headers":{"Host":"evil"}})).is_err());
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fd12::1", "fe80::1", "::ffff:10.0.0.1", "2002:0a00:0001::"] { assert!(!public(ip.parse().unwrap()), "{ip}") }
        for ip in ["1.1.1.1", "185.199.108.133", "2606:4700::1111"] { assert!(public(ip.parse().unwrap()), "{ip}") }
    }
    #[test]
    fn what_a_plugin_keeps_has_a_limit() {
        let st = store();
        assert!(st.extension_set("a", "k", &json!("x".repeat(DATA as usize))).is_err());
        st.extension_set("a", "k", &json!("x".repeat(900_000))).unwrap(); st.extension_set("a", "k", &json!("y".repeat(900_000))).unwrap();
        assert!(st.extension_set("a", "j", &json!("x".repeat(200_000))).is_err() && st.extension_set("b", "j", &json!("x".repeat(200_000))).is_ok());
        assert_eq!(st.extension_keys("a").unwrap(), json!(["k"]));
        st.extension_set("a", "k", &Value::Null).unwrap(); assert_eq!(st.extension_keys("a").unwrap(), json!([]));
    }
    #[test]
    fn times_follow_the_owners_clock_and_a_late_morning_is_skipped() {
        let tz = chrono_tz::Europe::Rome; let ms = |t: &str| chrono::DateTime::parse_from_rfc3339(t).unwrap().timestamp_millis();
        let at = Schedule { every_minutes: None, at: Some("07:30".into()) };
        assert_eq!(upcoming(&at, ms("2026-12-30T07:29:00+01:00"), tz), Some(ms("2026-12-30T07:30:00+01:00")));
        assert_eq!(upcoming(&at, ms("2026-12-30T07:30:00+01:00"), tz), Some(ms("2026-12-31T07:30:00+01:00")));
        assert_eq!(upcoming(&at, ms("2027-03-27T12:00:00+01:00"), tz), Some(ms("2027-03-28T07:30:00+02:00")));
        let st = store(); put(&st, &with("schedule", json!({"at":"07:30"})), "file"); grant(&st, json!({"use":"full"}));
        let turn = |t: &str| due(&st, &find(&st, "meteo-casa").unwrap(), &mut HashMap::new(), ms(t), tz).unwrap().len();
        // Turned on in the middle of the day it does not start at once.
        assert_eq!(["2026-12-30T12:00:00+01:00", "2026-12-31T07:31:00+01:00", "2026-12-31T07:32:00+01:00", "2027-01-01T15:00:00+01:00", "2027-01-02T07:30:00+01:00"].map(|t| turn(t)), [0, 1, 0, 0, 1]);
    }
    #[test]
    fn events_reach_a_plugin_once_and_only_from_the_chats_it_may_read() {
        let st = store(); let now = chrono::Utc::now().timestamp_millis(); let (a, b) = ("1@lid", "2@lid");
        let write = |chat: &str, id: &str| st.ingest(crate::store::Message { chat: chat.into(), id: id.into(), sender: chat.into(), timestamp: now.to_string(), own: 0, text: format!("ciao {id}") }).unwrap();
        let mut m = with("on", json!(["message"])); m["permissions"] = json!({"messages":true}); put(&st, &m, "file");
        let r = crate::assistant::hash(&st.policy(a).unwrap()); st.set_person_level(a, "propone", &r).unwrap();
        grant(&st, json!({"use":"full"})); write(a, "x0");
        let mut ahead = HashMap::new();
        let mut turn = || due(&st, &find(&st, "meteo-casa").unwrap(), &mut ahead, now, chrono_tz::Europe::Rome).unwrap().iter().map(|j| j["event"]["message"]["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert!(turn().is_empty(), "not allowed to read");
        grant(&st, json!({"messages":"approved"})); assert!(turn().is_empty(), "nothing from before");
        write(b, "x1"); write(a, "x2"); assert_eq!(turn(), ["ciao x2"]); assert!(turn().is_empty());
        write(a, "x3"); let mut fresh = HashMap::new();
        assert_eq!(due(&st, &find(&st, "meteo-casa").unwrap(), &mut fresh, now, chrono_tz::Europe::Rome).unwrap().len(), 1, "after a restart");
    }
    #[test]
    fn a_plugin_that_keeps_failing_says_why() {
        let st = store(); put(&st, &base(), "file"); grant(&st, json!({"use":"full"}));
        for _ in 0..TIRED { outcome(&st, "meteo-casa", &Err(anyhow::anyhow!("manca la città"))).unwrap() }
        let v = &status(&st).unwrap()[0];
        assert_eq!((&v["state"], &v["extension"]["error"], &v["extension"]["stopped"]), (&json!("attention"), &json!("manca la città"), &json!(true)));
        grant(&st, json!({"use":"full"})); assert_eq!(status(&st).unwrap()[0]["state"], "on");
        assert!(status(&st).unwrap()[0].to_string().len() < 2000);
    }
}
