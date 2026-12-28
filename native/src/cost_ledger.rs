//! What Ghost spends on AI this month, and the owner's optional monthly limit.
//! Only money that was really spent counts: the cost the provider reports, or
//! the tokens it reports at list price. Nothing is set aside before a request.
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use diesel::sql_types::{BigInt, Text};
use diesel::{Connection, QueryableByName, RunQueryDsl, SqliteConnection, sql_query};
use serde_json::{Value, json};

const MAX_MICROS: i64 = 1_000_000_000_000;
/// Gemini Decision list price: $0.10 for a million input tokens, output free.
const DECISION_MICROS_PER_MILLION: i64 = 100_000;
/// Gemini Live list price for one minute of sound in and out, $0.005 and $0.018.
const VOICE_MICROS_PER_MINUTE: u64 = 23_000;

pub fn init(c: &mut SqliteConnection) -> Result<()> {
    sql_query("CREATE TABLE IF NOT EXISTS v18_cost_settings(id INTEGER PRIMARY KEY CHECK(id=1),total INTEGER NOT NULL,audio INTEGER NOT NULL,revision INTEGER NOT NULL)").execute(c)?;
    sql_query("CREATE TABLE IF NOT EXISTS v18_cost_attempts(id TEXT PRIMARY KEY,period TEXT NOT NULL,class TEXT NOT NULL,reserved INTEGER NOT NULL,charged INTEGER NOT NULL,state TEXT NOT NULL)").execute(c)?;
    sql_query("CREATE INDEX IF NOT EXISTS v18_cost_period ON v18_cost_attempts(period,class)").execute(c)?;
    sql_query("CREATE TABLE IF NOT EXISTS v18_cost_provenance(id TEXT PRIMARY KEY,kind TEXT NOT NULL,model TEXT NOT NULL,created_ms INTEGER NOT NULL,source TEXT NOT NULL DEFAULT '',receipt_digest TEXT NOT NULL DEFAULT '')").execute(c)?;
    Ok(())
}

#[derive(QueryableByName)]
struct Config { #[diesel(sql_type=BigInt)] total: i64, #[diesel(sql_type=BigInt)] revision: i64 }
#[derive(QueryableByName)]
struct Amount { #[diesel(sql_type=BigInt)] n: i64 }
#[derive(QueryableByName)]
struct Key { #[diesel(sql_type=Text)] id: String }

fn config(c: &mut SqliteConnection) -> Result<Option<Config>> { Ok(sql_query("SELECT total,revision FROM v18_cost_settings WHERE id=1").load::<Config>(c)?.pop()) }
fn period() -> String { chrono::Utc::now().format("%Y-%m").to_string() }
fn spent(c: &mut SqliteConnection) -> Result<i64> {
    Ok(sql_query("SELECT COALESCE(SUM(charged),0) AS n FROM v18_cost_attempts WHERE period=?").bind::<Text, _>(period()).get_result::<Amount>(c)?.n)
}
/// No limit, or zero, means the owner lets Ghost spend what it needs.
fn exhausted(c: &mut SqliteConnection) -> Result<bool> {
    let limit = config(c)?.map_or(0, |v| v.total);
    Ok(limit > 0 && spent(c)? >= limit)
}

/// Opens one request on the ledger, in the transaction that counts it.
pub(crate) fn admit(c: &mut SqliteConnection, kind: &str, model: Option<&str>) -> Result<String> {
    ensure!(!kind.is_empty() && kind.len() <= 128 && model.is_none_or(|m| m.len() <= 300), "invalid cost metadata");
    ensure!(!exhausted(c)?, "monetary_budget_exhausted");
    let id = sql_query("SELECT lower(hex(randomblob(16))) AS id").get_result::<Key>(c)?.id;
    sql_query("INSERT INTO v18_cost_attempts(id,period,class,reserved,charged,state) VALUES(?,?,'ordinary',0,0,'open')").bind::<Text, _>(&id).bind::<Text, _>(period()).execute(c)?;
    sql_query("INSERT INTO v18_cost_provenance(id,kind,model,created_ms) VALUES(?,?,?,?)").bind::<Text, _>(&id).bind::<Text, _>(kind).bind::<Text, _>(model.unwrap_or("")).bind::<BigInt, _>(chrono::Utc::now().timestamp_millis()).execute(c)?;
    Ok(id)
}
/// Closes a request with what it cost. A failure reports no cost and adds none.
pub fn settle(st: &Store, id: &str, micros: Option<i64>) -> Result<()> {
    ensure!(micros.is_none_or(|n| (0..=MAX_MICROS).contains(&n)), "invalid cost");
    let mut c = st.0.lock()?;
    sql_query("UPDATE v18_cost_attempts SET charged=?,state=? WHERE id=? AND state='open'").bind::<BigInt, _>(micros.unwrap_or(0)).bind::<Text, _>(if micros.is_some() { "settled" } else { "unknown" }).bind::<Text, _>(id).execute(&mut *c)?;
    Ok(())
}
/// What one kind of request cost since a moment, model by model, in millionths of a dollar.
pub(crate) fn by_model(st: &Store, kind: &str, since_ms: i64) -> Result<Value> {
    #[derive(QueryableByName)]
    struct Row { #[diesel(sql_type=Text)] model: String, #[diesel(sql_type=BigInt)] requests: i64, #[diesel(sql_type=BigInt)] micros: i64 }
    let rows = sql_query("SELECT p.model AS model,COUNT(*) AS requests,COALESCE(SUM(a.charged),0) AS micros FROM v18_cost_attempts a JOIN v18_cost_provenance p ON p.id=a.id WHERE p.kind=? AND p.created_ms>=? GROUP BY p.model").bind::<Text, _>(kind).bind::<BigInt, _>(since_ms).load::<Row>(&mut *st.read()?)?;
    Ok(rows.into_iter().map(|r| (r.model, json!({"requests":r.requests,"micros":r.micros}))).collect::<serde_json::Map<_, _>>().into())
}
pub fn decision_cost(input_tokens: u64) -> i64 {
    (i64::try_from(input_tokens).unwrap_or(MAX_MICROS).saturating_mul(DECISION_MICROS_PER_MILLION) / 1_000_000 + 1).min(MAX_MICROS)
}
pub fn voice_cost(seconds: u64) -> i64 { i64::try_from(seconds.saturating_mul(VOICE_MICROS_PER_MINUTE).div_ceil(60)).unwrap_or(MAX_MICROS).min(MAX_MICROS) }

/// Requests used to be charged at the highest price they could ever reach, and
/// kept that price whenever the provider did not report the real one. Those of
/// this month are counted again from the tokens they used. Runs once: afterwards
/// no such row is left.
pub(crate) fn recount(c: &mut SqliteConnection) -> Result<Option<(i64, i64, i64)>> {
    #[derive(QueryableByName)]
    struct Group { #[diesel(sql_type=Text)] kind: String, #[diesel(sql_type=Text)] model: String, #[diesel(sql_type=BigInt)] n: i64 }
    #[derive(QueryableByName)]
    struct Used { #[diesel(sql_type=BigInt)] requests: i64, #[diesel(sql_type=BigInt)] input: i64, #[diesel(sql_type=BigInt)] output: i64 }
    c.transaction::<_, anyhow::Error, _>(|c| {
        let p = period();
        let groups = sql_query("SELECT COALESCE(p.kind,'') AS kind,COALESCE(p.model,'') AS model,COUNT(*) AS n FROM v18_cost_attempts a LEFT JOIN v18_cost_provenance p ON p.id=a.id WHERE a.period=? AND a.state IN('reserved','unknown') AND a.charged>0 GROUP BY 1,2").bind::<Text, _>(&p).load::<Group>(c)?;
        if groups.is_empty() { return Ok(None) }
        let (before, mut rows) = (spent(c)?, 0);
        for g in &groups {
            rows += g.n;
            let each = if g.kind.starts_with("live_session") { voice_cost(600) } else if g.kind.starts_with("voice_probe") { voice_cost(40) } else {
                let u = sql_query("SELECT COALESCE(SUM(requests),0) AS requests,COALESCE(SUM(input_tokens),0) AS input,COALESCE(SUM(output_tokens+thinking_tokens),0) AS output FROM v17_provider_meter WHERE day LIKE ?||'%' AND kind=? AND model=?").bind::<Text, _>(&p).bind::<Text, _>(&g.kind).bind::<Text, _>(&g.model).get_result::<Used>(c)?;
                if u.requests == 0 { 5_000 }
                else if g.model == crate::gemini_decisions::MODEL { decision_cost((u.input / u.requests).max(0) as u64) }
                // Above the list price of every text model Ghost has used.
                else { (u.input.saturating_mul(3) / 2 + u.output.saturating_mul(15) / 2) / u.requests + 1 }
            };
            sql_query("UPDATE v18_cost_attempts SET charged=MIN(charged,?),state='estimated' WHERE period=? AND state IN('reserved','unknown') AND charged>0 AND id IN(SELECT a.id FROM v18_cost_attempts a LEFT JOIN v18_cost_provenance p ON p.id=a.id WHERE COALESCE(p.kind,'')=? AND COALESCE(p.model,'')=?)")
                .bind::<BigInt, _>(each).bind::<Text, _>(&p).bind::<Text, _>(&g.kind).bind::<Text, _>(&g.model).execute(c)?;
        }
        Ok(Some((rows, before, spent(c)?)))
    })
}

impl Store {
    /// The owner's monthly limit is spent: no answer leaves until it is raised.
    pub(crate) fn budget_spent(&self) -> Result<bool> { exhausted(&mut *self.read()?) }
    /// Sets the monthly limit in millionths of a dollar. Zero removes it.
    pub fn v18_cost_configure(&self, total: i64, expected: i64) -> Result<Value> {
        ensure!((0..=MAX_MICROS).contains(&total), "invalid monetary budget");
        let mut c = self.0.lock()?;
        c.transaction::<_, anyhow::Error, _>(|c| {
            let old = config(c)?.map_or(0, |v| v.revision);
            ensure!(expected == old, "budget_revision_conflict");
            let revision = old.checked_add(1).context("revision overflow")?;
            sql_query("INSERT INTO v18_cost_settings(id,total,audio,revision) VALUES(1,?,0,?) ON CONFLICT(id) DO UPDATE SET total=excluded.total,audio=0,revision=excluded.revision").bind::<BigInt, _>(total).bind::<BigInt, _>(revision).execute(c)?;
            status(c)
        })
    }
    pub fn v18_cost_status(&self) -> Result<Value> { status(&mut *self.read()?) }
}
fn status(c: &mut SqliteConnection) -> Result<Value> {
    let (total, revision) = config(c)?.map_or((0, 0), |v| (v.total, v.revision));
    let used = spent(c)?;
    let unknown = sql_query("SELECT COUNT(*) AS n FROM v18_cost_attempts WHERE period=? AND state='unknown'").bind::<Text, _>(period()).get_result::<Amount>(c)?.n;
    Ok(json!({"configured":total>0,"total":total,"spent":used,"remaining":if total>0{json!((total-used).max(0))}else{Value::Null},"unknown_attempts":unknown,"revision":revision,"period":period(),"unit":"micro_usd","actual_billing_verified":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn ask(st: &Store) -> Result<String> { st.provider_reserve_model("autopilot", Some("fixture"), 1) }
    #[test]
    fn only_real_spending_uses_the_budget() {
        let st = store();
        st.v18_cost_configure(1000, 0).unwrap();
        // A failure, or an answer without a cost, takes nothing away.
        for _ in 0..50 { settle(&st, &ask(&st).unwrap(), None).unwrap(); }
        assert_eq!(st.v18_cost_status().unwrap()["remaining"], 1000);
        let id = ask(&st).unwrap();
        settle(&st, &id, Some(400)).unwrap();
        settle(&st, &id, Some(900)).unwrap();
        assert_eq!(st.v18_cost_status().unwrap()["spent"], 400);
        settle(&st, &ask(&st).unwrap(), Some(700)).unwrap();
        assert!(st.budget_spent().unwrap() && ask(&st).unwrap_err().to_string() == "monetary_budget_exhausted");
        assert_eq!(st.v18_cost_status().unwrap()["remaining"], 0);
        assert!(st.v18_cost_configure(5000, 0).is_err());
        st.v18_cost_configure(5000, 1).unwrap();
        assert!(ask(&st).is_ok());
        st.v18_cost_configure(0, 2).unwrap();
        assert!(!st.budget_spent().unwrap() && ask(&st).is_ok());
    }
    #[test]
    fn no_limit_still_shows_what_was_spent() {
        let st = store();
        settle(&st, &ask(&st).unwrap(), Some(30)).unwrap();
        let v = st.v18_cost_status().unwrap();
        assert_eq!((&v["configured"], &v["spent"], &v["remaining"]), (&json!(false), &json!(30), &Value::Null));
    }
    #[test]
    fn prices_follow_tokens_and_minutes() {
        assert_eq!((decision_cost(0), decision_cost(2_000)), (1, 201));
        assert_eq!((voice_cost(60), voice_cost(90), voice_cost(0)), (23_000, 34_500, 0));
    }
    #[test]
    fn old_reservations_are_counted_again_once() {
        let st = store();
        st.v18_cost_configure(1_000_000, 0).unwrap();
        let model = crate::gemini_decisions::MODEL;
        crate::provider_budget::record(&st, model, "autopilot", Some(&json!({"usage":{"total_input_tokens":2000}})), 1);
        let mut c = st.0.lock().unwrap();
        for (id, state, charged, kind, m) in [("a", "unknown", 600_000, "autopilot", model), ("b", "reserved", 300_000, "live_session_bounded", "voice"), ("c", "settled", 50, "autopilot", "text"), ("d", "unknown", 200_000, "", "")] {
            sql_query("INSERT INTO v18_cost_attempts VALUES(?,?,'ordinary',?,?,?)").bind::<Text, _>(id).bind::<Text, _>(period()).bind::<BigInt, _>(charged).bind::<BigInt, _>(charged).bind::<Text, _>(state).execute(&mut *c).unwrap();
            if !kind.is_empty() { sql_query("INSERT INTO v18_cost_provenance(id,kind,model,created_ms) VALUES(?,?,?,1)").bind::<Text, _>(id).bind::<Text, _>(kind).bind::<Text, _>(m).execute(&mut *c).unwrap(); }
        }
        assert!(exhausted(&mut c).unwrap());
        let after = 201 + voice_cost(600) + 50 + 5_000;
        assert_eq!(recount(&mut c).unwrap(), Some((3, 1_100_050, after)));
        assert_eq!(recount(&mut c).unwrap(), None);
        assert!(!exhausted(&mut c).unwrap());
    }
}
