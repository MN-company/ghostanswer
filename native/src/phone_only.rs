//! Messages WhatsApp keeps on the phone and hides from linked devices, such as the
//! verification codes companies send. Ghost receives only an empty marker: who wrote
//! and when, never the words. So it can only tell the owner to look at the phone.
use crate::{App, store::Store};
use anyhow::Result;
use diesel::{QueryableByName, RunQueryDsl, sql_query, sql_types::{BigInt, Text}};
use std::{collections::HashMap, sync::Arc, time::{Duration, Instant}};
use whatsapp_rust::wacore::types::events::{UnavailableType, UndecryptableMessage};

pub struct Hidden { pub chat: String, pub id: String, pub name: String }

/// The phone may still hand over an ordinary message that arrived as a marker.
const GRACE: Duration = Duration::from_secs(45);
/// A company often sends the same code twice. One line per chat is enough.
const QUIET: Duration = Duration::from_secs(300);

/// Only a marker in a private chat, from someone else, that is not a view-once
/// message or an AI bot's answer.
pub fn wanted(u: &UndecryptableMessage) -> Option<Hidden> {
    let chat = u.info.source.chat.to_string();
    if !u.is_unavailable || u.info.source.is_from_me || !crate::autopilot::private_chat(&chat) { return None }
    if !matches!(u.unavailable_type, UnavailableType::Unknown | UnavailableType::Hosted) { return None }
    Some(Hidden { chat, id: u.info.id.to_string(), name: u.info.push_name.to_string() })
}

#[derive(QueryableByName)]
struct Count { #[diesel(sql_type = BigInt)] n: i64 }
fn arrived(st: &Store, chat: &str, id: &str) -> Result<bool> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT COUNT(*) AS n FROM messages WHERE chat=? AND id=?").bind::<Text, _>(chat).bind::<Text, _>(id).get_result::<Count>(&mut *c)?.n > 0)
}

pub fn notice(name: &str) -> String {
    format!("{name} ti ha scritto un messaggio che WhatsApp mostra solo sul telefono. Spesso è un codice di verifica: aprilo lì.")
}

fn who(st: &Store, h: &Hidden) -> String {
    let saved = st.memory_contact_name(&h.chat).unwrap_or_default();
    let shown: String = h.name.chars().filter(|c| !c.is_control()).take(80).collect();
    if saved.is_empty() || saved == "Contatto" { if shown.trim().is_empty() { "Un contatto".into() } else { shown } } else { saved }
}

pub async fn run(s: Arc<App>, mut rx: tokio::sync::mpsc::Receiver<Hidden>) {
    let mut told: HashMap<String, Instant> = HashMap::new();
    while let Some(h) = rx.recv().await {
        told.retain(|_, at| at.elapsed() < QUIET);
        if told.contains_key(&h.chat) { continue }
        told.insert(h.chat.clone(), Instant::now());
        let s = s.clone();
        tokio::spawn(async move {
            tokio::time::sleep(GRACE).await;
            if arrived(&s.store, &h.chat, &h.id).unwrap_or(false) { return }
            let sent = crate::companion::tell(&s, &notice(&who(&s.store, &h))).await.unwrap_or(false);
            crate::ops_log::emit("whatsapp", "phone_only_message", if sent { "told" } else { "not_told" }, 1, 0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn the_notice_names_the_sender_and_never_a_code() {
        let text = notice("Banca");
        assert!(text.starts_with("Banca "));
        assert!(!text.bytes().any(|b| b.is_ascii_digit()));
    }
    #[test] fn a_message_that_arrived_after_all_is_not_reported() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        assert!(!arrived(&st, "1@s.whatsapp.net", "A").unwrap());
        {
            let mut c = st.0.lock().unwrap();
            sql_query("INSERT INTO messages(chat,id,sender,timestamp,own,text) VALUES('1@s.whatsapp.net','A','1@s.whatsapp.net','1',0,'ciao')").execute(&mut *c).unwrap();
        }
        assert!(arrived(&st, "1@s.whatsapp.net", "A").unwrap());
    }
}
