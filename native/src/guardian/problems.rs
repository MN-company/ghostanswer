//! What can go wrong for the owner, in the owner's words, and what Ghost does about it.
//! One table: how long a problem must last before it counts, whether it is worth a
//! notification, and after how long Ghost restarts itself. A blip is never an incident.
use diesel::{Connection, RunQueryDsl, QueryableByName, sql_query, sql_types::{BigInt, Text}};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MIN: i64 = 60;
const HOUR: i64 = 3600;
/// A problem must stay away this long before it is called solved.
const CLEAR_SECS: i64 = 60;

pub(crate) struct Kind {
    pub key: &'static str,
    /// Seconds a problem must last before it is an incident.
    grace: i64,
    notify: bool,
    /// Ghost cannot read or answer while this is open.
    pub blocks: bool,
    /// Only the owner can fix it.
    owner: bool,
    /// Seconds after which Ghost restarts itself, when a restart can help.
    restart: Option<i64>,
    /// Seconds after which Claude is called, when a fix in the code may help.
    pub call: Option<i64>,
    pub title: &'static str,
    pub text: &'static str,
}
pub(crate) const KINDS: [Kind; 15] = [
    Kind { key: "whatsapp_logged_out", grace: 2 * MIN, notify: true, blocks: true, owner: true, restart: None, call: None,
        title: "WhatsApp ha scollegato Ghost", text: "Apri la dashboard e inquadra il nuovo QR dal telefono. Fino ad allora Ghost non legge e non risponde." },
    Kind { key: "whatsapp_disconnected", grace: 5 * MIN, notify: true, blocks: true, owner: false, restart: Some(10 * MIN), call: Some(HOUR),
        title: "Ghost non raggiunge WhatsApp", text: "Sta provando a ricollegarsi da solo. Nel frattempo non riceve e non risponde." },
    Kind { key: "live_gate_not_ready", grace: 5 * MIN, notify: true, blocks: true, owner: false, restart: Some(10 * MIN), call: Some(HOUR),
        title: "Ghost non riceve i messaggi nuovi", text: "È collegato a WhatsApp ma la sincronizzazione non si chiude. Se dura si riavvia da solo." },
    Kind { key: "worker_stopped", grace: 30, notify: true, blocks: true, owner: false, restart: Some(0), call: Some(30 * MIN),
        title: "Una parte di Ghost si è fermata", text: "Si riavvia da solo. I messaggi arrivati nel mezzo potrebbero restare senza risposta." },
    Kind { key: "archive_unreadable", grace: 2 * MIN, notify: true, blocks: true, owner: false, restart: Some(3 * MIN), call: None,
        title: "Ghost non legge il suo archivio", text: "Si riavvia da solo. Se l'avviso torna, controlla il disco del server." },
    Kind { key: "messages_dropped", grace: 0, notify: true, blocks: false, owner: false, restart: None, call: Some(0),
        title: "Ghost ha perso un messaggio", text: "Un messaggio in arrivo non è entrato in coda: guarda le chat recenti, potrebbe mancare una risposta." },
    Kind { key: "ai_unreachable", grace: 15 * MIN, notify: true, blocks: false, owner: false, restart: None, call: Some(6 * HOUR),
        title: "Un modello AI non risponde", text: "Ghost lo riprova da solo. Se dura, controlla credito e chiave del fornitore." },
    Kind { key: "ai_budget", grace: MIN, notify: true, blocks: true, owner: true, restart: None, call: None,
        title: "Il budget AI è finito", text: "Ghost non risponde finché non lo alzi, in Impostazioni." },
    Kind { key: "disk_low", grace: 5 * MIN, notify: true, blocks: false, owner: true, restart: None, call: None,
        title: "Spazio quasi finito", text: "Restano meno di 128 MB per l'archivio. Aumenta il disco del server prima che si riempia." },
    Kind { key: "calendar_unreachable", grace: 6 * HOUR, notify: true, blocks: false, owner: true, restart: None, call: None,
        title: "Il calendario non risponde da ore", text: "Probabilmente va ricollegato dalla dashboard. Ghost non propone orari finché non lo legge." },
    Kind { key: "backup_stale", grace: 3 * HOUR, notify: true, blocks: false, owner: false, restart: None, call: Some(24 * HOUR),
        title: "Il backup esterno è in ritardo", text: "Ghost riprova da solo. L'ultima copia valida resta al suo posto." },
    Kind { key: "background_work_failing", grace: 24 * HOUR, notify: true, blocks: false, owner: false, restart: None, call: Some(24 * HOUR),
        title: "Un lavoro in secondo piano non riesce da un giorno", text: "Le risposte non sono toccate, ma memoria, stile o indici non si aggiornano." },
    Kind { key: "memory_high", grace: 15 * MIN, notify: false, blocks: false, owner: false, restart: None, call: None,
        title: "Memoria quasi piena", text: "Ghost rimanda i lavori non urgenti finché si libera." },
    Kind { key: "reply_errors", grace: 0, notify: false, blocks: false, owner: false, restart: None, call: None,
        title: "Una risposta non è riuscita", text: "Si chiude quando la risposta successiva va a buon fine." },
    Kind { key: "reply_expired", grace: 0, notify: false, blocks: false, owner: false, restart: None, call: None,
        title: "Un messaggio è scaduto senza risposta", text: "Si chiude quando la risposta successiva va a buon fine." },
];
impl Kind {
    /// A single event, such as a lost message, is told once: there is no "solved" for it.
    pub fn tells(&self, opened: bool) -> bool { self.notify && (opened || self.grace > 0) }
}
pub(crate) fn kind(key: &str) -> Option<&'static Kind> { KINDS.iter().find(|k| k.key == key) }

#[derive(Debug, PartialEq)]
pub(crate) struct Change { pub key: &'static str, pub opened: bool, pub since: i64 }
struct Track { since: i64, last_seen: i64, open: bool }
/// Pure bookkeeping in epoch seconds: the caller says what is wrong now.
#[derive(Default)]
pub(crate) struct Tracker(BTreeMap<&'static str, Track>);
impl Tracker {
    /// Take over the incidents a previous process left open.
    pub fn adopt(&mut self, open: &[(String, i64)], now: i64) {
        for (key, since) in open { if let Some(k) = kind(key) { self.0.insert(k.key, Track { since: (*since).min(now), last_seen: now, open: true }); } }
    }
    pub fn observe(&mut self, active: &[&'static str], now: i64) -> Vec<Change> {
        let mut out = Vec::new();
        for key in active {
            let Some(k) = kind(key) else { continue };
            let t = self.0.entry(k.key).or_insert(Track { since: now, last_seen: now, open: false });
            t.last_seen = now;
            if !t.open && now - t.since >= k.grace { t.open = true; out.push(Change { key: k.key, opened: true, since: t.since }); }
        }
        self.0.retain(|key, t| {
            // A clock that steps back never closes an incident.
            if active.contains(key) || now - t.last_seen < CLEAR_SECS { return true }
            if t.open { out.push(Change { key, opened: false, since: t.since }); }
            false
        });
        out
    }
    pub fn open(&self) -> Vec<(&'static Kind, i64)> { KINDS.iter().filter_map(|k| self.0.get(k.key).filter(|t| t.open).map(|t| (k, t.since))).collect() }
    /// The problem that justifies a restart now, if any. `past` holds earlier restarts.
    pub fn restart_due(&self, active: &[&'static str], past: &[i64], now: i64) -> Option<&'static str> {
        let recent = past.iter().filter(|t| now - **t < 6 * HOUR).count();
        let gap = match recent { 0 => 0, 1 => MIN, 2 => 5 * MIN, 3 => 15 * MIN, _ => HOUR };
        KINDS.iter().filter(|k| active.contains(&k.key)).find(|k| {
            let (Some(after), Some(t)) = (k.restart, self.0.get(k.key)) else { return false };
            now - t.since >= after && past.last().is_none_or(|last| now - last >= gap.max(after))
        }).map(|k| k.key)
    }
}

#[derive(QueryableByName)] struct Row { #[diesel(sql_type=Text)] component: String, #[diesel(sql_type=BigInt)] at_ms: i64 }
#[derive(QueryableByName)] struct Count { #[diesel(sql_type=BigInt)] n: i64 }
/// Incidents left open by the previous process. Names this version does not know are closed in silence.
pub(crate) fn load(st: &crate::store::Store) -> anyhow::Result<Vec<(String, i64)>> {
    let mut c = st.0.lock().map_err(|_| anyhow::anyhow!("store unavailable"))?;
    let rows = sql_query("SELECT s.component AS component,COALESCE((SELECT MAX(i.at_ms) FROM guardian_incidents i WHERE i.component=s.component AND i.state='attention'),0) AS at_ms FROM guardian_incident_state s WHERE s.state='attention'").load::<Row>(&mut *c)?;
    let (known, old): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| kind(&r.component).is_some());
    for r in old { sql_query("DELETE FROM guardian_incident_state WHERE component=?").bind::<Text, _>(&r.component).execute(&mut *c)?; }
    Ok(known.into_iter().map(|r| (r.component, r.at_ms / 1000)).collect())
}
/// When Ghost last restarted itself, oldest first, in epoch seconds.
pub(crate) fn restarts(st: &crate::store::Store) -> anyhow::Result<Vec<i64>> {
    let rows = sql_query("SELECT kind AS component,at_ms FROM guardian_repairs WHERE kind='runtime_restart' ORDER BY seq DESC LIMIT 16").load::<Row>(&mut *st.read()?)?;
    Ok(rows.into_iter().rev().map(|r| r.at_ms / 1000).collect())
}
/// Write what changed. Opening and closing reach the phone through the durable outbox, in the same transaction.
pub(crate) fn save(st: &crate::store::Store, changes: &[Change], now: i64) -> anyhow::Result<()> {
    if changes.is_empty() { return Ok(()) }
    let mut c = st.0.lock().map_err(|_| anyhow::anyhow!("store unavailable"))?;
    c.transaction::<(), anyhow::Error, _>(|c| {
        for ch in changes {
            let state = if ch.opened { "attention" } else { "healthy" };
            let changed = sql_query("INSERT INTO guardian_incident_state(component,state) VALUES(?,?) ON CONFLICT(component) DO UPDATE SET state=excluded.state WHERE state<>excluded.state").bind::<Text, _>(ch.key).bind::<Text, _>(state).execute(c)?;
            if changed == 0 { continue }
            sql_query("INSERT INTO guardian_incidents(component,state,at_ms) VALUES(?,?,?)").bind::<Text, _>(ch.key).bind::<Text, _>(state).bind::<BigInt, _>(if ch.opened { ch.since } else { now } * 1000).execute(c)?;
            if kind(ch.key).is_some_and(|k| k.tells(ch.opened)) {
                sql_query("INSERT INTO activity(kind,record_id,state,created_ms) VALUES('bark_guardian',?,?,?)").bind::<Text, _>(ch.key).bind::<Text, _>(state).bind::<BigInt, _>(now * 1000).execute(c)?;
            }
        }
        sql_query("DELETE FROM guardian_incidents WHERE seq NOT IN (SELECT seq FROM guardian_incidents ORDER BY seq DESC LIMIT 512)").execute(c)?;
        Ok(())
    })
}
pub(crate) fn lasted(secs: i64) -> String {
    match secs.max(0) { s if s < 90 => "un minuto".into(), s if s < HOUR => format!("{} minuti", s / MIN), s if s < 2 * HOUR => "un'ora".into(), s if s < 48 * HOUR => format!("{} ore", s / HOUR), s => format!("{} giorni", s / (24 * HOUR)) }
}
/// Title and text for the owner. Never a name, a number or a message.
pub(crate) fn notice(st: &crate::store::Store, key: &str, state: &str) -> anyhow::Result<Option<(&'static str, String)>> {
    let Some(k) = kind(key) else { return Ok(None) };
    if state == "attention" { return Ok(Some((k.title, k.text.into()))) }
    if state != "healthy" { return Ok(None) }
    let mut c = st.read()?;
    let at = |c: &mut diesel::SqliteConnection, state: &str| sql_query("SELECT component,at_ms FROM guardian_incidents WHERE component=? AND state=? ORDER BY seq DESC LIMIT 1").bind::<Text, _>(key).bind::<Text, _>(state).load::<Row>(c).map(|r| r.first().map(|r| r.at_ms));
    let (opened, closed) = (at(&mut c, "attention")?, at(&mut c, "healthy")?);
    let (Some(opened), Some(closed)) = (opened, closed) else { return Ok(Some(("Problema risolto", format!("{}: ora è a posto.", k.title)))) };
    let restarts = sql_query("SELECT COUNT(*) AS n FROM guardian_repairs WHERE kind='runtime_restart' AND at_ms BETWEEN ? AND ?").bind::<BigInt, _>(opened).bind::<BigInt, _>(closed).get_result::<Count>(&mut *c)?.n;
    let how = if restarts > 0 { " Si è riavviato da solo." } else { "" };
    Ok(Some(("Problema risolto", format!("{}: ora è a posto, è durato {}.{how}", k.title, lasted((closed - opened) / 1000)))))
}
/// One line the dashboard can show as it is, then the details.
pub(crate) fn summary(open: &[(&'static Kind, i64)], starting: bool, recovery: bool, now: i64) -> Value {
    let rows = open.iter().map(|(k, since)| json!({"key":k.key,"title":k.title,"text":k.text,"since":since,"lasted":lasted(now - since),"owner_must_act":k.owner,"blocks":k.blocks})).collect::<Vec<_>>();
    let (level, title) = match open.iter().find(|(k, _)| k.blocks).or(open.first()) {
        None if starting => ("checking", "Ghost si sta avviando"),
        None => ("ok", "Tutto funziona"),
        Some((k, _)) if k.owner => ("needs_owner", k.title),
        Some((k, _)) if k.blocks => ("repairing", k.title),
        Some((k, _)) => ("degraded", k.title),
    };
    json!({"level":level,"title":title,"problems":rows,"self_repair":recovery,"checked_at":now})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> crate::store::Store { crate::store::Store::open(std::path::Path::new(":memory:")).unwrap() }
    const DOWN: [&str; 1] = ["whatsapp_disconnected"];

    #[test]
    fn a_blip_is_silent_and_a_lasting_fault_opens_once() {
        let mut t = Tracker::default();
        assert!(t.observe(&DOWN, 0).is_empty());
        assert!(t.observe(&[], 60).is_empty());
        assert!(t.observe(&DOWN, 1000).is_empty());
        assert_eq!(t.observe(&DOWN, 1300), vec![Change { key: DOWN[0], opened: true, since: 1000 }]);
        assert!(t.observe(&DOWN, 1330).is_empty());
        assert!(t.observe(&[], 1360).is_empty());
        assert_eq!(t.observe(&[], 1390), vec![Change { key: DOWN[0], opened: false, since: 1000 }]);
        assert!(t.open().is_empty());
    }
    #[test]
    fn a_standing_problem_never_hides_a_new_one() {
        // The old Guardian had one light for everything: a failed call kept it on for days.
        let mut t = Tracker::default();
        t.observe(&["ai_unreachable"], 0);
        assert_eq!(t.observe(&["ai_unreachable"], 900).len(), 1);
        t.observe(&["ai_unreachable", DOWN[0]], 90_000);
        let opened = t.observe(&["ai_unreachable", DOWN[0]], 90_300);
        assert_eq!(opened.iter().map(|c| c.key).collect::<Vec<_>>(), vec![DOWN[0]]);
    }
    #[test]
    fn restarts_come_after_the_wait_and_space_out() {
        let mut t = Tracker::default();
        t.observe(&DOWN, 0);
        assert_eq!(t.restart_due(&DOWN, &[], 599), None);
        assert_eq!(t.restart_due(&DOWN, &[], 600), Some(DOWN[0]));
        assert_eq!(t.restart_due(&DOWN, &[600], 1199), None);
        assert_eq!(t.restart_due(&DOWN, &[600], 1200), Some(DOWN[0]));
        assert_eq!(t.restart_due(&DOWN, &[600, 1200, 1800, 2700], 4000), None);
        assert_eq!(t.restart_due(&DOWN, &[600, 1200, 1800, 2700], 6300), Some(DOWN[0]));
        // Solved in the meantime, or in need of the owner: no restart.
        assert_eq!(t.restart_due(&[], &[], 5000), None);
        t.observe(&["whatsapp_logged_out"], 0);
        assert_eq!(t.restart_due(&["whatsapp_logged_out"], &[], 90_000), None);
        t.observe(&["worker_stopped"], 0);
        assert_eq!(t.restart_due(&["worker_stopped"], &[], 0), Some("worker_stopped"));
        assert_eq!(t.restart_due(&["worker_stopped"], &[0], 30), None);
        assert_eq!(t.restart_due(&["worker_stopped"], &[0], 60), Some("worker_stopped"));
    }
    #[test]
    fn an_incident_survives_a_restart_and_reaches_the_phone_twice() {
        let st = store();
        let mut t = Tracker::default();
        t.observe(&DOWN, 1000);
        save(&st, &t.observe(&DOWN, 1300), 1300).unwrap();
        crate::guardian::record_repair(&mut st.0.lock().unwrap(), "runtime_restart", 1, &json!({"reason":DOWN[0]}), 1_600_000).unwrap();
        assert_eq!(restarts(&st).unwrap(), [1600]);
        let mut t = Tracker::default();
        t.adopt(&load(&st).unwrap(), 1620);
        assert_eq!(t.open()[0].1, 1000);
        assert!(t.observe(&DOWN, 1650).is_empty());
        save(&st, &t.observe(&[], 1720), 1720).unwrap();
        #[derive(QueryableByName)] struct Out { #[diesel(sql_type=Text)] state: String }
        let rows = sql_query("SELECT state FROM activity WHERE kind='bark_guardian' ORDER BY seq").load::<Out>(&mut *st.read().unwrap()).unwrap();
        assert_eq!(rows.iter().map(|r| r.state.as_str()).collect::<Vec<_>>(), ["attention", "healthy"]);
        let (title, text) = notice(&st, DOWN[0], "healthy").unwrap().unwrap();
        assert_eq!(title, "Problema risolto");
        assert!(text.contains("12 minuti") && text.contains("riavviato da solo"), "{text}");
        assert!(load(&st).unwrap().is_empty());
    }
    #[test]
    fn incidents_of_the_old_guardian_are_dropped_without_a_word() {
        let st = store();
        sql_query("INSERT INTO guardian_incident_state(component,state) VALUES('runtime','attention'),('functional:outbound_voice_media_failed','attention')").execute(&mut *st.0.lock().unwrap()).unwrap();
        assert!(load(&st).unwrap().is_empty());
        assert_eq!(sql_query("SELECT (SELECT COUNT(*) FROM guardian_incident_state)+(SELECT COUNT(*) FROM activity WHERE kind='bark_guardian') AS n").get_result::<Count>(&mut *st.read().unwrap()).unwrap().n, 0);
    }
    #[test]
    fn quiet_kinds_stay_off_the_phone_and_every_kind_has_words() {
        let st = store();
        save(&st, &[Change { key: "reply_errors", opened: true, since: 1 }], 1).unwrap();
        assert_eq!(sql_query("SELECT COUNT(*) AS n FROM activity WHERE kind='bark_guardian'").get_result::<Count>(&mut *st.read().unwrap()).unwrap().n, 0);
        save(&st, &[Change { key: "messages_dropped", opened: true, since: 1 }], 1).unwrap();
        save(&st, &[Change { key: "messages_dropped", opened: false, since: 1 }], 90).unwrap();
        assert_eq!(sql_query("SELECT COUNT(*) AS n FROM activity WHERE kind='bark_guardian'").get_result::<Count>(&mut *st.read().unwrap()).unwrap().n, 1);
        for k in &KINDS { let (title, text) = notice(&st, k.key, "attention").unwrap().unwrap(); assert!(!title.is_empty() && !text.is_empty() && !text.contains('@')); }
        assert!(notice(&st, "unregistered", "attention").unwrap().is_none());
    }
    #[test]
    fn the_worst_problem_gives_the_headline() {
        assert_eq!(summary(&[], false, true, 10)["title"], "Tutto funziona");
        assert_eq!(summary(&[], true, true, 10)["level"], "checking");
        let open = [(kind("backup_stale").unwrap(), 0), (kind("whatsapp_logged_out").unwrap(), 0)];
        let v = summary(&open, false, true, 7200);
        assert_eq!((v["level"].as_str(), v["title"].as_str()), (Some("needs_owner"), Some("WhatsApp ha scollegato Ghost")));
        assert_eq!(v["problems"][0]["lasted"], "2 ore");
    }
}
