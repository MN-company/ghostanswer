//! What Ghost may use and where: one list of plugins, each with the permissions the
//! owner set. Everyone who reads a plugin asks `level` first, right before
//! reading; a saved value that makes no sense counts as a no.
use crate::{App, store::Store};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::sync::Arc;

const SETTING: &str = "plugins";
const NONE: &str = "none";

/// Where the answer goes. `Asked` and `CallOut` are the owner's own initiative:
/// a message the owner asked Ghost to write, a call the owner had it make.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place { Owner, Chat, Asked, CallIn, CallOut }
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Access { None, Busy, Full }

struct Permission { key: &'static str, label: &'static str, default: &'static str, options: &'static [(&'static str, &'static str)] }
#[derive(PartialEq)]
enum People { Nobody, Known, Chosen }
struct Plugin { id: &'static str, name: &'static str, about: &'static str, people: People, permissions: &'static [Permission] }

const ON: &[(&str, &str)] = &[(NONE, "No"), ("full", "Sì")];
const PLUGINS: &[Plugin] = &[
    Plugin { id: "calendar", name: "Calendario", about: "Ghost guarda i tuoi impegni.", people: People::Known, permissions: &[
        Permission { key: "owner", label: "Con te", default: "full", options: ON },
        Permission { key: "chats", label: "Nelle chat", default: "busy", options: &[(NONE, "No"), ("busy", "Solo se sei libero o a lezione"), ("full", "Anche gli impegni")] },
        Permission { key: "calls", label: "Nelle telefonate", default: "busy", options: &[(NONE, "No"), ("busy", "Solo se sei libero"), ("full", "Anche gli impegni")] },
        Permission { key: "write", label: "Aggiunge, sposta ed elimina impegni", default: "owner", options: &[(NONE, "No"), ("owner", "Quando me lo chiedi tu"), ("ask", "Anche su mia proposta, dopo il tuo ok")] },
    ] },
    Plugin { id: "gmail", name: "Gmail", about: "Ghost legge la posta. Non può inviare, cancellare o segnare come letto.", people: People::Chosen, permissions: &[
        Permission { key: "owner", label: "Con te", default: "full", options: ON },
        Permission { key: "chats", label: "Nelle chat", default: NONE, options: &[(NONE, "No"), ("ask", "Dopo il tuo ok"), ("full", "Sì")] },
        Permission { key: "calls", label: "Nelle telefonate", default: NONE, options: ON },
    ] },
    Plugin { id: "contacts", name: "Rubrica", about: "Ghost riconosce le persone dai nomi della tua rubrica iCloud.", people: People::Nobody, permissions: &[
        Permission { key: "use", label: "Usa la rubrica", default: NONE, options: ON },
    ] },
    Plugin { id: "notifications", name: "Notifiche", about: "Ghost ti avvisa sul telefono con Bark.", people: People::Nobody, permissions: &[
        Permission { key: "use", label: "Manda notifiche", default: NONE, options: ON },
        Permission { key: "previews", label: "Mostra il testo dei messaggi", default: NONE, options: ON },
    ] },
    Plugin { id: "search", name: "Ricerca web", about: "Ghost cerca informazioni pubbliche, senza nomi né dati privati.", people: People::Nobody, permissions: &[
        Permission { key: "owner", label: "Con te", default: "full", options: ON },
        Permission { key: "calls", label: "Nelle telefonate", default: "full", options: ON },
    ] },
    Plugin { id: "apps", name: "Altre app", about: "Aggiungi un’app con il suo indirizzo MCP. Ghost la usa solo nella chat con te, quando glielo chiedi.", people: People::Nobody, permissions: &[
        Permission { key: "read", label: "Legge", default: "full", options: ON },
        Permission { key: "write", label: "Crea, modifica, invia ed elimina", default: "ask", options: &[(NONE, "No"), ("ask", "Dopo il tuo ok")] },
    ] },
    // Nothing here holds without the key, and only the owner creates it.
    Plugin { id: "api", name: "API", about: "Collega Ghost a n8n, Zapier, Make o ai tuoi script. Scrivono solo a te e dove Ghost risponde da solo.", people: People::Nobody, permissions: &[
        Permission { key: "send", label: "Manda messaggi", default: "full", options: ON },
        Permission { key: "read", label: "Legge le chat", default: "approved", options: &[(NONE, "No"), ("approved", "Chat di Ghost"), ("full", "Tutte")] },
        Permission { key: "memories", label: "Legge le memorie", default: "full", options: ON },
        Permission { key: "events", label: "Avvisa quando succede qualcosa", default: "full", options: ON },
    ] },
    // Nothing here holds until the owner says yes to ChatGPT in the dashboard.
    Plugin { id: "chatgpt", name: "ChatGPT", about: "Usi Ghost da ChatGPT sul web: legge le tue chat e fa quello che gli chiedi.", people: People::Nobody, permissions: &[
        Permission { key: "act", label: "Manda messaggi e cambia impostazioni", default: "full", options: ON },
    ] },
];
pub(crate) fn built_in(id: &str) -> bool { plugin(id).is_some() }
fn plugin(id: &str) -> Option<&'static Plugin> { PLUGINS.iter().find(|p| p.id == id) }
/// The value as one of the options: the default when never set, a no when unreadable.
fn chosen(p: &Permission, saved: &Value) -> &'static str {
    if saved.is_null() { return p.default }
    p.options.iter().find(|(v, _)| saved == v).map_or(NONE, |(v, _)| v)
}
fn known(st: &Store, ids: &[String]) -> bool {
    ids.iter().any(|id| crate::autopilot::private_chat(id) && st.policy(id).is_ok_and(|p| crate::contact_profile::level(&p, false) != "osserva"))
}
fn covers(st: &Store, p: &Plugin, saved: &Value, place: Place, ids: &[String]) -> bool {
    if p.people == People::Nobody { return true }
    if saved.is_null() || saved == "known" {
        // A chat gets here only through its own policy; a caller has to prove it.
        return p.people == People::Known && (place != Place::CallIn || known(st, ids))
    }
    let listed = |id: &str| saved.as_array().is_some_and(|l| l.iter().any(|v| v == id));
    // One person has two addresses: the choice holds for both once verified.
    ids.iter().any(|id| listed(id) || st.known_person(id).ok().flatten().is_some_and(|v| v["verified_identities"].as_array().into_iter().flatten().filter_map(Value::as_str).any(listed)))
}
/// What the owner allows here: one of the values offered for that permission.
pub fn level(st: &Store, id: &str, place: Place, ids: &[String]) -> &'static str {
    let Some(p) = plugin(id) else { return NONE };
    let key = match place { Place::Owner => "owner", Place::Chat | Place::Asked => "chats", Place::CallIn | Place::CallOut => "calls" };
    let (Some(permission), Ok(all)) = (p.permissions.iter().find(|x| x.key == key), st.dash_setting(SETTING)) else { return NONE };
    let value = chosen(permission, &all[id][key]);
    if value == NONE || place != Place::Owner && !covers(st, p, &all[id]["people"], place, ids) { NONE } else { value }
}
pub fn allows(st: &Store, id: &str, place: Place, ids: &[String]) -> Access {
    match level(st, id, place, ids) { "full" => Access::Full, "busy" => Access::Busy, _ => Access::None }
}
/// A permission that has nothing to do with places or people.
pub fn setting(st: &Store, id: &str, key: &str) -> &'static str {
    let permission = plugin(id).and_then(|p| p.permissions.iter().find(|x| x.key == key));
    st.dash_setting(SETTING).ok().zip(permission).map_or(NONE, |(all, x)| chosen(x, &all[id][key]))
}
/// Events are added, moved or deleted one by one, each after the owner approved it.
pub fn may_book(st: &Store) -> bool { setting(st, "calendar", "write") == "ask" }
/// The owner asking in their own chat is the ok itself: only "No" stops it.
pub fn owner_may_book(st: &Store) -> bool { setting(st, "calendar", "write") != NONE }

fn state(connected: bool, attention: bool) -> &'static str { if attention { "attention" } else if connected { "on" } else { "missing" } }
/// Everything the settings page needs, so that a new plugin needs no new page.
pub async fn status(s: &App) -> Result<Value> {
    let saved = s.store.dash_setting(SETTING)?;
    let (apple, google) = crate::calendar::accounts(&s.calendar).await;
    let (contacts, bark) = (crate::contacts_icloud::status(&s.store), crate::bark::status(&s.store));
    let chatgpt = crate::chatgpt::status(&s.store).unwrap_or(Value::Null);
    let rows = PLUGINS.iter().map(|p| {
        let account = |id: &str, name: &str, connection: &str, state: &str| json!({"id":id,"name":name,"connection":connection,"state":state});
        let google_state = |on: &Value, failing: bool| state(*on == true, google["configured"] == true && *on != true || failing);
        let accounts = match p.id {
            "calendar" => vec![
                account("icloud", "iCloud", "ICLOUD_CALENDAR", state(apple["configured"] == true, apple["credentials_present"] == true && apple["configured"] != true)),
                account("google", "Google", "GOOGLE_OAUTH", google_state(&google["connected"], false))],
            "gmail" => vec![account("google", "Google", "GOOGLE_OAUTH", google_state(&google["mail"], google["mail_failing"] == true))],
            "contacts" => vec![account("icloud", "iCloud", "ICLOUD_CONTACTS", state(contacts["configured"] == true, contacts["enabled"] == true && contacts["last_result"]["ok"] == false))],
            "api" | "apps" | "chatgpt" => vec![],
            "notifications" => vec![account("bark", "Bark", crate::credentials::BARK, state(bark["configured"] == true, false))],
            _ => vec![account("openrouter", "OpenRouter", "OPENROUTER_API_KEY", state(crate::config::ai(), false))],
        };
        let value = |x: &Permission| match (p.id, x.key) {
            ("contacts", _) => if contacts["enabled"] == true { "full" } else { NONE },
            ("notifications", "use") => if bark["enabled"] == true { "full" } else { NONE },
            ("notifications", _) => if bark["previews"] == true { "full" } else { NONE },
            _ => chosen(x, &saved[p.id][x.key]),
        };
        let permissions = p.permissions.iter().map(|x| json!({"key":x.key,"label":x.label,"value":value(x),
            "options":x.options.iter().map(|(v, l)| json!({"value":v,"label":l})).collect::<Vec<_>>()})).collect::<Vec<_>>();
        let apps = if p.id == "apps" { crate::mcp_apps::listed(&s.store) } else { Value::Null };
        let is = |w: &str| match p.id {
            "api" => w == state(crate::api::configured(&s.store), crate::api::failing(&s.store)),
            "apps" => w == state(apps.as_array().is_some_and(|l| !l.is_empty()), false),
            "chatgpt" => w == state(chatgpt["linked"] == true, false),
            _ => accounts.iter().any(|a| a["state"] == w),
        };
        let shown = if !is("on") { if is("attention") { "attention" } else { "missing" } } else if permissions.iter().all(|x| x["value"] == NONE) { "off" } else { "on" };
        let people = if p.people == People::Nobody { Value::Null } else {
            let list = &saved[p.id]["people"];
            let who = if list.is_array() { list.clone() } else if p.people == People::Known { json!("known") } else { json!([]) };
            let names = who.as_array().into_iter().flatten().filter_map(Value::as_str).map(|j| (j.to_owned(), json!(s.store.memory_contact_name(j).unwrap_or_default()))).collect::<serde_json::Map<_, _>>();
            json!({"value":who,"names":names,"can_be_known":p.people == People::Known})
        };
        let api = if p.id == "api" { crate::api::status(&s.store).unwrap_or(Value::Null) } else { Value::Null };
        json!({"api":api,"apps":apps,"chatgpt":if p.id == "chatgpt" { chatgpt.clone() } else { Value::Null },"id":p.id,"name":p.name,"about":p.about,"state":shown,"accounts":accounts,"permissions":permissions,"people":people})
    }).collect::<Vec<_>>();
    // The ones the owner installed follow, drawn the same way.
    Ok(json!({"plugins":rows.into_iter().chain(crate::extensions::status(&s.store)?).collect::<Vec<_>>()}))
}
/// The whole change is checked before any of it is saved.
fn change(saved: &Value, a: &Value) -> Result<Value> {
    let p = plugin(a["id"].as_str().context("plugin required")?).context("unknown plugin")?;
    let mut out = if saved.is_object() { saved.clone() } else { json!({}) };
    if !out[p.id].is_object() { out[p.id] = json!({}) }
    if !a["permissions"].is_null() {
        for (k, v) in a["permissions"].as_object().context("invalid permissions")? {
            let x = p.permissions.iter().find(|x| x.key == k).context("unknown permission")?;
            ensure!(x.options.iter().any(|(o, _)| v == o), "invalid permission value");
            out[p.id][k] = v.clone();
        }
    }
    match &a["people"] {
        Value::Null => {}
        v if v == "known" => { ensure!(p.people == People::Known, "people must be chosen"); out[p.id]["people"] = json!("known") }
        v => {
            ensure!(p.people != People::Nobody, "this plugin has no people");
            let mut list = v.as_array().context("invalid people")?.iter().map(|j| {
                let j = crate::normalize_recipient(j.as_str().context("invalid people")?).map_err(|_| anyhow::anyhow!("invalid people"))?;
                ensure!(crate::autopilot::private_chat(&j), "invalid people");
                Ok(j)
            }).collect::<Result<Vec<_>>>()?;
            list.sort(); list.dedup();
            out[p.id]["people"] = json!(list);
        }
    }
    Ok(out)
}
pub async fn save(s: Arc<App>, a: &Value) -> Result<Value> {
    if a["id"].as_str().is_some_and(|id| crate::extensions::installed(&s.store, id)) { crate::extensions::save(&s.store, a)?; return status(&s).await }
    let next = change(&s.store.dash_setting(SETTING)?, a)?;
    let asked = |k: &str| a["permissions"][k].as_str().map(|v| v != NONE);
    match a["id"].as_str() {
        // These two already keep their own switch.
        Some("contacts") => if let Some(on) = asked("use") { crate::contacts_icloud::invoke(s.clone(), "icloud_contacts_save", &json!({"enabled":on})).await?; },
        Some("notifications") => {
            let now = crate::bark::status(&s.store);
            crate::bark::invoke(&s, "bark_save", &json!({"enabled":asked("use").unwrap_or(now["enabled"] == true),"previews":asked("previews").unwrap_or(now["previews"] == true)})).await?;
        }
        _ => s.store.dash_save(SETTING, &next)?,
    }
    status(&s).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn set(st: &Store, a: Value) { st.dash_save(SETTING, &change(&st.dash_setting(SETTING).unwrap(), &a).unwrap()).unwrap() }
    fn ids(j: &str) -> Vec<String> { vec![j.into()] }
    #[test]
    fn without_a_choice_mail_stays_with_the_owner_and_the_calendar_says_only_free_or_busy() {
        let st = store();
        for place in [Place::Chat, Place::Asked, Place::CallIn, Place::CallOut] { assert_eq!(allows(&st, "gmail", place, &ids("1@lid")), Access::None, "{place:?}") }
        assert_eq!(allows(&st, "gmail", Place::Owner, &[]), Access::Full);
        assert_eq!(allows(&st, "calendar", Place::Chat, &ids("1@lid")), Access::Busy);
        assert_eq!(allows(&st, "calendar", Place::CallOut, &ids("1@lid")), Access::Busy);
        assert_eq!(allows(&st, "search", Place::CallIn, &[]), Access::Full);
        assert_eq!(allows(&st, "search", Place::Owner, &[]), Access::Full);
        assert_eq!(allows(&st, "search", Place::Chat, &ids("1@lid")), Access::None);
        assert!(!may_book(&st) && owner_may_book(&st));
        st.dash_save(SETTING, &json!({"calendar":{"write":"none"}})).unwrap();
        assert!(!owner_may_book(&st));
        st.dash_save(SETTING, &json!({"calendar":{"write":"ask"}})).unwrap();
        assert!(may_book(&st) && owner_may_book(&st));
    }
    #[test]
    fn a_caller_nobody_authorised_learns_nothing() {
        let st = store();
        let pn = "123@s.whatsapp.net";
        assert_eq!(allows(&st, "calendar", Place::CallIn, &ids(pn)), Access::None);
        assert_eq!(allows(&st, "calendar", Place::CallIn, &[]), Access::None);
        st.change_policy_checked(pn, &json!({"mode":"draft","scope":"fixture","confirmed_by_user":true}), None).unwrap();
        assert_eq!(allows(&st, "calendar", Place::CallIn, &ids(pn)), Access::Busy);
        st.change_policy_checked(pn, &json!({"paused":true}), None).unwrap();
        assert_eq!(allows(&st, "calendar", Place::CallIn, &ids(pn)), Access::None);
    }
    #[test]
    fn chosen_people_are_found_under_both_addresses_and_nobody_else_is() {
        let st = store();
        set(&st, json!({"id":"gmail","permissions":{"calls":"full","chats":"ask"},"people":["123@s.whatsapp.net"]}));
        assert_eq!(allows(&st, "gmail", Place::CallIn, &ids("456@lid")), Access::None);
        st.remember_verified_person("123@s.whatsapp.net", "456@lid").unwrap();
        assert_eq!(allows(&st, "gmail", Place::CallIn, &ids("456@lid")), Access::Full);
        assert_eq!(level(&st, "gmail", Place::Chat, &ids("456@lid")), "ask");
        assert_eq!(allows(&st, "gmail", Place::CallOut, &ids("789@lid")), Access::None);
        set(&st, json!({"id":"calendar","people":["123@s.whatsapp.net"]}));
        assert_eq!(allows(&st, "calendar", Place::CallOut, &ids("789@lid")), Access::None);
    }
    #[test]
    fn mail_never_opens_to_everybody_even_if_the_setting_says_so() {
        let st = store();
        assert!(change(&Value::Null, &json!({"id":"gmail","people":"known"})).is_err());
        st.dash_save(SETTING, &json!({"gmail":{"calls":"full","people":"known"}})).unwrap();
        assert_eq!(allows(&st, "gmail", Place::CallOut, &ids("1@lid")), Access::None);
    }
    #[test]
    fn nonsense_is_refused_when_saved_and_is_a_no_when_read() {
        for a in [json!({}), json!({"id":"x"}), json!({"id":"gmail","permissions":{"calls":"busy"}}), json!({"id":"gmail","permissions":{"send":"full"}}),
            json!({"id":"calendar","permissions":["full"]}), json!({"id":"calendar","people":["1@g.us"]}), json!({"id":"search","people":[]})] { assert!(change(&Value::Null, &a).is_err(), "{a}") }
        let st = store();
        st.dash_save(SETTING, &json!({"calendar":{"chats":true,"write":"yes","people":7}})).unwrap();
        assert_eq!(allows(&st, "calendar", Place::Chat, &ids("1@lid")), Access::None);
        assert_eq!(allows(&st, "calendar", Place::CallOut, &ids("1@lid")), Access::None);
        assert!(!may_book(&st));
    }
    #[test]
    fn a_change_touches_only_what_it_names() {
        let v = change(&json!({"gmail":{"owner":"none"},"calendar":{"write":"ask"}}), &json!({"id":"calendar","permissions":{"calls":"full"}})).unwrap();
        assert_eq!(v, json!({"gmail":{"owner":"none"},"calendar":{"write":"ask","calls":"full"}}));
    }
    #[test]
    fn every_default_is_one_of_the_options() {
        for p in PLUGINS { for x in p.permissions { assert!(x.options.iter().any(|(v, _)| *v == x.default) && x.options[0].0 == NONE, "{} {}", p.id, x.key) } }
    }
}
