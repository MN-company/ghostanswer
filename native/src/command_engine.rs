//! V18 deterministic self-chat command registry. Parsing has no side effects.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command<'a>{Help,Status(Option<&'a str>),Memory(&'a str),Why(&'a str),Start(Option<&'a str>),StartInstruction(&'a str,&'a str),Stop(Option<&'a str>),Pause(&'a str,u64),Forget(Option<&'a str>,bool),Legacy(&'a str)}
pub fn parse(text:&str)->Option<Command<'_>>{
 if text.len()>2000||text.contains(['\r','\0']){return None}
 if let Some((head,tail))=text.split_once('\n'){if let Some(Command::Start(Some(who)))=parse(head){if natural(tail){return Some(Command::StartInstruction(who,tail.trim()))}}return None}
 let text=text.trim();
 let (head,arg)=text.split_once(char::is_whitespace).map(|(h,a)|(h,a.trim())).unwrap_or((text,""));
 if !BUILTINS.iter().any(|(name,_,_)|*name==head){return None}
 match head{
 "/help" if arg.is_empty()=>Some(Command::Help),
 "/status" if arg.len()<=128=>Some(Command::Status((!arg.is_empty()).then_some(arg))),
 "/memory" if !arg.is_empty()&&arg.len()<=128=>Some(Command::Memory(arg)),
 "/why" if !arg.is_empty()&&arg.len()<=128=>Some(Command::Why(arg)),
 "/start" if arg.len()<=128=>Some(Command::Start((!arg.is_empty()).then_some(arg))),
 "/stop" if arg.len()<=128=>Some(Command::Stop((!arg.is_empty()).then_some(arg))),
 "/pause"=>parse_pause(arg),
 "/forget"=>parse_forget(arg),
 "/wa" if !arg.is_empty()=>Some(Command::Legacy(arg)),
 _=>None
 }
}
fn parse_forget(arg:&str)->Option<Command<'_>>{
 if arg.is_empty(){return Some(Command::Forget(None,false))}
 let (id,confirm)=if let Some(id)=arg.strip_suffix(" conferma"){(id,true)}else{(arg,false)};
 if !(16..=128).contains(&id.len())||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){return None}
 Some(Command::Forget(Some(id),confirm))
}
fn parse_pause(arg:&str)->Option<Command<'_>>{
 let (rest,unit)=arg.rsplit_once(' ')?;
 let (who,n)=rest.rsplit_once(' ')?;
 let who=who.trim();if who.is_empty()||who.len()>128{return None}
 let n=n.parse::<u64>().ok()?;
 let mins=match unit{"minuto"|"minuti"|"min"=>n,"ora"|"ore"=>n.checked_mul(60)?,_=>return None};
 if !(1..=1440).contains(&mins){return None}Some(Command::Pause(who,mins))
}
/// Marks what Bea writes in the owner's own chat. The echo guard relies on it.
pub const PREFIX:&str="Bea — ";
/// Anything the owner may freely write to Bea, several lines included.
pub fn free_text(text:&str)->bool{let t=text.trim();!t.is_empty()&&t.len()<=4000&&!t.starts_with('/')&&!t.starts_with("WaCopilot — ")&&!t.starts_with(PREFIX)&&!t.contains('\0')}
pub fn natural(text:&str)->bool{let t=text.trim();!t.is_empty()&&t.len()<=2000&&!t.starts_with('/')&&!t.starts_with("WaCopilot — ")&&!t.starts_with("Bea — ")&&!t.contains(['\n','\r','\0'])}
pub fn accepts(text:&str)->bool{parse(text).is_some()}
pub const HELP:&str="Scrivimi come faresti con una persona: domande sulle chat, consigli, cose da ricordare, promemoria, messaggi da preparare. Una bozza parte solo quando scrivi invia. Comandi rapidi: /status [contatto], /memory <contatto>, /why <contatto>, /start [contatto], /stop [contatto], /pause <contatto> 30 minuti, /forget [ID memoria]. /start riattiva soltanto autorizzazioni già concesse.";
#[cfg(test)]mod tests{use super::*;#[test]fn exact_slash_and_legacy(){assert_eq!(parse("/status Rita Esempio"),Some(Command::Status(Some("Rita Esempio"))));assert_eq!(parse("/memory Rita"),Some(Command::Memory("Rita")));assert_eq!(parse("/wa status"),Some(Command::Legacy("status")));assert_eq!(parse("/help"),Some(Command::Help));}#[test]fn rejects_multiline_unrecognized_and_implicit_commands(){for x in ["Ciao /help","/help\n/stop","/pause X 0 minuti","/memory","/help foo","/status\0"]{assert!(!accepts(x));}}}

#[cfg(test)]mod controls{use super::*;#[test]fn parses_names_and_duration_without_ai(){assert_eq!(parse("/start"),Some(Command::Start(None)));assert_eq!(parse("/stop Mario Rossi"),Some(Command::Stop(Some("Mario Rossi"))));assert_eq!(parse("/pause Mario Rossi 2 ore"),Some(Command::Pause("Mario Rossi",120)));assert!(!accepts("/pause Mario Rossi 25 ore"));assert!(!accepts("/pause Mario Rossi 10"));}}

#[cfg(test)]mod followup_tests{use super::*;#[test]fn combined_start_only_accepts_plain_instruction(){assert_eq!(parse("/start Mario Rossi\nChiedigli se è libero sabato"),Some(Command::StartInstruction("Mario Rossi","Chiedigli se è libero sabato")));assert!(!accepts("/start Mario\n/stop"));assert!(!natural("WaCopilot — invia"));assert!(natural("invia"));}}

#[cfg(test)]mod forget_parser_tests{use super::*;#[test]fn exact_memory_id_and_explicit_confirmation(){assert_eq!(parse("/forget"),Some(Command::Forget(None,false)));assert_eq!(parse("/forget fixture-memory-id conferma"),Some(Command::Forget(Some("fixture-memory-id"),true)));assert!(!accepts("/forget tutto"));assert!(!accepts("/forget fixture-memory-id conferma ora"));}}

pub const BUILTINS:&[(&str,&str,&str)]=&[("/help","/help","read"),("/status","/status [contatto]","read"),("/memory","/memory <contatto>","read"),("/why","/why <contatto>","read"),("/start","/start [contatto]","existing_grant_only"),("/stop","/stop [contatto]","pause"),("/pause","/pause <contatto> <durata>","pause"),("/forget","/forget <ID> [conferma]","two_phase_delete"),("/wa","/wa <legacy>","legacy")];
#[cfg(test)]mod registry_tests{use super::*;#[test]fn names_unique_and_reserved(){let mut names=std::collections::HashSet::new();for(name,_,_)in BUILTINS{assert!(names.insert(name));assert!(name.starts_with('/'));};}}

#[cfg(test)]mod free_text_tests{use super::*;#[test]fn owner_writes_freely_but_bea_never_answers_herself(){assert!(free_text("Chi mi aspetta?\nE domani?"));assert!(!free_text("Bea — fatto"));assert!(!free_text("WaCopilot — fatto"));assert!(!free_text("/stop"));assert!(!free_text("  "));}}
