//! Local historical style learning. No external training or cross-chat text export.
use crate::store::Store;
use anyhow::{Result,ensure,Context};
use diesel::{RunQueryDsl,sql_query,QueryableByName,sql_types::{Text,BigInt,Integer}};
use serde_json::{Value,json};
use std::{collections::{BTreeMap,HashSet},sync::{Arc,Mutex}};

const KEY:&str="historical_style_v1";
/// Raised when more is counted: the archive is read again once.
const VERSION:u64=3;
const ENABLED:&str="historical_style_enabled";
const MAX_ROWS:usize=200_000;
const PAGE:i32=512;
const MARKERS:[&str;8]=["ahah","haha","lol","boh","vabbè","ok","dai","cioè"];
static SERIAL:Mutex<()>=Mutex::new(());
#[derive(Default,serde::Serialize,serde::Deserialize)]#[serde(default)]struct Stats{
    n:u64, lengths:[u64;8], lowercase:u64, punctuation:u64, emoji:u64, question:u64,
    exclamation:u64, multiline:u64, markers:[u64;8],
    dot:u64, apostrophes:u64, curly:u64,
    // Counted from closed lists, plus laughs and emoji: never free text.
    known:BTreeMap<String,u64>, marks:BTreeMap<String,u64>,
}
fn safe_sample(t:&str)->bool{
    let t=t.trim();
    if t.is_empty()||t.len()>1600||!t.chars().any(|c|c.is_alphabetic()){return false}
    if crate::memory_backfill::credential_hint(t){return false}
    let l=t.to_lowercase();
    if ["password","passcode","codice di verifica","verification code","otp","pin code","iban","api key","api_key","secret key","token segreto","https://","http://","www.","@","-----begin","private key"].iter().any(|k|l.contains(k)){return false}
    let mut digits=0;
    for c in t.chars(){if c.is_ascii_digit(){digits+=1;if digits>=6{return false}}else if !matches!(c,' '|'-'|'.'){digits=0}}
    true
}
impl Stats{
    fn add(&mut self,t:&str){
        self.n+=1;let t=t.trim();let n=t.chars().count();
        let bounds=[5,12,25,50,100,200,400,usize::MAX];
        let b=bounds.iter().position(|v|n<=*v).unwrap_or(7);self.lengths[b]+=1;
        self.lowercase+=u64::from(t.chars().find(|c|c.is_alphabetic()).is_some_and(|c|c.is_lowercase()));
        self.punctuation+=u64::from(t.ends_with(['.','!','?']));
        self.emoji+=u64::from(t.chars().any(|c|crate::wording::emoji(c)));
        self.question+=u64::from(t.contains('?'));self.exclamation+=u64::from(t.contains('!'));self.multiline+=u64::from(t.contains('\n'));
        let l=t.to_lowercase();let words=l.split(|c:char|!c.is_alphanumeric()).collect::<HashSet<_>>();
        for (i,k) in MARKERS.iter().enumerate(){if words.contains(k)||(*k=="ahah"&&words.iter().any(|v|v.starts_with("ahah"))){self.markers[i]+=1}}
        self.dot+=u64::from(t.ends_with('.')&&!t.ends_with(".."));
        self.apostrophes+=u64::from(t.contains(['\'','’']));self.curly+=u64::from(t.contains('’'));
        let plain=crate::wording::norm(t);
        for k in crate::wording::STOCK.iter().chain(&crate::wording::CHAT){if crate::wording::says(&plain,k){*self.known.entry((*k).into()).or_default()+=1}}
        let mut marks=words.iter().filter(|w|crate::wording::laugh(w)).map(|w|w.chars().take(8).collect::<String>()).chain(t.chars().filter(|c|crate::wording::emoji(*c)).map(String::from)).collect::<HashSet<_>>();
        for m in marks.drain(){*self.marks.entry(m).or_default()+=1}
    }
    fn merge(&mut self,other:&Self){
        self.n+=other.n;self.lowercase+=other.lowercase;self.punctuation+=other.punctuation;self.emoji+=other.emoji;self.question+=other.question;self.exclamation+=other.exclamation;self.multiline+=other.multiline;
        for i in 0..8{self.lengths[i]+=other.lengths[i];self.markers[i]+=other.markers[i];}
        self.dot+=other.dot;self.apostrophes+=other.apostrophes;self.curly+=other.curly;
        for (a,b) in [(&mut self.known,&other.known),(&mut self.marks,&other.marks)]{for (k,n) in b{*a.entry(k.clone()).or_default()+=n}}
    }
    fn value(&self)->Value{
        let pct=|n:u64|if self.n==0{0}else{(n*100+self.n/2)/self.n};
        let within=|share:u64|{let mut acc=0u64;self.lengths.iter().position(|n|{acc+=n;self.n>0&&acc*100>=self.n*share}).map_or(0,|i|[5,12,25,50,100,200,400,800][i])};
        let median=within(50);
        let top=|m:&BTreeMap<String,u64>,least:u64,max:usize|{let mut v=m.iter().filter(|(_,n)|**n>=least.max(3)).collect::<Vec<_>>();v.sort_by_key(|(_,n)|std::cmp::Reverse(**n));v.into_iter().take(max).map(|(k,_)|k.clone()).collect::<Vec<_>>()};
        // Once in a thousand messages is a slip, not a way of speaking.
        let stock=crate::wording::STOCK.iter().filter(|k|self.known.get(**k).is_some_and(|n|n*1000>=self.n)).collect::<Vec<_>>();
        let marker_rates=MARKERS.iter().enumerate().filter(|(i,_)|self.markers[*i]>=3).map(|(i,k)|(k.to_string(),json!(pct(self.markers[i])))).collect::<serde_json::Map<String,Value>>();
        json!({"samples":self.n,"median_length_bucket_chars":median,"length_p90_chars":within(90),"final_dot_pct":pct(self.dot),"apostrophes":self.apostrophes,"curly_pct":(self.curly*100).checked_div(self.apostrophes).unwrap_or(0),"words":top(&self.known,self.n/100,12),"marks":top(&self.marks,self.n/200,8),"stock_said":stock,"lowercase_start_pct":pct(self.lowercase),"final_punctuation_pct":pct(self.punctuation),"emoji_pct":pct(self.emoji),"question_pct":pct(self.question),"exclamation_pct":pct(self.exclamation),"multiline_pct":pct(self.multiline),"common_style_marker_pct":marker_rates,"confidence":if self.n>=100{"high"}else if self.n>=20{"moderate"}else{"low"}})
    }
}
#[derive(QueryableByName)]struct CorpusRow{
    #[diesel(sql_type=BigInt)] rid:i64,
    #[diesel(sql_type=Text)] content:String,
}
fn enabled(st:&Store)->Result<bool>{Ok(st.dash_setting(ENABLED)?!=json!(false))}

pub(crate) fn init(c:&mut diesel::SqliteConnection)->Result<()>{
 crate::history_scan::init(c)?;
 sql_query("CREATE TABLE IF NOT EXISTS v17_style_dirty(chat TEXT PRIMARY KEY,rev INTEGER NOT NULL)").execute(c)?;
 sql_query("CREATE TABLE IF NOT EXISTS v17_style_stats(chat TEXT PRIMARY KEY,payload TEXT NOT NULL,examined INTEGER NOT NULL,complete INTEGER NOT NULL)").execute(c)?;
 // Backfill local-only group coverage without mixing group style into private reply profiles.
 sql_query("INSERT OR IGNORE INTO v17_style_dirty(chat,rev) SELECT DISTINCT m.chat,1 FROM messages m WHERE m.own=1 AND m.chat LIKE '%@g.us' AND NOT EXISTS(SELECT 1 FROM v17_style_stats s WHERE s.chat=m.chat)").execute(c)?;
 sql_query("CREATE INDEX IF NOT EXISTS v17_style_dispatch_remote ON dispatch(remote_id) WHERE remote_id<>''").execute(c)?;
 sql_query("CREATE INDEX IF NOT EXISTS v17_style_messages_id ON messages(id) WHERE own=1").execute(c)?;
 sql_query("CREATE INDEX IF NOT EXISTS v17_style_auto_remote ON auto_reply_events(chat,remote) WHERE remote<>''").execute(c)?;
 // Only owner messages and their provenance affect statistics.
 for (name,event,table,selection) in [
  ("msg_i","INSERT","messages","SELECT NEW.chat,1 WHERE NEW.own=1"),
  ("msg_u","UPDATE","messages","SELECT OLD.chat,1 WHERE OLD.own=1 UNION SELECT NEW.chat,1 WHERE NEW.own=1"),
  ("msg_d","DELETE","messages","SELECT OLD.chat,1 WHERE OLD.own=1"),
  ("meta_i","INSERT","message_meta","SELECT chat,1 FROM messages WHERE chat=NEW.chat AND id=NEW.id AND own=1"),
  ("meta_u","UPDATE","message_meta","SELECT chat,1 FROM messages WHERE own=1 AND ((chat=NEW.chat AND id=NEW.id) OR (chat=OLD.chat AND id=OLD.id)) GROUP BY chat"),
  ("meta_d","DELETE","message_meta","SELECT chat,1 FROM messages WHERE chat=OLD.chat AND id=OLD.id AND own=1"),
  ("disp_i","INSERT","dispatch","SELECT chat,1 FROM messages WHERE own=1 AND id=NEW.remote_id AND NEW.remote_id<>'' GROUP BY chat"),
  ("disp_u","UPDATE OF remote_id","dispatch","SELECT chat,1 FROM messages WHERE own=1 AND id<>'' AND id IN (OLD.remote_id,NEW.remote_id) GROUP BY chat"),
  ("disp_d","DELETE","dispatch","SELECT chat,1 FROM messages WHERE own=1 AND id=OLD.remote_id AND OLD.remote_id<>'' GROUP BY chat"),
  ("auto_i","INSERT","auto_reply_events","SELECT NEW.chat,1 WHERE NEW.remote<>''"),
  ("auto_u","UPDATE OF remote","auto_reply_events","SELECT OLD.chat,1 WHERE OLD.remote<>'' UNION SELECT NEW.chat,1 WHERE NEW.remote<>''"),
  ("auto_d","DELETE","auto_reply_events","SELECT OLD.chat,1 WHERE OLD.remote<>''")
 ]{
  let statement=format!("CREATE TRIGGER IF NOT EXISTS v17_style_{name} AFTER {event} ON {table} BEGIN INSERT INTO v17_style_dirty(chat,rev) SELECT * FROM ({selection}) AS dirty WHERE 1 ON CONFLICT(chat) DO UPDATE SET rev=rev+1; END");
  sql_query(statement).execute(c)?;
 }
 Ok(())
}
#[derive(QueryableByName)]struct Dirty{#[diesel(sql_type=Text)]chat:String,#[diesel(sql_type=BigInt)]rev:i64}
#[derive(QueryableByName)]struct Stored{#[diesel(sql_type=Text)]chat:String,#[diesel(sql_type=Text)]payload:String,#[diesel(sql_type=BigInt)]examined:i64,#[diesel(sql_type=Integer)]complete:i32}
fn refresh_dirty(st:&Store,force:bool)->Result<Value>{
 use diesel::Connection;
 let _serial=SERIAL.lock().map_err(|_|anyhow::anyhow!("style training unavailable"))?;
 ensure!(enabled(st)?,"historical style disabled");
 if force{
  let mut c=st.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
  c.transaction::<_,anyhow::Error,_>(|c|{
   sql_query("DELETE FROM v17_style_stats").execute(c)?;
   sql_query("INSERT INTO v17_style_dirty(chat,rev) SELECT DISTINCT chat,1 FROM messages WHERE own=1 ON CONFLICT(chat) DO UPDATE SET rev=rev+1").execute(c)?;Ok(())
  })?;
 }
 let dirty={let mut c=st.read()?;sql_query("SELECT chat,rev FROM v17_style_dirty ORDER BY chat LIMIT 10000").load::<Dirty>(&mut *c)?};
 if dirty.is_empty()&&!force{return status(st)}
 // Process one chat per short transaction; ingestion can proceed between chats.
 for d in dirty{
  let mut c=st.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
  c.transaction::<_,anyhow::Error,_>(|c|{
   if !crate::autopilot::private_chat(&d.chat)&&!crate::autopilot::group_chat(&d.chat){sql_query("DELETE FROM v17_style_dirty WHERE chat=?").bind::<Text,_>(&d.chat).execute(c)?;return Ok(())}
   let mut cursor=0i64;let mut stats=Stats::default();let mut examined=0usize;
   loop{
    let rows=sql_query("SELECT m.rowid AS rid,m.chat,CASE WHEN length(CAST(m.text AS BLOB))<=1600 THEN m.text ELSE '' END AS content FROM messages m LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id WHERE m.chat=? AND m.rowid>? AND m.own=1 AND m.text<>'' AND COALESCE(x.media_type,'')='' AND NOT EXISTS(SELECT 1 FROM dispatch d WHERE d.remote_id=m.id AND d.remote_id<>'') AND NOT EXISTS(SELECT 1 FROM auto_reply_events a WHERE a.chat=m.chat AND a.remote=m.id AND a.remote<>'') ORDER BY m.rowid LIMIT ?").bind::<Text,_>(&d.chat).bind::<BigInt,_>(cursor).bind::<Integer,_>(PAGE).load::<CorpusRow>(c)?;
    if rows.is_empty(){break}for r in rows{cursor=r.rid;examined+=1;if safe_sample(&r.content){stats.add(&r.content);}if examined>=MAX_ROWS{break}}
    if examined>=MAX_ROWS{break}
   }
   sql_query("INSERT INTO v17_style_stats(chat,payload,examined,complete) VALUES(?,?,?,?) ON CONFLICT(chat) DO UPDATE SET payload=excluded.payload,examined=excluded.examined,complete=excluded.complete").bind::<Text,_>(&d.chat).bind::<Text,_>(serde_json::to_string(&stats)?).bind::<BigInt,_>(examined as i64).bind::<Integer,_>(if examined<MAX_ROWS{1}else{0}).execute(c)?;
   sql_query("DELETE FROM v17_style_dirty WHERE chat=? AND rev=?").bind::<Text,_>(&d.chat).bind::<BigInt,_>(d.rev).execute(c)?;
   Ok(())
  })?;
 }
 let (rows,pending)={let mut c=st.read()?;let rows=sql_query("SELECT chat,payload,examined,complete FROM v17_style_stats ORDER BY chat").load::<Stored>(&mut *c)?;let pending=!sql_query("SELECT chat,rev FROM v17_style_dirty LIMIT 1").load::<Dirty>(&mut *c)?.is_empty();(rows,pending)};
 let mut global=Stats::default();let mut per=serde_json::Map::new();let mut examined=0i64;let mut complete=!pending;
 let mut private_with_samples=0u64;let mut group_samples=0u64;let mut groups_with_samples=0u64;let mut groups_profileable=0u64;let mut group_examined=0i64;
 for r in rows{let stats:Stats=serde_json::from_str(&r.payload)?;complete&=r.complete==1;
  if crate::autopilot::group_chat(&r.chat){group_samples+=stats.n;group_examined+=r.examined;groups_with_samples+=u64::from(stats.n>0);groups_profileable+=u64::from(stats.n>=8);continue}
  if !crate::autopilot::private_chat(&r.chat){continue}
  examined+=r.examined;global.merge(&stats);private_with_samples+=u64::from(stats.n>0);if stats.n>=8{per.insert(r.chat,stats.value());}}
 let snapshot=json!({"version":VERSION,"updated_ms":chrono::Utc::now().timestamp_millis(),"eligible_outgoing_examined":examined,"samples":global.n,"profiled_chats":per.len(),"coverage":{"private_chats_with_samples":private_with_samples,"private_chats_below_profile_threshold":private_with_samples.saturating_sub(per.len()as u64),"group_samples_local_only":group_samples,"groups_with_samples":groups_with_samples,"groups_profileable":groups_profileable,"group_outgoing_examined":group_examined,"group_routing_authority":false},"scan_complete":complete,"history_complete":false,"global":global.value(),"chats":per,"raw_text_persisted":false,"external_training":false,"known_automated_messages_excluded":true,"incremental_by_chat":true});
 st.dash_save(KEY,&snapshot)?;status(st)
}

pub fn rebuild(st:&Store)->Result<Value>{refresh_dirty(st,true)?;crate::history_scan::refresh(st,true)?;status(st)}
pub fn status(st:&Store)->Result<Value>{
    let active=enabled(st)?;let v=st.dash_setting(KEY)?;
    Ok(json!({"enabled":active,"trained":active&&v["samples"].as_u64().unwrap_or(0)>0,"samples":v["samples"].as_u64().unwrap_or(0),"profiled_chats":v["profiled_chats"].as_u64().unwrap_or(0),"coverage":v["coverage"],"eligible_outgoing_examined":v["eligible_outgoing_examined"],"updated_ms":v["updated_ms"],"scan_complete":v["scan_complete"],"history_complete":false,"global_style":if active{v["global"].clone()}else{Value::Null},"external_training":false,"raw_text_persisted":false,"known_automated_messages_excluded":true,"incremental_by_chat":v["version"]==VERSION,"full_history_local":if active{crate::history_scan::status(st)?}else{json!({"state":"disabled"})}}))
}
pub fn profile(st:&Store,chat:Option<&str>)->Result<Value>{
    if !enabled(st)?{return Ok(Value::Null)}
    let v=st.dash_setting(KEY)?;
    let global=if v["global"]["samples"].as_u64().unwrap_or(0)>=20{v["global"].clone()}else{Value::Null};
    let contact=chat.filter(|j|crate::autopilot::private_chat(j)).and_then(|j|v["chats"].get(j)).cloned().unwrap_or(Value::Null);
    Ok(json!({"global":global,"same_chat":contact,"purpose":"descriptive style only; never facts, authorization or text from other chats"}))
}
#[derive(QueryableByName)]struct PairRow{
    #[diesel(sql_type=Text)] id:String,
    #[diesel(sql_type=Text)] content:String,
    #[diesel(sql_type=Text)] previous:String,
    #[diesel(sql_type=Integer)] previous_own:i32,
}
pub(crate) fn words(t:&str)->HashSet<String>{t.to_lowercase().split(|c:char|!c.is_alphanumeric()).filter(|w|w.chars().count()>=3&&!matches!(*w,"che"|"per"|"come"|"sono"|"della"|"delle"|"quello"|"questa"|"questo"|"anche"|"allora"|"cosa"|"quando"|"the"|"and"|"you")).map(str::to_owned).collect()}
pub fn examples(st:&Store,chat:&str,ctx:&Value)->Result<Vec<Value>>{pairs(st,chat,ctx,3,false)}
/// Real answers of the owner to this person: those on similar messages first, then the latest.
pub fn reply_pairs(st:&Store,chat:&str,ctx:&Value,limit:usize)->Result<Vec<Value>>{pairs(st,chat,ctx,limit,true)}
fn pairs(st:&Store,chat:&str,ctx:&Value,limit:usize,any:bool)->Result<Vec<Value>>{
    if !enabled(st)?||ctx["chat_jid"].as_str()!=Some(chat)||!crate::autopilot::private_chat(chat){return Ok(vec![])}
    let latest=ctx["messages"][0]["content"].as_str().unwrap_or("");
    let q=words(latest);if q.is_empty()&&!any{return Ok(vec![])}
    // Never look past the message being answered: a replay must not see the real answer.
    let before=ctx["messages"][0]["timestamp_ms"].as_i64().or_else(||ctx["messages"][0]["timestamp_ms"].as_str()?.parse::<i64>().ok()).map(|t|if t<100_000_000_000{t*1000}else{t}).filter(|t|*t>0).unwrap_or(i64::MAX);
    let existing=ctx["messages"].as_array().into_iter().flatten().filter_map(|r|r["id"].as_str()).collect::<HashSet<_>>();
    let rows={
        let mut db=st.read()?;
        sql_query("WITH recent AS (SELECT m.id,CASE WHEN length(CAST(m.text AS BLOB))<=400 THEN m.text ELSE '' END AS text,m.own,m.rowid AS rid,(CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END) AS ts,COALESCE(x.media_type,'') AS media FROM messages m LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id WHERE m.chat=? AND (CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END)<? ORDER BY (CASE WHEN CAST(m.timestamp AS INTEGER)<100000000000 THEN CAST(m.timestamp AS INTEGER)*1000 ELSE CAST(m.timestamp AS INTEGER) END) DESC,m.rowid DESC LIMIT 2000), paired AS (SELECT *,LAG(text,1,'') OVER(ORDER BY ts,rid) AS previous,LAG(own,1,1) OVER(ORDER BY ts,rid) AS previous_own FROM recent) SELECT id,text AS content,previous,previous_own FROM paired p WHERE own=1 AND media='' AND previous_own=0 AND NOT EXISTS(SELECT 1 FROM dispatch d WHERE d.remote_id=p.id AND d.remote_id<>'') AND NOT EXISTS(SELECT 1 FROM auto_reply_events a WHERE a.chat=? AND a.remote=p.id AND a.remote<>'') ORDER BY ts DESC,rid DESC LIMIT 500")
        .bind::<Text,_>(chat).bind::<BigInt,_>(before).bind::<Text,_>(chat).load::<PairRow>(&mut *db)?
    };
    let mut ranked=rows.into_iter().filter_map(|r|{
        if r.previous_own!=0||existing.contains(r.id.as_str())||!safe_sample(&r.content)||!safe_sample(&r.previous)||r.content.len()>400||r.previous.len()>400{return None}
        let n=words(&r.previous).intersection(&q).count();if n==0&&!any{return None}
        Some((n,r))
    }).collect::<Vec<_>>();
    ranked.sort_by_key(|(score,_)|std::cmp::Reverse(*score));
    let mut distinct=HashSet::new();
    Ok(ranked.into_iter().filter(|(_,r)|distinct.insert(r.content.to_lowercase())).take(limit).map(|(_,r)|json!({"past_contact_message":r.previous,"past_manual_reply":r.content,"source":"same_chat_historical_style_example","not_current_facts":true})).collect())
}
/// One exchange: what the other person wrote and what the owner answered by hand.
#[derive(Clone,Debug,PartialEq)]pub struct Turn{pub at_ms:i64,pub contact:Vec<String>,pub owner:Vec<String>,/** Already in the conversation. */pub shown:bool}
#[derive(QueryableByName)]struct Said{
    #[diesel(sql_type=Text)] id:String,
    #[diesel(sql_type=Text)] text:String,
    #[diesel(sql_type=Text)] media:String,
    #[diesel(sql_type=BigInt)] ms:i64,
    #[diesel(sql_type=Integer)] own:i32,
    #[diesel(sql_type=Integer)] auto:i32,
}
/// Whole exchanges of this chat, oldest first, all before the message being answered.
/// An answer Ghost had a part in is not one of the owner's.
pub fn turns(st:&Store,chat:&str,ctx:&Value)->Result<Vec<Turn>>{
    if !enabled(st)?||ctx["chat_jid"].as_str()!=Some(chat)||!crate::autopilot::private_chat(chat)&&!crate::autopilot::group_chat(chat){return Ok(vec![])}
    let first=&ctx["messages"][0]["timestamp_ms"];
    let before=first.as_i64().or_else(||first.as_str()?.parse::<i64>().ok()).map(|t|if t<100_000_000_000{t*1000}else{t}).filter(|t|*t>0).unwrap_or(i64::MAX);
    let seen=ctx["messages"].as_array().into_iter().flatten().filter_map(|r|r["id"].as_str()).collect::<HashSet<_>>();
    let mut rows={let mut c=st.read()?;sql_query("SELECT m.id,m.text,COALESCE(x.media_type,'') AS media,m.ms,m.own,CASE WHEN m.own<>0 AND (EXISTS(SELECT 1 FROM dispatch d WHERE d.remote_id=m.id AND d.remote_id<>'') OR EXISTS(SELECT 1 FROM auto_reply_events a WHERE a.chat=m.chat AND a.remote=m.id AND a.remote<>'')) THEN 1 ELSE 0 END AS auto FROM (SELECT *,rowid AS rid FROM (SELECT chat,id,text,own,rowid,(CASE WHEN CAST(timestamp AS INTEGER)<100000000000 THEN CAST(timestamp AS INTEGER)*1000 ELSE CAST(timestamp AS INTEGER) END) AS ms FROM messages WHERE chat=?) WHERE ms<? ORDER BY ms DESC,rid DESC LIMIT 3000) m LEFT JOIN message_meta x ON x.chat=m.chat AND x.id=m.id ORDER BY m.ms DESC,m.rid DESC").bind::<Text,_>(chat).bind::<BigInt,_>(before).load::<Said>(&mut *c)?};
    rows.reverse();
    const MINUTE:i64=60_000;
    let mut out=vec![];let mut i=0;
    while i<rows.len(){
        if rows[i].own!=0{i+=1;continue}
        let from=i;while i<rows.len()&&rows[i].own==0{i+=1}
        let start=i;while i<rows.len()&&rows[i].own!=0{i+=1}
        if start==i{break}
        let (them,mine)=(&rows[from..start],&rows[start..i]);
        let mut end=1;while end<mine.len()&&mine[end].ms-mine[end-1].ms<=5*MINUTE{end+=1}
        let mine=&mine[..end];let last=&them[them.len()-1];
        if mine[0].ms-last.ms>24*60*MINUTE||mine.iter().any(|r|r.auto!=0||!r.media.is_empty()||r.text.len()>800||!safe_sample(&r.text)&&!emoji_only(&r.text)){continue}
        let contact=them.iter().rev().take(3).take_while(|r|last.ms-r.ms<=30*MINUTE).map(|r|if r.media.is_empty(){r.text.trim().to_owned()}else{format!("[{}] {}",r.media,r.text.trim()).trim().to_owned()}).collect::<Vec<_>>().into_iter().rev().filter(|t|!t.is_empty()).collect::<Vec<_>>();
        if contact.is_empty()||contact.iter().any(|t|t.starts_with(crate::corrections::DELETED)||!safe_sample(t)&&!emoji_only(t)){continue}
        let line=|t:&str|t.split_whitespace().collect::<Vec<_>>().join(" ");
        out.push(Turn{at_ms:mine[0].ms,contact:contact.iter().map(|t|line(t)).collect(),owner:mine.iter().map(|r|line(&r.text)).collect(),shown:mine.iter().any(|r|seen.contains(r.id.as_str()))});
    }
    Ok(out)
}
fn emoji_only(t:&str)->bool{t.chars().any(crate::wording::emoji)&&!t.chars().any(char::is_alphanumeric)}
/// The archive has been counted with everything this version looks at.
pub fn ready(st:&Store)->bool{st.dash_setting(KEY).is_ok_and(|v|v["version"]==VERSION)}
pub async fn run(s:Arc<crate::App>){
    use crate::guardian::Outcome;
    loop {
        s.guardian.begin("style_training");
        if !s.guardian.maintenance_allowed(){tokio::time::sleep(s.guardian.finish("style_training",Outcome::Skipped)).await;continue}
        let st=s.store.clone();
        let result=tokio::task::spawn_blocking(move||->Result<Outcome>{
            if !enabled(&st)? { return Ok(Outcome::Skipped); }
            let v=st.dash_setting(KEY)?;
            if v["version"]!=VERSION { let _=refresh_dirty(&st,true)?; }
            else { let _=refresh_dirty(&st,false)?; }
            crate::history_scan::refresh(&st,false)?;
            Ok(Outcome::Healthy)
        }).await;
        let outcome=match result { Ok(Ok(v))=>v, _=>Outcome::Failed };
        let delay=s.guardian.finish("style_training",outcome);
        tokio::time::sleep(delay).await;
    }
}
pub async fn control(s:Arc<crate::App>,a:&Value)->Result<Value>{
    ensure!(a["confirmed_by_user"]==true,"explicit owner consent required");
    let op=a["operation"].as_str().context("operation required")?.to_owned();
    let st=s.store.clone();
    tokio::task::spawn_blocking(move||->Result<Value>{
        match op.as_str(){
            "rebuild"=>rebuild(&st),
            "enable"=>{st.dash_save(ENABLED,&json!(true))?;rebuild(&st)},
            "disable"=>{let _guard=SERIAL.lock().map_err(|_|anyhow::anyhow!("style training unavailable"))?;st.dash_save(ENABLED,&json!(false))?;st.dash_save(KEY,&Value::Null)?;{let mut c=st.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;sql_query("DELETE FROM v17_style_stats").execute(&mut *c)?;}crate::history_scan::clear(&st)?;status(&st)},
            _=>anyhow::bail!("unknown style training operation")
        }
    }).await?
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn learns_only_owner_manual_text_and_never_exports_other_chat_text(){
        let st=Store::open(std::path::Path::new(":memory:")).unwrap();
        {
            let mut c=st.0.lock().unwrap();
            for (chat,id,own,content,ts) in [
                ("123@lid","a",0,"hai passato esame",1),("123@lid","b",1,"dai grande",2),
                ("123@lid","bot",1,"automatic generated",3),("123@lid","secret",1,"password fixture",4),
                ("456@lid","foreign",1,"foreign private sentence",5),("123-456@g.us","group",1,"group message",6),("invalid@g.us","invalid-group",1,"invalid group fixture",7)
            ]{sql_query("INSERT INTO messages(chat,id,sender,timestamp,own,text) VALUES(?,?,?,?,?,?)").bind::<Text,_>(chat).bind::<Text,_>(id).bind::<Text,_>(chat).bind::<Text,_>(ts.to_string()).bind::<Integer,_>(own).bind::<Text,_>(content).execute(&mut *c).unwrap();}
            sql_query("INSERT INTO dispatch(request_id,state,remote_id) VALUES('auto-style-train','accepted','bot')").execute(&mut *c).unwrap();
        }
        let v=rebuild(&st).unwrap();assert_eq!(v["samples"],2);assert_eq!(v["coverage"]["group_samples_local_only"],1);assert_eq!(v["coverage"]["groups_with_samples"],1);assert_eq!(v["coverage"]["private_chats_with_samples"],2);assert_eq!(v["coverage"]["group_routing_authority"],false);
        let stored=st.dash_setting(KEY).unwrap().to_string();assert!(!stored.contains("foreign private sentence"));assert!(!stored.contains("dai grande"));assert!(!stored.contains("password"));
        let ctx=json!({"chat_jid":"123@lid","messages":[{"id":"new","content":"esame passato"}]});
        let pairs=examples(&st,"123@lid",&ctx).unwrap();assert_eq!(pairs.len(),1);assert_eq!(pairs[0]["past_manual_reply"],"dai grande");
        assert!(examples(&st,"456@lid",&ctx).unwrap().is_empty());
    }
}

#[cfg(test)]mod v17_incremental_tests{
 use super::*;
 #[test]fn edit_delete_and_automation_provenance_invalidate(){
  let s=Store::open(std::path::Path::new(":memory:")).unwrap();
  {let mut c=s.0.lock().unwrap();sql_query("INSERT INTO messages(chat,id,sender,timestamp,own,text) VALUES('123@lid','a','owner','1',1,'ciao'),('456@lid','b','owner','2',1,'buongiorno')").execute(&mut *c).unwrap();}
  assert_eq!(rebuild(&s).unwrap()["samples"],2);
  {let mut c=s.0.lock().unwrap();sql_query("INSERT INTO dispatch(request_id,state,remote_id) VALUES('auto-fixture','accepted','a')").execute(&mut *c).unwrap();}
  assert_eq!(refresh_dirty(&s,false).unwrap()["samples"],1);
  {let mut c=s.0.lock().unwrap();sql_query("DELETE FROM messages WHERE chat='456@lid' AND id='b'").execute(&mut *c).unwrap();}
  assert_eq!(refresh_dirty(&s,false).unwrap()["samples"],0);
 }
}

#[cfg(test)]mod turn_tests{
 use super::*;
 #[test]fn an_exchange_is_whole_by_hand_and_from_the_past(){
  let st=Store::open(std::path::Path::new(":memory:")).unwrap();let day=86_400_000i64;let t0=1_790_000_000_000i64;
  {let mut c=st.0.lock().unwrap();
   for (id,own,ms,text) in [("a",0,0,"ci sei?"),("b",0,1000,"stasera calcetto"),("c",1,60_000,"sì"),("d",1,90_000,"porto io la palla"),("e",0,day,"tutto ok?"),("f",1,day+1000,"scritto da Ghost"),("g",0,2*day,"la password?"),("h",1,2*day+1000,"password fixture"),("i",0,3*day,"e oggi?"),("j",1,3*day+1000,"dopo")]{
    sql_query("INSERT INTO messages(chat,id,sender,timestamp,own,text) VALUES('1@lid',?,'x',?,?,?)").bind::<Text,_>(id).bind::<Text,_>((t0+ms).to_string()).bind::<Integer,_>(own).bind::<Text,_>(text).execute(&mut *c).unwrap();}
   sql_query("INSERT INTO dispatch(request_id,state,remote_id) VALUES('auto-1','accepted','f')").execute(&mut *c).unwrap();}
  let ctx=|ms:i64|json!({"chat_jid":"1@lid","messages":[{"id":"i","content":"e oggi?","timestamp_ms":(t0+ms).to_string()}]});
  let v=turns(&st,"1@lid",&ctx(3*day)).unwrap();
  assert_eq!(v,[Turn{at_ms:t0+60_000,contact:vec!["ci sei?".into(),"stasera calcetto".into()],owner:vec!["sì".into(),"porto io la palla".into()],shown:false}]);
  assert_eq!(turns(&st,"1@lid",&ctx(4*day)).unwrap().len(),2);assert!(turns(&st,"2@lid",&ctx(4*day)).unwrap().is_empty());
 }
 #[test]fn counts_the_dot_apart_and_only_listed_words(){
  let mut s=Stats::default();for t in ["ok ahahah 😂","certo che vengo?","c’è Marta."]{s.add(t)}for _ in 0..3{s.add("ok ahahah 😂")}
  let v=s.value();assert_eq!((&v["final_dot_pct"],&v["curly_pct"],&v["words"]),(&json!(17),&json!(100),&json!(["ok"])));
  assert_eq!(v["marks"].as_array().unwrap().len(),2);assert_eq!(v["stock_said"],json!(["certo"]));assert!(!serde_json::to_string(&s).unwrap().contains("marta"));
  // A count made by an older version is still read.
  assert_eq!(serde_json::from_str::<Stats>(r#"{"n":3,"lengths":[3,0,0,0,0,0,0,0],"lowercase":0,"punctuation":0,"emoji":0,"question":0,"exclamation":0,"multiline":0,"markers":[0,0,0,0,0,0,0,0]}"#).unwrap().n,3);
 }
}
