//! The owner's own timing: how long they usually take to answer this person,
//! and how long a message takes to type. Measured from the archive, never set.
use crate::App;
use anyhow::Result;
use diesel::sql_types::{BigInt, Integer, Text};
use diesel::{QueryableByName, RunQueryDsl, SqliteConnection, sql_query};
use sha2::{Digest, Sha256};

const MINUTE: i64 = 60_000;
/// An exchange is "hot" while the owner has written in the last minutes.
const HOT: i64 = 10 * MINUTE;
/// Longer silences say that the owner was away, not how they answer.
const MAX_GAP: i64 = 6 * 60 * MINUTE;
/// The owner wants quick answers: their habits only vary the first two minutes.
const MAX_DELAY: i64 = 2 * MINUTE;
const ENOUGH: usize = 5;

#[derive(QueryableByName)]
pub(crate) struct Row {
    #[diesel(sql_type = BigInt)] pub ms: i64,
    #[diesel(sql_type = Integer)] pub own: i32,
    #[diesel(sql_type = Integer)] pub auto: i32,
}
/// Same message, same number: a restart never changes the wait.
fn draw(seed: &str) -> f64 {
    let d = Sha256::digest(seed.as_bytes());
    u16::from_be_bytes([d[0], d[1]]) as f64 / u16::MAX as f64
}
/// Rows are oldest first. Returns the waits in hot exchanges and the others.
fn gaps(rows: &[Row]) -> (Vec<i64>, Vec<i64>) {
    let (mut hot, mut cold) = (vec![], vec![]);
    let mut last_own = i64::MIN / 2;
    for w in rows.windows(2) {
        if w[0].own != 0 { last_own = w[0].ms }
        if w[0].own != 0 || w[1].own == 0 || w[1].auto != 0 { continue }
        let gap = w[1].ms - w[0].ms;
        if !(0..=MAX_GAP).contains(&gap) { continue }
        if w[0].ms - last_own <= HOT { hot.push(gap) } else { cold.push(gap) }
    }
    (hot, cold)
}
fn urgent(text: &str) -> bool {
    let t = format!(" {} ", text.to_lowercase().split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>().join(" "));
    [" urgente ", " emergenza ", " aiuto ", " subito ", " è importante ", " rispondimi "].iter().any(|w| t.contains(w))
}
/// Recent messages of this chat, oldest first; `auto` marks what Ghost sent.
pub(crate) fn recent(c: &mut SqliteConnection, chat: &str, except: &str) -> Result<Vec<Row>> {
    let mut rows = sql_query("SELECT m.ms,m.own,CASE WHEN m.own<>0 AND (EXISTS(SELECT 1 FROM dispatch d WHERE d.remote_id=m.id AND d.remote_id<>'') OR EXISTS(SELECT 1 FROM auto_reply_events e WHERE e.chat=? AND e.remote=m.id AND e.remote<>'')) THEN 1 ELSE 0 END AS auto FROM (SELECT id,own,rowid AS rid,(CASE WHEN CAST(timestamp AS INTEGER)<100000000000 THEN CAST(timestamp AS INTEGER)*1000 ELSE CAST(timestamp AS INTEGER) END) AS ms FROM messages WHERE chat=? AND id<>? ORDER BY ms DESC,rid DESC LIMIT 800) m ORDER BY m.ms DESC,m.rid DESC")
        .bind::<Text, _>(chat).bind::<Text, _>(chat).bind::<Text, _>(except).load::<Row>(c)?;
    rows.reverse();
    Ok(rows)
}
/// How long the owner would take to answer this message. Zero without history.
pub fn reply_delay(c: &mut SqliteConnection, chat: &str, id: &str, now: i64) -> Result<i64> {
    let rows = recent(c, chat, id)?;
    let (hot, cold) = gaps(&rows);
    let is_hot = rows.iter().rev().find(|r| r.own != 0).is_some_and(|r| now - r.ms <= HOT);
    let mut waits = if is_hot { hot.clone() } else { cold.clone() };
    if waits.len() < ENOUGH { waits = hot.into_iter().chain(cold).collect() }
    if waits.len() < ENOUGH { return Ok(0) }
    waits.sort_unstable();
    // The middle of the owner's habits: neither instant nor forgotten.
    let at = 0.2 + 0.5 * draw(&format!("{chat}\0{id}"));
    let wait = waits[((waits.len() - 1) as f64 * at).round() as usize].min(MAX_DELAY);
    #[derive(QueryableByName)]
    struct Body { #[diesel(sql_type = Text)] text: String }
    let body = sql_query("SELECT text FROM messages WHERE chat=? AND id=?").bind::<Text, _>(chat).bind::<Text, _>(id).load::<Body>(c)?.pop();
    Ok(if body.is_some_and(|b| urgent(&b.text)) { wait.min(MINUTE / 2) } else { wait })
}
/// Milliseconds a thumb needs for this text.
pub fn typing_ms(text: &str) -> u64 {
    let n = text.chars().count() as f64;
    ((700.0 + n * 55.0) * (0.85 + 0.3 * draw(text))).clamp(1000.0, 9000.0) as u64
}
async fn type_out(s: &App, jid: &whatsapp_rust::Jid, text: &str) {
    let short = std::time::Duration::from_secs(3);
    let _ = tokio::time::timeout(short, s.client.chatstate().send_composing(jid)).await;
    tokio::time::sleep(std::time::Duration::from_millis(typing_ms(text))).await;
}
/// Read what arrived, then type. Cosmetic: a failure never blocks the reply.
pub async fn before_first(s: &App, chat: &str, text: &str) {
    let Ok(jid) = chat.parse::<whatsapp_rust::Jid>() else { return };
    if let Ok(v) = s.store.conversation(chat, 20) {
        let rows = v["messages"].as_array().into_iter().flatten().take_while(|m| m["is_from_me"] != true).collect::<Vec<_>>();
        let ids = rows.iter().filter_map(|m| m["id"].as_str()).collect::<Vec<_>>();
        if crate::autopilot::private_chat(chat) && !ids.is_empty() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s.client.mark_as_read(&jid, None, &ids)).await;
        }
    }
    type_out(s, &jid, text).await;
}
pub async fn before_next(s: &App, chat: &str, text: &str) {
    if let Ok(jid) = chat.parse::<whatsapp_rust::Jid>() { type_out(s, &jid, text).await }
}
pub async fn stop_typing(s: &App, chat: &str) {
    if let Ok(jid) = chat.parse::<whatsapp_rust::Jid>() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s.client.chatstate().send_paused(&jid)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    fn add(st: &Store, id: &str, ms: i64, own: i32) {
        st.ingest(crate::store::Message { chat: "1@lid".into(), id: id.into(), sender: "1@lid".into(), timestamp: ms.to_string(), own, text: "ciao".into() }).unwrap();
    }
    #[test]
    fn waits_like_the_owner_and_only_with_enough_history() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let day = 24 * 60 * MINUTE;
        for i in 0..4 { add(&st, &format!("a{i}"), now - (i + 1) * day, 0); add(&st, &format!("b{i}"), now - (i + 1) * day + (10 + i) * MINUTE, 1) }
        let delay = |st: &Store, id: &str| reply_delay(&mut st.0.lock().unwrap(), "1@lid", id, now).unwrap();
        assert_eq!(delay(&st, "x"), 0);
        for i in 4..9 { add(&st, &format!("a{i}"), now - (i + 1) * day, 0); add(&st, &format!("b{i}"), now - (i + 1) * day + (10 + i) * MINUTE, 1) }
        let d = delay(&st, "x");
        assert!(d == MAX_DELAY && d == delay(&st, "x"));
        st.ingest(crate::store::Message { chat: "1@lid".into(), id: "u".into(), sender: "1@lid".into(), timestamp: now.to_string(), own: 0, text: "è urgente!".into() }).unwrap();
        assert!(delay(&st, "u") <= MINUTE / 2);
    }
    #[test]
    fn hot_exchanges_are_measured_apart() {
        let r = |ms: i64, own: i32, auto: i32| Row { ms, own, auto };
        let (hot, cold) = gaps(&[r(0, 0, 0), r(20 * MINUTE, 1, 0), r(21 * MINUTE, 0, 0), r(21 * MINUTE + 9000, 1, 0), r(22 * MINUTE, 0, 0), r(23 * MINUTE, 1, 1)]);
        assert_eq!((hot, cold), (vec![9000], vec![20 * MINUTE]));
    }
    #[test]
    fn longer_text_takes_longer_within_limits() {
        assert!(typing_ms("ok") >= 1000 && typing_ms("ok") < typing_ms(&"a".repeat(80)) && typing_ms(&"a".repeat(900)) <= 9000);
    }
}
