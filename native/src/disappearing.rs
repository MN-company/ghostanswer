//! Disappearing messages are read and kept like any other. Only what Ghost writes
//! follows the timer of the chat, so that its messages leave together with the others.
//! View-once messages are never read.
use crate::store::Store;
use anyhow::Result;
use diesel::{RunQueryDsl, sql_query, QueryableByName, SqliteConnection, sql_types::{BigInt, Text}};
use whatsapp_rust::{prelude::*, SendError, SendOptions, SendRequest, SendResult};

pub fn init(c: &mut SqliteConnection) -> Result<()> {
    sql_query("CREATE TABLE IF NOT EXISTS chat_timers(chat TEXT PRIMARY KEY,seconds INTEGER NOT NULL,at_ms INTEGER NOT NULL)").execute(c)?;
    Ok(())
}
/// The timer a message proves for its chat: 0 is off, None says nothing either way.
pub fn proven(m: &wa::Message, expiration: Option<u32>) -> Option<u32> {
    use wa::message::protocol_message::Type;
    let b = m.get_base_message();
    if let Some(p) = b.protocol_message.as_option() {
        return (p.r#type == Some(Type::EPHEMERAL_SETTING.into())).then(|| p.ephemeral_expiration.unwrap_or(0));
    }
    if let Some(s) = expiration.or_else(|| b.get_ephemeral_expiration()).filter(|s| *s > 0) { return Some(s) }
    // Reactions, votes and the like carry no timer even where one is on.
    (!m.is_ephemeral() && (m.text_content().is_some() || crate::media::descriptor(m).is_some())).then_some(0)
}
impl Store {
    pub fn set_timer(&self, chat: &str, seconds: u32, at_ms: i64) -> Result<()> {
        let mut c = self.0.lock().map_err(|_| anyhow::anyhow!("store unavailable"))?;
        // A chat without a row has no timer: only a change is worth writing.
        sql_query(if seconds == 0 { "UPDATE chat_timers SET seconds=?2,at_ms=?3 WHERE chat=?1 AND at_ms<=?3" }
            else { "INSERT INTO chat_timers(chat,seconds,at_ms) VALUES(?1,?2,?3) ON CONFLICT(chat) DO UPDATE SET seconds=excluded.seconds,at_ms=excluded.at_ms WHERE excluded.at_ms>=chat_timers.at_ms" })
            .bind::<Text, _>(chat).bind::<BigInt, _>(i64::from(seconds)).bind::<BigInt, _>(at_ms).execute(&mut *c)?;
        Ok(())
    }
    /// The same person can be written to under either verified address.
    pub fn timer(&self, chat: &str) -> Result<Option<u32>> {
        #[derive(QueryableByName)] struct Row { #[diesel(sql_type = BigInt)] seconds: i64 }
        let mut c = self.read()?;
        let row = sql_query("SELECT seconds FROM chat_timers WHERE chat=?1 OR chat IN (SELECT lid FROM people WHERE pn=?1 UNION SELECT pn FROM people WHERE lid=?1) ORDER BY at_ms DESC LIMIT 1")
            .bind::<Text, _>(chat).load::<Row>(&mut *c)?.pop();
        Ok(row.and_then(|r| u32::try_from(r.seconds).ok()).filter(|s| *s > 0))
    }
}
/// The one way a message leaves Ghost. An unreadable timer never stops the message.
pub async fn send(store: &Store, client: &Client, to: Jid, message: wa::Message) -> Result<SendResult, SendError> {
    let options = match store.timer(&to.to_string()) { Ok(Some(s)) => SendOptions::default().with_ephemeral_expiration(s), _ => SendOptions::default() };
    client.send(SendRequest::new(&to, message).with_options(options)).await
}

#[cfg(test)] mod tests {
    use super::*;
    use whatsapp_rust::protobuf::MessageField;
    const PN: &str = "1@s.whatsapp.net"; const LID: &str = "2@lid";
    #[test] fn a_message_proves_the_timer_and_a_reaction_does_not() {
        let mut m = wa::Message::text("ciao");
        assert_eq!(proven(&m, None), Some(0));
        assert!(m.set_ephemeral_expiration(86400));
        assert_eq!(proven(&m, Some(86400)), Some(86400)); assert_eq!(proven(&m, None), Some(86400));
        let mut reaction = wa::Message::default(); reaction.reaction_message = MessageField::some(Default::default());
        assert_eq!(proven(&reaction, None), None);
        let mut off = wa::Message::default(); let mut p = wa::message::ProtocolMessage::default();
        p.r#type = Some(wa::message::protocol_message::Type::EPHEMERAL_SETTING.into()); off.protocol_message = MessageField::some(p);
        assert_eq!(proven(&off, None), Some(0));
    }
    #[test] fn the_latest_timer_counts_under_both_addresses() {
        let s = Store::open(std::path::Path::new(":memory:")).unwrap();
        s.set_timer(PN, 0, 5).unwrap(); assert_eq!(s.timer(PN).unwrap(), None);
        s.set_timer(PN, 86400, 10).unwrap(); assert_eq!(s.timer(PN).unwrap(), Some(86400)); assert_eq!(s.timer(LID).unwrap(), None);
        s.remember_verified_person(PN, LID).unwrap(); assert_eq!(s.timer(LID).unwrap(), Some(86400));
        s.set_timer(PN, 0, 9).unwrap(); assert_eq!(s.timer(PN).unwrap(), Some(86400), "an older message changes nothing");
        s.set_timer(PN, 0, 11).unwrap(); assert_eq!(s.timer(PN).unwrap(), None);
    }
}
