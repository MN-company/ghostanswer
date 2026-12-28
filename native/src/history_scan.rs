//! Complete local history coverage, independent of AI disclosure and reply grants.
//! Every chat is read once, then again when it changes. What stays is counts only:
//! what is in the archive, and how often the owner answered by hand each kind of
//! message. The owner switched those habits off for live decisions: the count calls
//! nearly everything an answer (any message of the owner within a day), so it pushed
//! Ghost to answer. They are counted and logged, and read only in a trial the owner
//! asks for. Nothing is sent anywhere and no text is kept.
use crate::{brain::Line,store::Store};
use anyhow::Result;
use diesel::{Connection,RunQueryDsl,sql_query,QueryableByName,sql_types::{Text,BigInt}};
use serde_json::{Value,json};
#[derive(QueryableByName)]struct Chat{#[diesel(sql_type=Text)]chat:String}
#[derive(QueryableByName)]struct Stored{#[diesel(sql_type=Text)]payload:String}
const HABITS:&str="answer_habits";
/// Raised when more is counted: the archive is read again once.
const VERSION:u64=1;
/// Six hours without a word: the next message opens a new conversation.
const QUIET:i64=6*3_600_000;
/// The kinds a message is counted under, told apart by form alone; the model reads the meaning.
pub(crate) const KINDS:[&str;5]=["a question","the first message after hours of quiet","an emoji or a laugh alone","three words or less","a longer message"];
/// How often the owner wrote back, kind by kind.
#[derive(Default,Clone,PartialEq,Debug)]
pub(crate) struct Habits{pub answered:[u64;5],pub total:[u64;5]}
impl Habits{
 /// The latest `most` times the contact wrote and then waited, in rows oldest first.
 pub(crate) fn count(rows:&[Line],most:usize)->Self{
  let found=crate::brain::turning_points(rows);
  let mut h=Self::default();
  for c in &found[found.len().saturating_sub(most)..]{let k=kind(rows,c.at);h.total[k]+=1;h.answered[k]+=u64::from(!c.owner.is_empty())}
  h
 }
 pub(crate) fn cases(&self)->u64{self.total.iter().sum()}
 pub(crate) fn pct(&self)->u64{(self.answered.iter().sum::<u64>()*100).checked_div(self.cases()).unwrap_or(0)}
 /// Out of a hundred messages of this kind, how many got an answer; nothing when too few were seen.
 pub(crate) fn odds(&self,kind:usize,least:u64)->Option<u64>{(self.total[kind]>=least).then(||self.answered[kind]*100/self.total[kind])}
 fn add(&mut self,o:&Self){for k in 0..KINDS.len(){self.answered[k]+=o.answered[k];self.total[k]+=o.total[k]}}
 fn value(&self)->Value{json!({"answered":self.answered,"total":self.total})}
 fn read(v:&Value)->Self{
  let mut h=Self::default();
  for k in 0..KINDS.len(){h.answered[k]=v["answered"][k].as_u64().unwrap_or(0);h.total[k]=v["total"][k].as_u64().unwrap_or(0)}
  h
 }
}
/// The kind of the message at `at`, read with the ones the same person sent just before.
pub(crate) fn kind(rows:&[Line],at:usize)->usize{
 let mut start=at;
 while start>0&&rows[start-1].own==0&&rows[start].ms-rows[start-1].ms<=QUIET{start-=1}
 if rows[start..=at].iter().any(|r|r.text.contains('?')){return 0}
 if start==0||rows[start].ms-rows[start-1].ms>QUIET{return 1}
 let words=rows[at].text.split(|c:char|!c.is_alphanumeric()).filter(|w|!w.is_empty()&&!crate::wording::laugh(&w.to_lowercase())).count();
 match words{0=>2,1..=3=>3,_=>4}
}
/// What the owner does with everybody, from the last complete reading of the archive.
pub(crate) fn everybody(st:&Store)->Habits{st.dash_setting(HABITS).map(|v|Habits::read(&v)).unwrap_or_default()}
pub(crate) fn init(c:&mut diesel::SqliteConnection)->Result<()>{
 sql_query("CREATE TABLE IF NOT EXISTS v17_history_dirty(chat TEXT PRIMARY KEY)").execute(c)?;
 sql_query("CREATE TABLE IF NOT EXISTS v17_history_stats(chat TEXT PRIMARY KEY,examined INTEGER NOT NULL,payload TEXT NOT NULL,updated_ms INTEGER NOT NULL)").execute(c)?;
 for (name,event,table,selection) in [
  ("mi","INSERT","messages","SELECT NEW.chat"),
  ("mu","UPDATE","messages","SELECT OLD.chat UNION SELECT NEW.chat"),
  ("md","DELETE","messages","SELECT OLD.chat"),
  ("xi","INSERT","message_meta","SELECT NEW.chat"),
  ("xu","UPDATE","message_meta","SELECT OLD.chat UNION SELECT NEW.chat"),
  ("xd","DELETE","message_meta","SELECT OLD.chat")
 ]{
  sql_query(format!("CREATE TRIGGER IF NOT EXISTS v17_history_{name} AFTER {event} ON {table} BEGIN INSERT OR IGNORE INTO v17_history_dirty(chat) {selection}; END")).execute(c)?;
 }
 Ok(())
}
pub(crate) fn refresh(st:&Store,force:bool)->Result<Value>{
 let force=force||st.dash_setting(HABITS)?["version"]!=VERSION;
 {
  let mut c=st.0.lock()?;
  if force{sql_query("DELETE FROM v17_history_stats").execute(&mut *c)?;}
  sql_query("INSERT OR IGNORE INTO v17_history_dirty(chat) SELECT DISTINCT m.chat FROM messages m WHERE NOT EXISTS(SELECT 1 FROM v17_history_stats h WHERE h.chat=m.chat)").execute(&mut *c)?;
 }
 let chats={let mut c=st.read()?;sql_query("SELECT chat FROM v17_history_dirty ORDER BY chat").load::<Chat>(&mut *c)?};
 let changed=force||!chats.is_empty();
 for d in chats{
  let mut c=st.0.lock()?;
  c.transaction::<(),anyhow::Error,_>(|c|{
   // One chat at a time, in the order it was written: messages can arrive between two chats.
   let rows=crate::brain::lines(c,&d.chat,-1)?;
   let total=rows.len() as i64;let mut incoming=0i64;let mut outgoing=0i64;
   let mut media=0i64;let mut sensitive=0i64;let mut oversized=0i64;let mut empty=0i64;
   let mut eligible_text=0i64;
   for r in &rows{
    if r.own==0{incoming+=1}else{outgoing+=1}
    if !r.media.is_empty(){media+=1;continue}
    if r.text.len()>4096{oversized+=1;continue}
    if r.text.trim().is_empty(){empty+=1;continue}
    if crate::memory_backfill::secret_hint(&r.text){sensitive+=1;continue}
    eligible_text+=1;
   }
   if total==0{
    sql_query("DELETE FROM v17_history_stats WHERE chat=?").bind::<Text,_>(&d.chat).execute(c)?;
   }else{
    // In a group nobody is waiting for the owner the way one person is.
    let habits=if crate::autopilot::private_chat(&d.chat){Habits::count(&rows,usize::MAX)}else{Habits::default()};
    let payload=json!({"incoming":incoming,"outgoing":outgoing,"media_metadata_only":media,"sensitive_skipped":sensitive,"oversized_skipped":oversized,"empty_text":empty,"eligible_text":eligible_text,"answers":habits.value()});
    sql_query("INSERT INTO v17_history_stats(chat,examined,payload,updated_ms) VALUES(?,?,?,?) ON CONFLICT(chat) DO UPDATE SET examined=excluded.examined,payload=excluded.payload,updated_ms=excluded.updated_ms").bind::<Text,_>(&d.chat).bind::<BigInt,_>(total).bind::<Text,_>(payload.to_string()).bind::<BigInt,_>(chrono::Utc::now().timestamp_millis()).execute(c)?;
   }
   sql_query("DELETE FROM v17_history_dirty WHERE chat=?").bind::<Text,_>(&d.chat).execute(c)?;
   Ok(())
  })?;
 }
 if changed{
  let stored={let mut c=st.read()?;sql_query("SELECT payload FROM v17_history_stats").load::<Stored>(&mut *c)?};
  let mut all=Habits::default();let mut chats=0u64;
  for r in stored{
   let h=Habits::read(&serde_json::from_str::<Value>(&r.payload)?["answers"]);
   if h.cases()>0{chats+=1;all.add(&h)}
  }
  let mut v=all.value();v["version"]=json!(VERSION);v["chats"]=json!(chats);
  st.dash_save(HABITS,&v)?;
  // Counts only, so that what was read can be told without opening the archive.
  let t=status(st)?;
  println!("v20_history {}",json!({"chats_read":t["chats_scanned"],"messages_read":t["messages_scanned"],"private_chats_with_habits":chats,"times_someone_waited":all.cases(),"answered_pct":all.pct()}));
  return Ok(t)
 }
 status(st)
}
pub(crate) fn clear(st:&Store)->Result<()>{
 let mut c=st.0.lock()?;
 sql_query("DELETE FROM v17_history_stats").execute(&mut *c)?;
 sql_query("DELETE FROM v17_history_dirty").execute(&mut *c)?;
 drop(c);
 st.dash_save(HABITS,&Value::Null)?;
 Ok(())
}
pub(crate) fn status(st:&Store)->Result<Value>{
 #[derive(QueryableByName)]struct Totals{
  #[diesel(sql_type=BigInt)]known:i64,#[diesel(sql_type=BigInt)]catalog_chats:i64,#[diesel(sql_type=BigInt)]with_messages:i64,
  #[diesel(sql_type=BigInt)]empty_groups:i64,#[diesel(sql_type=BigInt)]empty_participating_groups:i64,#[diesel(sql_type=BigInt)]messages:i64,
  #[diesel(sql_type=BigInt)]scanned_chats:i64,#[diesel(sql_type=BigInt)]scanned_messages:i64,
  #[diesel(sql_type=BigInt)]dirty:i64,#[diesel(sql_type=BigInt)]updated_ms:i64,
  #[diesel(sql_type=BigInt)]sensitive:i64,#[diesel(sql_type=BigInt)]oversized:i64,#[diesel(sql_type=BigInt)]media:i64
 }
 let all=everybody(st);
 let mut c=st.read()?;
 let t=sql_query("WITH catalog AS (SELECT chat FROM messages UNION SELECT jid FROM chat_names UNION SELECT jid FROM group_directory), ids AS (SELECT chat FROM catalog UNION SELECT chat FROM conversation_policies) SELECT (SELECT COUNT(*) FROM ids) AS known,(SELECT COUNT(*) FROM catalog) AS catalog_chats,(SELECT COUNT(DISTINCT chat) FROM messages) AS with_messages,(SELECT COUNT(*) FROM ids i WHERE i.chat LIKE '%@g.us' AND NOT EXISTS(SELECT 1 FROM messages m WHERE m.chat=i.chat)) AS empty_groups,(SELECT COUNT(*) FROM group_directory g WHERE NOT EXISTS(SELECT 1 FROM messages m WHERE m.chat=g.jid)) AS empty_participating_groups,(SELECT COUNT(*) FROM messages) AS messages,(SELECT COUNT(*) FROM v17_history_stats) AS scanned_chats,COALESCE(SUM(examined),0) AS scanned_messages,(SELECT COUNT(*) FROM v17_history_dirty) AS dirty,COALESCE(MAX(updated_ms),0) AS updated_ms,COALESCE(SUM(json_extract(payload,'$.sensitive_skipped')),0) AS sensitive,COALESCE(SUM(json_extract(payload,'$.oversized_skipped')),0) AS oversized,COALESCE(SUM(json_extract(payload,'$.media_metadata_only')),0) AS media FROM v17_history_stats").get_result::<Totals>(&mut *c)?;
 Ok(json!({"known_chats":t.known,"catalog_chats":t.catalog_chats,"policy_only_chats":t.known-t.catalog_chats,"chats_with_local_messages":t.with_messages,"empty_known_groups":t.empty_groups,"empty_participating_groups":t.empty_participating_groups,"other_known_empty_chats":(t.known-t.with_messages-t.empty_groups).max(0),"messages_available":t.messages,"chats_scanned":t.scanned_chats,"messages_scanned":t.scanned_messages,"dirty_chats":t.dirty,"local_snapshot_complete":t.dirty==0&&t.scanned_chats==t.with_messages&&t.scanned_messages==t.messages,"updated_ms":t.updated_ms,"sensitive_text_skipped":t.sensitive,"oversized_text_skipped":t.oversized,"media_metadata_only":t.media,"answer_habits":{"times_someone_waited":all.cases(),"answered_pct":all.pct(),"by_kind":KINDS.iter().enumerate().map(|(k,name)|json!({"kind":name,"times":all.total[k],"answered":all.answered[k]})).collect::<Vec<_>>()},"remote_history_complete":false,"external_requests":0,"raw_text_persisted":false,"routing_authority":false,"memory_sharing_authority":false}))
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn all_local_chats_including_old_groups_and_edits_are_accounted_for(){
  let st=Store::open(std::path::Path::new(":memory:")).unwrap();
  for (chat,id,own,text) in [("123@lid","a",0,"come va?"),("123@lid","b",1,"bene"),("456@g.us","c",0,"ciao gruppo"),("789@lid","d",0,"password fixture")]{
   st.ingest(crate::store::Message{chat:chat.into(),id:id.into(),sender:chat.into(),timestamp:"1600000000000".into(),own,text:text.into()}).unwrap();
  }
  {let mut c=st.0.lock().unwrap();sql_query("INSERT INTO group_directory(jid,subject) VALUES('456@g.us','fixture'),('777@g.us','empty')").execute(&mut *c).unwrap();sql_query("INSERT INTO chat_names(jid,name) VALUES('888@lid','name-only'),('999@g.us','former group')").execute(&mut *c).unwrap();}
  let v=refresh(&st,true).unwrap();assert_eq!(v["known_chats"],6);assert_eq!(v["catalog_chats"],6);assert_eq!(v["other_known_empty_chats"],1);assert_eq!(v["chats_scanned"],3);assert_eq!(v["messages_scanned"],4);assert_eq!(v["empty_known_groups"],2);assert_eq!(v["empty_participating_groups"],1);assert_eq!(v["sensitive_text_skipped"],1);assert_eq!(v["local_snapshot_complete"],true);
  {let mut c=st.0.lock().unwrap();sql_query("UPDATE messages SET text='salve' WHERE chat='789@lid' AND id='d'").execute(&mut *c).unwrap();sql_query("DELETE FROM messages WHERE chat='456@g.us'").execute(&mut *c).unwrap();}
  assert_eq!(status(&st).unwrap()["local_snapshot_complete"],false);
  let v=refresh(&st,false).unwrap();assert_eq!(v["messages_scanned"],3);assert_eq!(v["chats_scanned"],2);assert_eq!(v["sensitive_text_skipped"],0);assert_eq!(v["empty_known_groups"],3);assert_eq!(v["empty_participating_groups"],2);assert_eq!(v["local_snapshot_complete"],true);
  assert_eq!(v["external_requests"],0);assert_eq!(v["routing_authority"],false);
 }
 #[test]fn answer_habits_are_counted_for_every_private_chat_and_keep_no_text(){
  let st=Store::open(std::path::Path::new(":memory:")).unwrap();
  let (hour,base)=(3_600_000i64,1_700_000_000_000i64);
  for chat in ["1@lid","2@g.us"]{for i in 0..6i64{for (n,own,text) in [(0,0,"vieni stasera?"),(60_000,1,"sì"),(120_000,0,"ok 👍")]{
   st.ingest(crate::store::Message{chat:chat.into(),id:format!("{chat}{i}{n}"),sender:chat.into(),timestamp:(base+i*10*hour+n).to_string(),own,text:text.into()}).unwrap();
  }}}
  let v=refresh(&st,false).unwrap();
  // Six questions answered, five short messages left there; the last one is still open.
  assert_eq!(everybody(&st),Habits{answered:[6,0,0,0,0],total:[6,0,0,5,0]});
  assert_eq!((&v["answer_habits"]["times_someone_waited"],&v["answer_habits"]["answered_pct"]),(&json!(11),&json!(54)));
  let kept={let mut c=st.read().unwrap();sql_query("SELECT payload FROM v17_history_stats").load::<Stored>(&mut *c).unwrap()};
  assert!(kept.len()==2&&kept.iter().all(|r|!r.payload.contains("vieni"))&&!st.dash_setting(HABITS).unwrap().to_string().contains("vieni"));
  // A new exchange is counted at the next round, and switching learning off forgets everything.
  st.ingest(crate::store::Message{chat:"1@lid".into(),id:"z".into(),sender:"1@lid".into(),timestamp:(base+70*hour).to_string(),own:0,text:"ci sei".into()}).unwrap();
  refresh(&st,false).unwrap();assert_eq!(everybody(&st).total,[6,0,0,6,0]);
  clear(&st).unwrap();assert_eq!(everybody(&st),Habits::default());
 }
 #[test]fn a_message_is_told_apart_by_form(){
  let l=|ms:i64,own:i32,text:&str|Line{id:ms.to_string(),text:text.into(),media:String::new(),ms,own,auto:0};
  let rows=[l(0,0,"ciao"),l(1000,1,"ehi"),l(2000,0,"hai visto la partita?"),l(3000,0,"dimmi tu"),l(4000,1,"sì"),l(5000,0,"ahahah 😂"),l(6000,1,"eh"),l(7000,0,"va bene dai"),l(8000,1,"ok"),l(9000,0,"allora ci sentiamo domani con calma"),l(9000+QUIET+1,0,"buongiorno")];
  assert_eq!([0,3,5,7,9,10].map(|i|kind(&rows,i)),[1,0,2,3,4,1]);
 }
}
