//! What the owner writes to Ghost, in the chat with oneself or with "@name" in a group:
//! which messages are for Ghost, and the few exact words that must work without a model. Everything else is plain language.

/// Marks what Ghost writes in the owner's own chat. The echo guard relies on it.
pub const PREFIX: &str = "Ghost — ";
/// Every mark ever used: messages from before a new name are still the assistant's.
const PREFIXES: [&str; 3] = [PREFIX, "Bea — ", "WaCopilot — "];
/// What the assistant answers to, in lower case. "bea" is its first name.
pub(crate) const NAMES: [&str; 3] = ["ghost", "ghostanswer", "bea"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word { Send, Delete, Add, Move, Confirm, Pause, Resume }

/// The whole message is one of these words, with or without the name. They are
/// matched exactly: confirming needs certainty, and pausing or resuming must work
/// when no model answers.
pub fn word(text: &str) -> Option<Word> {
    if text.len() > 120 { return None }
    let said = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !NAMES.contains(w)).collect::<Vec<_>>().join(" ");
    Some(match said.as_str() {
        "invia" => Word::Send,
        "elimina" => Word::Delete,
        "aggiungi" | "aggiungilo" => Word::Add,
        "sposta" | "spostalo" => Word::Move,
        "conferma" | "confermo" => Word::Confirm,
        "fermati" | "pausa" | "stop" | "mettiti in pausa" | "vai in pausa" | "sospenditi" => Word::Pause,
        "riprendi" | "riparti" | "riattivati" | "start" | "ricomincia" | "torna attivo" | "torna attiva" | "togli la pausa" => Word::Resume,
        _ => return None,
    })
}
/// What Ghost sends must never act as one of the owner's words.
pub fn accepts(text: &str) -> bool { word(text).is_some() }

fn bare(text: &str) -> &str { text.trim().trim_start_matches('/').trim_start() }
/// One of the names, or "/name", at the start, or "@name" anywhere. "Beatrice" is
/// somebody else, and "ghosting" or "un ghost" are ordinary words.
pub fn called(text: &str) -> bool {
    let t = bare(text).to_lowercase();
    mentioned(&t) || NAMES.iter().any(|name| t.strip_prefix(name).is_some_and(|rest| ends(name, rest)))
}
/// `rest` is what follows the name: nothing that makes it a longer word.
fn ends(name: &str, rest: &str) -> bool {
    !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
        && !(name == "ghost" && rest.strip_prefix('-').is_some_and(|r| r.starts_with(char::is_alphanumeric))) // "ghost-writer"
}
/// "@name" anywhere: the only way to call Ghost in a group, where a bare "Bea" may be a friend.
pub fn mentioned(text: &str) -> bool {
    let t = text.to_lowercase();
    NAMES.iter().any(|name| t.match_indices(&format!("@{name}")).any(|(i, m)| ends(name, &t[i + m.len()..]) && !t[..i].ends_with(|c: char| c.is_alphanumeric())))
}
/// The owner orders to answer in the group, so a request that the group cannot answer is not
/// moved to the private chat. Only an order that opens a sentence counts.
pub fn aloud(text: &str) -> bool {
    const ORDERS: [&str; 11] = ["rispondi", "rispondici", "rispondigli", "rispondile", "scrivi", "scrivilo", "scrivici", "dillo", "spiega", "spiegaci", "spiegalo"];
    const PLACES: [&[&str]; 3] = [&["qui"], &["a", "tutti"], &["in", "questo", "gruppo"]];
    text.to_lowercase().split(|c: char| matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '\n')).any(|sentence| {
        let words = sentence.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !NAMES.contains(w)).collect::<Vec<_>>();
        words.split(|w| matches!(*w, "e" | "poi" | "per" | "favore")).any(|part| part.first().is_some_and(|w| ORDERS.contains(w)) && PLACES.iter().any(|p| part[1..].starts_with(p)))
    })
}
/// The owner asks in a group, but wants to be the only one to read the answer.
pub fn in_private(text: &str) -> bool {
    const WAYS: [&[&str]; 3] = [&["in", "privato"], &["solo", "a", "me"], &["solo", "per", "me"]];
    let t = text.to_lowercase();
    let words = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
    WAYS.iter().any(|way| words.windows(way.len()).any(|w| w == *way))
}
/// What the owner writes in a group is for Ghost only with "@name" in the text.
pub fn group_request(media: &str, text: &str, forwarded: bool, file_name: &str) -> bool {
    media != "audio" && mentioned(text) && request(media, text, forwarded, false, file_name)
}
/// Only the name: the request is about the attached file or the quoted message.
pub fn only_called(text: &str) -> bool {
    called(text) && text.to_lowercase().split(|c: char| !c.is_alphanumeric()).all(|w| w.is_empty() || NAMES.contains(&w))
}
/// The request as the model reads it: an old habit such as "/status Marco" is just words.
pub fn plain(text: &str) -> &str { bare(text) }

/// Anything the owner may freely write to Ghost, several lines included.
pub fn free_text(text: &str) -> bool {
    let t = text.trim();
    !bare(t).is_empty() && t.len() <= 4000 && !PREFIXES.iter().any(|p| t.starts_with(p)) && !t.contains('\0')
}
fn only_links(text: &str) -> bool {
    text.split_whitespace().all(|w| { let w = w.to_lowercase(); w.starts_with("http://") || w.starts_with("https://") || w.starts_with("www.") })
}
/// A message is for Ghost when the owner says something in it. Forwarded messages,
/// and files, photos or links with no words, are the owner's own notes.
/// `recorded` is a voice note made here, not an audio file.
pub fn request(media: &str, text: &str, forwarded: bool, recorded: bool, file_name: &str) -> bool {
    if forwarded { return false }
    match media {
        "audio" => recorded,
        "" | "image" | "video" | "document" => free_text(text) && !only_links(text) && text.trim() != file_name.trim(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_words_work_with_or_without_the_name() {
        for x in ["invia", " Invia. ", "Bea, invia", "@Bea invia!", "Ghost, invia", "@GhostAnswer invia!"] { assert_eq!(word(x), Some(Word::Send), "{x}"); }
        for x in ["aggiungi", "Bea, aggiungilo!", "Ghost, aggiungilo!"] { assert_eq!(word(x), Some(Word::Add), "{x}"); }
        for x in ["conferma", "Ghost, confermo!"] { assert_eq!(word(x), Some(Word::Confirm), "{x}"); }
        for x in ["sposta", "Ghost, spostalo!"] { assert_eq!(word(x), Some(Word::Move), "{x}"); }
        assert_eq!(word("sposta il dentista a giovedì"), None);
        for x in ["fermati", "/stop", "Bea fermati", "@bea, mettiti in pausa", "Ghost fermati", "@ghost, mettiti in pausa"] { assert_eq!(word(x), Some(Word::Pause), "{x}"); }
        for x in ["riprendi", "/start", "/ start", "Bea, riprendi!", "/ghost riprendi", "torna attivo", "torna attiva"] { assert_eq!(word(x), Some(Word::Resume), "{x}"); }
        for x in ["aggiungi il dentista a giovedì", "invia a Luca il file", "riprendi con Marco", "/ start Pietro", "stop alle 9", "stop ghosting", "bea", "ghost", ""] { assert_eq!(word(x), None, "{x}"); }
    }
    #[test]
    fn the_name_calls_the_assistant_and_nobody_else() {
        for x in ["Bea chi mi aspetta?", "bea, ci sei?", "/bea riassumi", "/ Bea riassumi", "@Bea", "guarda qui @bea", "Bea",
            "Ghost chi mi aspetta?", "ghost, ci sei?", "/ghost riassumi", "/ Ghost riassumi", "@Ghost", "guarda qui @ghost", "Ghost", "GhostAnswer riassumi", "/ghostanswer", "ehi @GhostAnswer!"] { assert!(called(x), "{x}"); }
        for x in ["Beatrice arriva domani", "chiedi a Bea", "scrivi a info@bea.it", "@beatrice", "beato te", "",
            "mi ha ghostato", "ghostato di nuovo", "Ghosting: articolo da leggere", "è un ghost", "chiedi a Ghost", "ghost-writer da sentire", "@ghosting", "@ghost_rider", "@ghost-rider", "scrivi a info@ghost.it", "GhostAnswering"] { assert!(!called(x), "{x}"); }
        assert!(only_called("@Bea") && only_called("/bea!") && !only_called("Bea ciao") && !only_called(""));
        assert!(only_called("@Ghost") && only_called("/ghostanswer!") && !only_called("Ghost ciao") && !only_called("ghosting"));
    }
    #[test]
    fn old_slashes_are_plain_words_and_the_assistant_never_answers_itself() {
        assert!(free_text("Chi mi aspetta?\nE domani?") && free_text("/ start Pietro Esempio"));
        assert_eq!(plain("/ start Pietro Esempio"), "start Pietro Esempio");
        for x in ["Ghost — fatto", "Bea — fatto", "WaCopilot — fatto", "  ", "/"] { assert!(!free_text(x), "{x}"); }
    }
    #[test]
    fn only_what_the_owner_says_is_a_request() {
        assert!(request("", "comprare il latte", false, false, ""));
        assert!(request("", "@Bea https://example.com/a", false, false, "") && request("", "@Ghost https://example.com/a", false, false, ""));
        assert!(request("audio", "", false, true, ""));
        assert!(request("image", "@Bea", false, false, "") && request("document", "riassumilo", false, false, "contratto.pdf"));
        assert!(!request("", "comprare il latte", true, false, ""));
        assert!(!request("", "https://example.com/a\nwww.example.com", false, false, ""));
        assert!(!request("audio", "", false, false, "") && !request("audio", "", true, true, ""));
        assert!(!request("image", "", false, false, "") && !request("document", "contratto.pdf", false, false, "contratto.pdf"));
        assert!(!request("sticker", "ciao", false, false, ""));
    }
    #[test]
    fn in_a_group_only_the_at_sign_calls_the_assistant() {
        for x in ["@bea riassumi", "@Ghost riassumi", "che ne pensi @GhostAnswer?", "@Bea"] { assert!(mentioned(x) && group_request("", x, false, ""), "{x}"); }
        for x in ["Bea domani vieni?", "ghost, ci sei?", "/bea riassumi", "@beatrice ciao", "scrivi a info@bea.it", "@393400000001 ciao", ""] { assert!(!mentioned(x) && !group_request("", x, false, ""), "{x}"); }
        assert!(group_request("image", "@bea cos'è?", false, "") && !group_request("image", "", false, ""));
        assert!(!group_request("", "@bea riassumi", true, "") && !group_request("audio", "@bea", false, "") && !group_request("", "Ghost — chiedi a @bea", false, ""));
    }
    #[test]
    fn the_owner_can_ask_from_a_group_for_an_answer_nobody_else_sees() {
        for x in ["@bea in privato: chi è Luca?", "@Ghost riassumi, solo a me", "@bea rispondimi in privato", "@bea dimmelo solo per me"] { assert!(in_private(x), "{x}"); }
        for x in ["@bea funzioni?", "@bea chi porta il pallone?", "@bea chi viene, solo Luca?", "@bea è un privato o un'azienda?", ""] { assert!(!in_private(x), "{x}"); }
    }
    #[test]
    fn only_a_clear_order_is_answered_in_front_of_everybody() {
        for x in ["@bea rispondi qui: chi porta il pallone?", "@Ghost rispondi a tutti", "@bea riassumi e rispondi qui", "@bea riassumi, poi scrivilo qui", "Rispondi qui @bea", "@bea per favore rispondi qui",
            "@bea dillo a tutti", "@bea scrivi in questo gruppo a che ora si gioca"] { assert!(aloud(x), "{x}"); }
        for x in ["@bea riassumi", "@bea non rispondere qui", "@bea non rispondi qui", "@bea se rispondi qui si arrabbiano", "@bea qui si parla di cosa?", "@bea cosa scrivo qui?", "@bea cosa ha detto a tutti Luca?",
            "@bea scrivi nel gruppo famiglia che arrivo tardi", "@bea rispondi a Luca", ""] { assert!(!aloud(x), "{x}"); }
    }
}
