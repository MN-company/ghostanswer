//! What is coming that nobody wrote to Ghost about: birthdays, appointments that
//! clash or need something first, people the owner has not heard from for longer
//! than usual. Everything is derived from the archive, the address book and the
//! calendar at each look. The model decides whether it is worth a message.
use crate::store::Store;
use anyhow::Result;
use chrono::{DateTime, Datelike, Duration as Span, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use chrono_tz::Tz;
use diesel::{QueryableByName, RunQueryDsl, sql_query, sql_types::{BigInt, Text}};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

const DAY: i64 = 24 * 3_600_000;
/// Time for a present or a plan, not only for a message on the day.
const BIRTHDAY_NOTICE: i64 = 3;
/// Fewer days than these say nothing about a habit.
const ENOUGH: usize = 8;
/// Beyond this a silence is no longer news.
const STALE: i64 = 21;
/// Two places closer in time than this cannot both be reached.
const MOVE_MINUTES: i64 = 20;

fn instant(tz: Tz, t: NaiveDateTime) -> Option<i64> { tz.from_local_datetime(&t).earliest().map(|t| t.timestamp_millis()) }
fn key(kind: &str, parts: &[&str]) -> String { format!("{kind}:{}", &crate::store::fingerprint(kind, &json!(parts))[..32]) }
fn item(kind: &str, key: String, chat: &str, title: String, at: i64) -> Value {
    json!({"key":key,"kind":kind,"chat_jid":chat,"title":title,"at":DateTime::from_timestamp_millis(at).map(|t| t.to_rfc3339()),"at_ms":at,"urgent":false,"to_confirm":false})
}

const MONTHS: [&str; 12] = ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"];
/// The one day of the year a sentence names. None when it names none, or several.
fn day_in(text: &str) -> Option<(u32, u32)> {
    let words = text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '/').filter(|w| !w.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let mut found = HashSet::new();
    let mut add = |m: u32, d: u32| { if NaiveDate::from_ymd_opt(2000, m, d).is_some() { found.insert((m, d)); } };
    for (i, w) in words.iter().enumerate() {
        if let Some(m) = MONTHS.iter().position(|m| m == w).filter(|_| i > 0) {
            if let Some(d) = if words[i - 1] == "primo" { Some(1) } else { words[i - 1].parse().ok() } { add(m as u32 + 1, d) }
        }
        let parts = w.split('/').map(str::parse::<u32>).collect::<std::result::Result<Vec<_>, _>>();
        if let Some([d, m, ..]) = parts.ok().as_deref() { add(*m, *d) }
    }
    if found.len() == 1 { found.into_iter().next() } else { None }
}
/// 29 February is kept on the 28th when the year has none.
fn falls_on((m, d): (u32, u32), day: NaiveDate) -> bool {
    (day.month(), day.day()) == (m, d) || (m, d) == (2, 29) && (day.month(), day.day()) == (2, 28) && !day.leap_year()
}
/// Every address of the same person.
pub(crate) fn identities(st: &Store, chat: &str) -> Vec<String> {
    let mut ids = vec![chat.to_owned()];
    if let Ok(Some(p)) = st.known_person(chat) {
        ids.extend(p["verified_identities"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|j| *j != chat).map(str::to_owned));
    }
    ids
}
#[derive(QueryableByName)]
struct Own { #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=Text)] text: String, #[diesel(sql_type=BigInt)] ms: i64 }
/// What the owner wrote about wishes on these days, counted as the activity index
/// does. Only the chats active on those days are read, never the whole archive.
fn wishes(st: &Store, days: &HashSet<i64>) -> Result<Vec<Own>> {
    let mut c = st.read()?;
    Ok(sql_query("SELECT m.chat,m.text,(CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END) AS ms FROM contact_activity a CROSS JOIN messages m WHERE a.day IN (SELECT value FROM json_each(?)) AND a.own>0 AND m.chat=a.chat AND (CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END)>=a.day*86400000 AND (CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END)<(a.day+1)*86400000 AND m.own=1 AND (m.text LIKE '%auguri%' OR m.text LIKE '%complean%') ORDER BY ms")
        .bind::<Text, _>(serde_json::to_string(days)?).load::<Own>(&mut *c)?)
}
/// "Buon compleanno" said on the day, not late and not about somebody else.
fn wished_on_the_day(text: &str) -> bool {
    let t = text.to_lowercase();
    t.chars().count() <= 200 && t.contains("buon compleanno") && !["ritardo", "anticipo", "ieri", "domani"].iter().any(|w| t.contains(w))
}
/// Birthdays from today to three days ahead: address book, memories, and the days
/// on which the owner wished one in the past years.
pub fn birthdays(st: &Store, now: DateTime<Tz>) -> Result<Vec<Value>> {
    let tz = now.timezone();
    // Address, name in the address book, day of the year, what is known.
    let mut known: Vec<(String, String, (u32, u32), String)> = Vec::new();
    for r in crate::contacts_icloud::birthdays(st)? {
        let (Some(jid), Some(day)) = (r["jid"].as_str(), r["birthday"].as_str().and_then(|d| Some((d.get(..2)?.parse().ok()?, d.get(3..)?.parse().ok()?)))) else { continue };
        known.push((jid.into(), r["name"].as_str().unwrap_or("").into(), day, String::new()));
    }
    for r in st.records("memory", Some("complean"), None, 1000)? {
        let text = r["data"]["text"].as_str().unwrap_or("");
        if !crate::workspace::usable(&r) || crate::memory_backfill::credential_hint(text) { continue }
        if let Some(day) = day_in(text) { known.push((r["chat_jid"].as_str().unwrap_or("").into(), String::new(), day, text.chars().take(300).collect())) }
    }
    // The same days of the past years, and today: one local day spans two of the index.
    let local = |ms: i64| DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&tz).date_naive());
    let near = (0..=BIRTHDAY_NOTICE).map(|n| now.date_naive() + Span::days(n)).collect::<Vec<_>>();
    let mut days = near.iter().flat_map(|d| (1..=3).filter_map(|y| d.with_year(d.year() - y))).collect::<HashSet<_>>();
    days.insert(now.date_naive());
    let index = days.iter().filter_map(|d| instant(tz, d.and_time(Default::default()))).flat_map(|t| [t.div_euclid(DAY), (t + DAY - 1).div_euclid(DAY)]).collect();
    let wished = wishes(st, &index)?;
    let mut out = Vec::new();
    for (ahead, day) in near.into_iter().enumerate() {
        let Some(at) = instant(tz, day.and_time(Default::default())) else { continue };
        let mut today = known.iter().filter(|k| falls_on(k.2, day)).cloned().collect::<Vec<_>>();
        for years in 1..=3 {
            let Some(then) = day.with_year(day.year() - years) else { continue };
            for w in wished.iter().filter(|w| local(w.ms) == Some(then) && crate::autopilot::private_chat(&w.chat) && wished_on_the_day(&w.text)) {
                today.push((w.chat.clone(), String::new(), (day.month(), day.day()), format!("probabile: il {} gli hai scritto «{}»", then.format("%d/%m/%Y"), w.text.chars().take(120).collect::<String>())));
            }
        }
        // Wishes sent today close today's birthday only.
        let done = wished.iter().filter(|w| ahead == 0 && local(w.ms) == Some(day)).map(|w| w.chat.clone()).collect::<HashSet<_>>();
        let mut seen = HashSet::new();
        for (chat, name, _, how) in today {
            let ids = if chat.is_empty() { vec![] } else { identities(st, &chat) };
            // One person, one birthday: the first source is the most reliable.
            if ids.iter().any(|i| seen.contains(i)) || !name.is_empty() && !seen.insert(name.to_lowercase()) { continue }
            seen.extend(ids.iter().cloned());
            if ids.iter().any(|i| done.contains(i)) { continue }
            let who = if name.is_empty() { how.as_str() } else { name.as_str() };
            let stage = if ahead == 0 { "oggi" } else { "presto" };
            let mut v = item("birthday", key("birthday", &[if chat.is_empty() { who } else { &chat }, &day.year().to_string(), stage]), &chat,
                format!("Compleanno {}{}", match ahead { 0 => "oggi".into(), 1 => "domani".into(), _ => format!("il {}", day.format("%d/%m")) }, if how.is_empty() { String::new() } else { format!(" ({how})") }), at);
            if !name.is_empty() { v["person"] = json!(name) }
            out.push(v);
        }
    }
    Ok(out)
}

#[derive(QueryableByName)]
struct Active { #[diesel(sql_type=Text)] who: String, #[diesel(sql_type=Text)] chat: String, #[diesel(sql_type=BigInt)] day: i64, #[diesel(sql_type=BigInt)] own: i64, #[diesel(sql_type=BigInt)] last_ms: i64 }
/// Usual distance between two days in which the owner writes, and the silence, in
/// days, that is out of the ordinary for this person.
fn habit(days: &[i64]) -> Option<(i64, i64)> {
    if days.len() < ENOUGH { return None }
    let mut gaps = days.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    gaps.sort_unstable();
    let (usual, long) = (gaps[gaps.len() / 2], gaps[(gaps.len() - 1) * 9 / 10]);
    let limit = (long * 3 / 2).max(long + 2).max(4);
    (limit <= 45).then_some((usual, limit))
}
/// People the owner usually writes to, silent for longer than they ever are.
pub fn quiet(st: &Store, now: i64, already_open: &HashSet<String>) -> Result<Vec<Value>> {
    let today = now.div_euclid(DAY);
    // One person may have written from two addresses: a move is not a silence.
    let rows = { let mut c = st.read()?;
        sql_query("SELECT COALESCE(p.pn,a.chat) AS who,a.chat AS chat,a.day AS day,a.own AS own,a.last_ms AS last_ms FROM contact_activity a LEFT JOIN people p ON p.pn=a.chat OR p.lid=a.chat WHERE a.day>=? ORDER BY who,a.day,a.last_ms").bind::<BigInt, _>(today - 180).load::<Active>(&mut *c)? };
    let mut people = BTreeMap::<String, Vec<Active>>::new();
    for r in rows { people.entry(r.who.clone()).or_default().push(r) }
    let mut out = Vec::new();
    for (who, rows) in people {
        let mut days = rows.iter().filter(|r| r.own > 0).map(|r| r.day).collect::<Vec<_>>();
        days.dedup();
        let (Some((usual, limit)), Some(last)) = (habit(&days), rows.iter().max_by_key(|r| r.last_ms)) else { continue };
        let silence = (now - last.last_ms).div_euclid(DAY);
        if silence < limit || silence > limit + STALE || !crate::autopilot::private_chat(&last.chat) || rows.iter().any(|r| already_open.contains(&r.chat)) { continue }
        let often = if usual <= 1 { "quasi ogni giorno".to_owned() } else { format!("ogni {usual} giorni circa") };
        out.push(item("quiet", key("quiet", &[&who, &last.day.to_string()]), &last.chat, format!("Di solito vi scrivete {often}, l'ultima volta è stata {silence} giorni fa"), last.last_ms));
    }
    Ok(out)
}

struct Event { title: String, place: String, from: NaiveDateTime, to: NaiveDateTime }
fn events(agenda: &Value) -> Vec<Event> {
    let time = |v: &Value| NaiveDateTime::parse_from_str(v.as_str()?, "%Y-%m-%d %H:%M").ok();
    agenda["events"].as_array().into_iter().flatten().filter_map(|e| {
        let (from, to) = (time(&e["from"])?, time(&e["to"])?);
        // A whole day is a note on that day, not hours taken.
        if to <= from || from.time() == Default::default() && to - from >= Span::hours(23) { return None }
        Some(Event { title: e["title"].as_str().unwrap_or("Impegno").into(), place: e["place"].as_str().unwrap_or("").trim().into(), from, to })
    }).collect()
}
fn span(e: &Event) -> String { format!("«{}» {}-{}", e.title, e.from.format("%d/%m %H:%M"), e.to.format("%H:%M")) }
/// Clashes and appointments to prepare. `agenda` holds the owner's own events in
/// local time, `work` the open commitments of the archive.
pub fn from_agenda(agenda: &Value, work: &[Value], now: DateTime<Tz>) -> Vec<Value> {
    let (tz, local) = (now.timezone(), now.naive_local());
    let all = events(agenda).into_iter().filter(|e| e.from > local).collect::<Vec<_>>();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |kind: &str, parts: &[&str], chat: &str, title: String, at: NaiveDateTime| {
        let k = key(kind, parts);
        if seen.insert(k.clone()) { if let Some(at) = instant(tz, at) { out.push(item(kind, k, chat, title, at)) } }
    };
    // Weekly lessons that overlap all year are one thing to know in a month, not four.
    let slot = |e: &Event| format!("{}|{}|{}", e.title.to_lowercase(), e.from.format("%Y-%m %a %H:%M"), e.to.format("%H:%M"));
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            // The same appointment kept in two calendars.
            if a.title.to_lowercase() == b.title.to_lowercase() { continue }
            let (first, second) = if (a.from, a.to) <= (b.from, b.to) { (a, b) } else { (b, a) };
            if second.from < first.to {
                push("conflict", &[&slot(first), &slot(second)], "", format!("Si accavallano: {} e {}", span(first), span(second)), second.from);
            } else if (second.from - first.to).num_minutes() < MOVE_MINUTES && !first.place.is_empty() && !second.place.is_empty() && first.place.to_lowercase() != second.place.to_lowercase() {
                push("conflict", &[&slot(first), &slot(second)], "", format!("Uno dopo l'altro in posti diversi: {} ({}) e {} ({})", span(first), first.place, span(second), second.place), second.from);
            }
        }
        // Today's, and from the evening tomorrow's: together, while there is still time.
        let ahead = (a.from.date() - local.date()).num_days();
        if ahead == 0 || ahead == 1 && local.hour() >= 18 {
            push("event", &[&a.title, &a.from.to_string()], "", format!("{}{}", span(a), if a.place.is_empty() { String::new() } else { format!(", {}", a.place) }), a.from);
        }
    }
    for w in work {
        let d = &w["data"];
        if !matches!(d["state"].as_str(), Some("open" | "waiting" | "proposed")) { continue }
        let Some(due) = d["due_at"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&tz).naive_local()) else { continue };
        // Midnight, or the last minute of the day, is a date without an hour.
        if due <= local || due.time() == Default::default() || due.hour() == 23 && due.minute() == 59 { continue }
        for e in all.iter().filter(|e| e.from <= due && due < e.to) {
            push("conflict", &[w["record_id"].as_str().unwrap_or(""), &due.to_string(), &slot(e)], w["chat_jid"].as_str().unwrap_or(""),
                format!("Impegno preso in chat, «{}» {}, mentre in calendario hai {}", d["title"].as_str().unwrap_or("").chars().take(200).collect::<String>(), due.format("%d/%m %H:%M"), span(e)), due);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store { Store::open(std::path::Path::new(":memory:")).unwrap() }
    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Tz> { chrono_tz::Europe::Rome.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap() }
    fn say(st: &Store, chat: &str, when: DateTime<Tz>, own: i32, text: &str) {
        let ms = when.timestamp_millis().to_string();
        st.ingest(crate::store::Message { chat: chat.into(), id: format!("m{ms}"), sender: chat.into(), timestamp: ms, own, text: text.into() }).unwrap();
    }
    fn titles(v: &[Value]) -> Vec<&str> { v.iter().map(|v| v["title"].as_str().unwrap()).collect() }

    #[test]
    fn a_sentence_names_one_day_or_none() {
        for (t, d) in [("Il compleanno di Marta è il 12 marzo", (3, 12)), ("compie gli anni il 1° maggio 1990", (5, 1)), ("compleanno: 3/11/1988", (11, 3)), ("nata il primo gennaio", (1, 1))] { assert_eq!(day_in(t), Some(d), "{t}") }
        for t in ["compleanno in marzo", "tra il 12 marzo e il 13 aprile", "31 febbraio", "compleanno 40/50"] { assert_eq!(day_in(t), None, "{t}") }
    }
    #[test]
    fn a_remembered_birthday_comes_up_before_and_on_the_day_until_the_wishes() {
        let st = store();
        st.save_record("memory", None, json!({"chat_jid":"1@lid","text":"Il compleanno di Marta è il 12 marzo"})).unwrap();
        assert!(birthdays(&st, at(2027, 3, 8, 9)).unwrap().is_empty());
        let (soon, eve, day) = (birthdays(&st, at(2027, 3, 9, 9)).unwrap(), birthdays(&st, at(2027, 3, 11, 9)).unwrap(), birthdays(&st, at(2027, 3, 12, 9)).unwrap());
        assert!(soon.len() == 1 && soon[0]["key"] == eve[0]["key"] && eve[0]["key"] != day[0]["key"]);
        assert!(titles(&day)[0].starts_with("Compleanno oggi"));
        say(&st, "1@lid", at(2027, 3, 12, 10), 1, "Tanti auguri Marta!");
        assert!(birthdays(&st, at(2027, 3, 12, 11)).unwrap().is_empty());
    }
    #[test]
    fn last_years_wishes_are_enough_to_know_a_birthday() {
        let st = store();
        say(&st, "1@lid", at(2026, 5, 4, 12), 1, "Buon compleanno!! 🎉");
        say(&st, "2@lid", at(2026, 5, 4, 12), 1, "Buon compleanno in ritardo!");
        say(&st, "3@lid", at(2026, 5, 4, 12), 0, "Buon compleanno!");
        say(&st, "4@g.us", at(2026, 5, 4, 12), 1, "Buon compleanno!");
        let v = birthdays(&st, at(2027, 5, 4, 9)).unwrap();
        assert_eq!(v.iter().map(|v| v["chat_jid"].as_str().unwrap()).collect::<Vec<_>>(), ["1@lid"]);
        assert!(titles(&v)[0].contains("probabile"));
        st.save_record("memory", None, json!({"chat_jid":"1@lid","text":"Compleanno il 4 maggio"})).unwrap();
        assert_eq!(birthdays(&st, at(2027, 5, 4, 9)).unwrap().len(), 1);
    }
    #[test]
    fn leap_days_are_kept_every_year() {
        assert!(falls_on((2, 29), NaiveDate::from_ymd_opt(2027, 2, 28).unwrap()));
        assert!(!falls_on((2, 29), NaiveDate::from_ymd_opt(2028, 2, 28).unwrap()));
    }
    #[test]
    fn silence_is_measured_on_each_persons_own_habit() {
        let st = store();
        let now = at(2026, 12, 20, 12);
        for i in 0..10 {
            say(&st, "1@lid", now - Span::days(8 + i), 1, "ciao");
            say(&st, "2@lid", now - Span::days(8 + i * 7), 1, "ciao");
        }
        for i in 0..5 { say(&st, "3@lid", now - Span::days(8 + i), 1, "ciao") }
        let ms = now.timestamp_millis();
        let v = quiet(&st, ms, &HashSet::new()).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0]["chat_jid"], "1@lid");
        assert!(titles(&v)[0].contains("quasi ogni giorno") && titles(&v)[0].contains("8 giorni fa"));
        assert!(quiet(&st, ms, &HashSet::from(["1@lid".to_owned()])).unwrap().is_empty());
        // The weekly one has its own time, and an old silence is no longer news.
        let later = quiet(&st, ms + 4 * DAY, &HashSet::new()).unwrap();
        assert!(later.iter().any(|v| v["chat_jid"] == "2@lid" && v["title"].as_str().unwrap().contains("ogni 7 giorni")));
        assert!(quiet(&st, ms + 90 * DAY, &HashSet::new()).unwrap().is_empty());
    }
    #[test]
    fn writing_from_a_second_address_is_not_a_silence() {
        let st = store();
        let now = at(2026, 12, 20, 12);
        for i in 0..10 { say(&st, "39333@s.whatsapp.net", now - Span::days(8 + i), 1, "ciao") }
        assert_eq!(quiet(&st, now.timestamp_millis(), &HashSet::new()).unwrap().len(), 1);
        say(&st, "7@lid", now - Span::days(1), 0, "ciao");
        st.remember_verified_person("39333@s.whatsapp.net", "7@lid").unwrap();
        assert!(quiet(&st, now.timestamp_millis(), &HashSet::new()).unwrap().is_empty());
    }
    fn ev(title: &str, from: &str, to: &str, place: &str) -> Value { json!({"title":title,"from":from,"to":to,"place":place}) }
    fn of(v: &[Value], kind: &str) -> Vec<String> { v.iter().filter(|v| v["kind"] == kind).map(|v| v["title"].as_str().unwrap().to_owned()).collect() }
    #[test]
    fn overlaps_and_impossible_moves_are_clashes_and_copies_are_not() {
        let agenda = json!({"events":[
            ev("Lezione", "2026-12-28 09:00", "2026-12-28 11:00", "Aula 3"), ev("lezione", "2026-12-28 09:00", "2026-12-28 11:00", ""),
            ev("Dentista", "2026-12-28 10:30", "2026-12-28 11:30", ""), ev("Pranzo", "2026-12-28 12:30", "2026-12-28 13:30", "Via Roma"),
            ev("Riunione", "2026-12-28 13:40", "2026-12-28 14:30", "Ufficio"), ev("Vacanza", "2026-12-28 00:00", "2026-12-29 00:00", "Parigi")]});
        let v = of(&from_agenda(&agenda, &[], at(2026, 12, 26, 9)), "conflict");
        // The copy of the lesson in a second calendar says nothing new.
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(v[0].contains("Lezione") && v[0].contains("Dentista") && v.iter().any(|t| t.contains("posti diversi") && t.contains("Riunione")));
        assert!(!v.iter().any(|t| t.contains("Vacanza")));
    }
    #[test]
    fn a_weekly_overlap_is_said_once_a_month() {
        let week = |d: u32| [ev("Lezione", &format!("2027-01-{d:02} 09:00"), &format!("2027-01-{d:02} 11:00"), ""), ev("Tennis", &format!("2027-01-{d:02} 10:00"), &format!("2027-01-{d:02} 12:00"), "")];
        let both = [week(4), week(11)].concat();
        let agenda = json!({"events":both});
        assert_eq!(of(&from_agenda(&agenda, &[], at(2027, 1, 1, 9)), "conflict").len(), 1);
    }
    #[test]
    fn a_time_promised_in_chat_is_checked_against_the_calendar() {
        let agenda = json!({"events":[ev("Lezione", "2026-12-28 09:00", "2026-12-28 11:00", "")]});
        let work = |due: &str, state: &str| json!({"record_id":"w","chat_jid":"1@lid","data":{"title":"Caffè con Marta","state":state,"due_at":due}});
        let now = at(2026, 12, 26, 9);
        let v = from_agenda(&agenda, &[work("2026-12-28T10:00:00+01:00", "proposed")], now);
        assert_eq!(v[0]["chat_jid"], "1@lid");
        assert!(titles(&v)[0].contains("Caffè con Marta"));
        for w in [work("2026-12-28T12:00:00+01:00", "open"), work("2026-12-28T10:00:00+01:00", "done"), work("2026-12-28T00:00:00+01:00", "open")] { assert!(from_agenda(&agenda, &[w], now).is_empty()) }
    }
    #[test]
    fn tomorrow_is_prepared_the_evening_before_and_past_events_are_gone() {
        let agenda = json!({"events":[ev("Esame", "2026-12-28 09:00", "2026-12-28 11:00", "Aula 3")]});
        assert!(from_agenda(&agenda, &[], at(2026, 12, 27, 12)).is_empty());
        let v = from_agenda(&agenda, &[], at(2026, 12, 27, 18));
        assert!(titles(&v)[0].contains("Esame") && titles(&v)[0].contains("Aula 3"));
        assert_eq!(v[0]["key"], from_agenda(&agenda, &[], at(2026, 12, 28, 8))[0]["key"]);
        assert!(from_agenda(&agenda, &[], at(2026, 12, 28, 10)).is_empty());
        assert!(from_agenda(&json!({"available":false}), &[], at(2026, 12, 28, 8)).is_empty());
    }
}
