//! One person as the owner sees them: how much Ghost may do there, what the owner
//! asked for that chat, and what Ghost knows. Three levels sit on top of the exact
//! policy that Rust enforces; nothing here can widen it without the owner.
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use diesel::{Connection, QueryableByName, RunQueryDsl, SqliteConnection, sql_query, sql_types::{BigInt, Text}};
use serde_json::{Value, json};

/// Scope written when the owner grants a level without adding instructions.
pub(crate) const ORDINARY: &str = "Conversazione ordinaria con questa persona.";

#[derive(QueryableByName)]
struct Count { #[diesel(sql_type=BigInt)] n: i64 }
#[derive(QueryableByName)]
struct Wish { #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] instructions: String }

pub fn init(c: &mut SqliteConnection) -> Result<()> {
    let old = sql_query("SELECT COUNT(*) AS n FROM sqlite_master WHERE type='table' AND name='v18_contact_settings'").get_result::<Count>(c)?.n;
    if old == 0 { return Ok(()) }
    // Instructions lived in two places. The policy keeps them; the table goes.
    c.transaction::<_, anyhow::Error, _>(|c| {
        for w in sql_query("SELECT chat,instructions FROM v18_contact_settings WHERE TRIM(instructions)<>''").load::<Wish>(c)? {
            let mut p = crate::assistant::policy(c, &w.chat)?;
            let own = instructions(&p);
            let mut text = if own.is_empty() { w.instructions } else { format!("{own}\n{}", w.instructions) };
            while text.len() > 2000 { text.pop(); }
            p["scope"] = json!(text);
            sql_query("INSERT INTO conversation_policies(chat,payload) VALUES(?,?) ON CONFLICT(chat) DO UPDATE SET payload=excluded.payload").bind::<Text, _>(&w.chat).bind::<Text, _>(p.to_string()).execute(c)?;
        }
        sql_query("DROP TABLE v18_contact_settings").execute(c)?;
        Ok(())
    })
}

/// What the owner wrote for this chat, without the text levels write by themselves.
pub(crate) fn instructions(p: &Value) -> String {
    p["scope"].as_str().map(str::trim).filter(|s| *s != ORDINARY && *s != crate::autopilot::GROUP_SCOPE).unwrap_or("").to_owned()
}
/// What the policy really allows now, in the owner's words.
pub(crate) fn level(p: &Value, group: bool) -> &'static str {
    let live = p["paused"] != true && p["confirmed_by_user"] == true && p["legacy_review_required"] != true
        && (p["expires_at"].is_null() || p["expires_at"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| t.timestamp_millis() > chrono::Utc::now().timestamp_millis()));
    match p["mode"].as_str() {
        // In a group an older permission is not enough: the owner chose this level there.
        Some("automatic") if live && (!group || crate::group::alone(p)) => "risponde",
        Some("automatic" | "draft") if live => "propone",
        _ => "osserva",
    }
}
fn level_changes(p: &Value, level: &str, group: bool) -> Result<Value> {
    let mode = match level { "osserva" => "on_request", "propone" => "draft", "risponde" => "automatic", _ => anyhow::bail!("invalid level") };
    // Observing still learns: only answering stops.
    let mut c = json!({"mode":mode,"paused":false,"allow_freeform":level!="osserva","expires_at":null,"confirmed_by_user":true});
    if level == "osserva" { return Ok(c) }
    if group {
        c["scope"] = json!(crate::autopilot::GROUP_SCOPE);
        c[crate::group::ALONE] = json!(level == "risponde");
        for k in ["media_enabled", "learn_persona", "organize_commitments"] { c[k] = json!(false) }
        for k in ["approved_reactions", "approved_sticker_ids"] { c[k] = json!([]) }
    } else if p["scope"].as_str().is_none_or(|s| s.trim().is_empty()) { c["scope"] = json!(ORDINARY) }
    Ok(c)
}

impl Store {
    pub fn set_person_level(&self, chat: &str, wanted: &str, revision: &str) -> Result<Value> {
        let group = crate::autopilot::group_chat(chat);
        let p = self.policy(chat)?;
        self.change_policy_checked(chat, &level_changes(&p, wanted, group)?, Some(revision))
    }
    /// Everything but the level. A chat that is only observed stays observed: saving
    /// opening hours must never switch old, suspended permissions back on.
    pub fn save_person_settings(&self, chat: &str, changes: &Value, revision: &str) -> Result<Value> {
        let group = crate::autopilot::group_chat(chat);
        let mut c = changes.clone();
        ensure!(c.as_object().is_some_and(|o| !o.is_empty() && ["mode", "paused", "allow_freeform", "confirmed_by_user", "expires_at", "approved_replies", crate::group::ALONE].iter().all(|k| !o.contains_key(*k))), "level is set separately");
        ensure!(!group || c.get("scope").is_none(), "group scope is fixed");
        if c["scope"].as_str().is_some_and(|s| s.trim().is_empty()) { c["scope"] = json!(ORDINARY) }
        c["confirmed_by_user"] = json!(true);
        if level(&self.policy(chat)?, group) == "osserva" { c["mode"] = json!("on_request"); c["paused"] = json!(false); c["allow_freeform"] = json!(false) }
        self.change_policy_checked(chat, &c, Some(revision))
    }
    /// Facts and commitments of this exact chat, for the owner only.
    pub fn person_card(&self, chat: &str) -> Result<Value> {
        let group = crate::autopilot::group_chat(chat);
        ensure!(group || crate::autopilot::private_chat(chat), "exact chat required");
        let p = self.policy(chat)?;
        let memories = self.records("memory", None, Some(chat), 200)?.into_iter().filter(crate::workspace::usable)
            .map(|r| json!({"text":r["data"]["text"],"confirmed":r["data"]["confirmed_by_user"]==true})).collect::<Vec<_>>();
        let work = self.records("work", None, Some(chat), 50)?.into_iter()
            .filter(|r| matches!(r["data"]["state"].as_str(), Some("open" | "waiting" | "proposed" | "snoozed")))
            .map(|r| json!({"title":r["data"]["title"],"due_at":r["data"]["due_at"]})).collect::<Vec<_>>();
        Ok(json!({"jid":chat,"name":self.memory_contact_name(chat)?,"group":group,"level":level(&p,group),
            "levels":["osserva","propone","risponde"],
            "fixed_replies":p["mode"]=="automatic"&&p["allow_freeform"]!=true,"open_to_group":p[crate::group::OPEN]==true,"writes_first":p[crate::outreach::ALONE]==true,"questions_checked":crate::gemini_decisions::enabled(),"instructions":instructions(&p),"revision":crate::assistant::hash(&p),"memories":memories,"work":work}))
    }
    /// The replies Ghost has ready and nobody has answered yet, newest first.
    pub fn waiting_replies(&self) -> Result<Vec<Value>> {
        #[derive(QueryableByName)]
        struct Ready { #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] mid: String, #[diesel(sql_type=Text)] reply: String, #[diesel(sql_type=Text)] state: String, #[diesel(sql_type=BigInt)] ms: i64 }
        let since = chrono::Utc::now().timestamp_millis() - 14 * 86_400_000;
        let rows = { let mut c = self.read()?; sql_query("SELECT chat,message_id AS mid,reply,state,updated_ms AS ms FROM auto_reply_events WHERE state IN ('draft_ready','needs_owner') AND updated_ms>? ORDER BY updated_ms DESC LIMIT 60").bind::<BigInt, _>(since).load::<Ready>(&mut *c)? };
        let mut out = Vec::new();
        for r in rows {
            let ctx = self.conversation(&r.chat, 1)?;
            if ctx["reply_to"] != r.mid.as_str() || matches!(ctx["task"]["state"].as_str(), Some("done" | "skip")) { continue }
            let text = ctx["messages"][0]["content"].as_str().unwrap_or("");
            let incoming = if crate::memory_backfill::credential_hint(text) { "[contenuto riservato]".into() } else { text.chars().take(600).collect::<String>() };
            out.push(json!({"jid":r.chat,"mid":r.mid,"name":self.memory_contact_name(&r.chat)?,"incoming":incoming,"reply":if r.state=="draft_ready"{r.reply}else{String::new()},"at":r.ms as f64/1000.0}));
        }
        Ok(out)
    }
}
/// The owner read this exact reply in the dashboard and pressed send.
pub async fn send_reply(s: &std::sync::Arc<crate::App>, chat: &str, mid: &str, text: &str) -> Result<Value> {
    let text = text.trim();
    ensure!(!text.is_empty() && text.len() <= 5000, "message required");
    ensure!(!crate::organizer::owner_chat(&s.client, chat), "self recipient blocked");
    ensure!(s.store.conversation(chat, 1)?["reply_to"] == mid, "stale context");
    let draft = s.store.prepare(chat, "", "", text, "")?;
    let id = draft["draft_id"].as_str().context("missing draft id")?;
    let r = crate::assistant::invoke(s.clone(), "send_draft", json!({"draft_id":id})).await?;
    let accepted = r["status"] == "accepted";
    if accepted { let _ = crate::proactive::mark_useful(&s.store, chat); }
    Ok(json!({"accepted":accepted,"must_not_retry":!accepted}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn rev(s: &Store, j: &str) -> String { crate::assistant::hash(&s.policy(j).unwrap()) }
    #[test]
    fn levels_map_to_the_enforced_policy_and_back() {
        let (s, j) = (store(), "123@lid");
        assert_eq!(s.person_card(j).unwrap()["level"], "osserva");
        for (wanted, mode) in [("propone", "draft"), ("risponde", "automatic"), ("osserva", "on_request")] {
            let p = s.set_person_level(j, wanted, &rev(&s, j)).unwrap();
            assert_eq!((p["mode"].as_str(), level(&p, false)), (Some(mode), wanted));
            assert_eq!(p["paused"], false);
        }
        assert!(s.set_person_level(j, "risponde", "old").is_err());
        assert!(s.set_person_level(j, "tutto", &rev(&s, j)).is_err());
    }
    #[test]
    fn instructions_survive_level_changes_and_default_text_stays_hidden() {
        let (s, j) = (store(), "123@lid");
        s.set_person_level(j, "propone", &rev(&s, j)).unwrap();
        assert_eq!(s.person_card(j).unwrap()["instructions"], "");
        s.change_policy_checked(j, &json!({"scope":"Dalle del tu.","confirmed_by_user":true}), None).unwrap();
        s.set_person_level(j, "risponde", &rev(&s, j)).unwrap();
        assert_eq!(s.person_card(j).unwrap()["instructions"], "Dalle del tu.");
    }
    #[test]
    fn saving_details_never_revives_suspended_permissions() {
        let (s, j) = (store(), "123@lid");
        s.set_person_level(j, "risponde", &rev(&s, j)).unwrap();
        s.change_policy_checked(j, &json!({"paused":true}), None).unwrap();
        let p = s.save_person_settings(j, &json!({"scope":"Breve.","learn_memory":true}), &rev(&s, j)).unwrap();
        assert_eq!((level(&p, false), p["mode"].as_str()), ("osserva", Some("on_request")));
        assert!(s.save_person_settings(j, &json!({"mode":"automatic"}), &rev(&s, j)).is_err());
        s.set_person_level(j, "risponde", &rev(&s, j)).unwrap();
        assert_eq!(level(&s.save_person_settings(j, &json!({"scope":""}), &rev(&s, j)).unwrap(), false), "risponde");
    }
    #[test]
    fn what_is_not_in_force_reads_as_observing() {
        let on = json!({"mode":"automatic","confirmed_by_user":true,"paused":false});
        assert_eq!(level(&on, false), "risponde");
        assert_eq!(level(&on, true), "propone");
        for (k, v) in [("paused", json!(true)), ("confirmed_by_user", json!(false)), ("legacy_review_required", json!(true)), ("expires_at", json!("2020-01-01T00:00:00Z"))] {
            let mut p = on.clone(); p[k] = v;
            assert_eq!(level(&p, false), "osserva", "{k}");
        }
    }
    #[test]
    fn groups_answer_alone_only_where_the_owner_chose_it() {
        let (s, j) = (store(), "123@g.us");
        assert!(s.set_person_level(j, "risponde", &rev(&s, j)).is_err());
        assert!(s.set_person_level(j, "propone", &rev(&s, j)).is_err());
        { let mut c = s.0.lock().unwrap(); sql_query("INSERT INTO group_directory(jid,subject) VALUES('123@g.us','Calcetto')").execute(&mut *c).unwrap(); }
        s.set_person_level(j, "propone", &rev(&s, j)).unwrap();
        assert_eq!(s.person_card(j).unwrap()["level"], "propone");
        assert!(crate::autopilot::group_policy(&s.policy(j).unwrap()));
        // What an older version called automatic in a group still only proposes.
        let old = s.change_policy_checked(j, &json!({"mode":"automatic","confirmed_by_user":true}), None).unwrap();
        assert_eq!(level(&old, true), "propone");
        assert!(s.change_policy_checked(j, &json!({"answers_alone":true}), None).is_err());
        assert!(s.save_person_settings(j, &json!({"answers_alone":true}), &rev(&s, j)).is_err());
        assert!(s.change_policy_checked("9@lid", &json!({"answers_alone":true,"mode":"automatic","allow_freeform":true,"scope":"x","confirmed_by_user":true}), None).is_err());
        assert_eq!(level(&s.set_person_level(j, "risponde", &rev(&s, j)).unwrap(), true), "risponde");
        assert_eq!(level(&s.change_policy_checked(j, &json!({"paused":true}), None).unwrap(), true), "osserva");
        s.change_policy_checked(j, &json!({"paused":false,"confirmed_by_user":true}), None).unwrap();
        // Going back takes the permission away for good.
        assert_eq!(s.set_person_level(j, "propone", &rev(&s, j)).unwrap()["answers_alone"], false);
        s.set_person_level(j, "risponde", &rev(&s, j)).unwrap();
        s.change_policy_checked(j, &json!({"mode":"draft","confirmed_by_user":true}), None).unwrap();
        assert_eq!(level(&s.change_policy_checked(j, &json!({"mode":"automatic","confirmed_by_user":true}), None).unwrap(), true), "propone");
    }
    #[test]
    fn old_contact_instructions_move_into_the_policy() {
        let s = store();
        s.set_person_level("123@lid", "propone", &rev(&s, "123@lid")).unwrap();
        { let mut c = s.0.lock().unwrap();
          sql_query("CREATE TABLE v18_contact_settings(chat TEXT PRIMARY KEY,priority INTEGER NOT NULL,instructions TEXT NOT NULL,revision INTEGER NOT NULL)").execute(&mut *c).unwrap();
          sql_query("INSERT INTO v18_contact_settings VALUES('123@lid',3,'Breve.',1),('456@lid',0,'Solo lavoro.',1)").execute(&mut *c).unwrap();
          init(&mut c).unwrap(); init(&mut c).unwrap(); }
        assert_eq!(s.person_card("123@lid").unwrap()["instructions"], "Breve.");
        assert_eq!(s.person_card("123@lid").unwrap()["level"], "propone");
        assert_eq!(s.person_card("456@lid").unwrap()["instructions"], "Solo lavoro.");
        assert_eq!(s.person_card("456@lid").unwrap()["level"], "osserva");
    }
    #[test]
    fn card_is_exact_to_the_chat() {
        let s = store();
        s.save_record("memory", None, json!({"chat_jid":"123@lid","text":"fixture","subject":"contact","confirmed_by_user":true})).unwrap();
        assert_eq!(s.person_card("123@lid").unwrap()["memories"].as_array().unwrap().len(), 1);
        assert!(s.person_card("456@lid").unwrap()["memories"].as_array().unwrap().is_empty());
        assert!(s.person_card("status@broadcast").is_err());
    }
}
