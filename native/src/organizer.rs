//! Owner-only self-chat and local reminders/digest. No third-party sends.
use crate::{App,store::Store};
use anyhow::{Result,Context,ensure};
use serde_json::{Value,json};
use diesel::{RunQueryDsl,sql_query,QueryableByName,Connection,SqliteConnection};
use diesel::sql_types::{Text,BigInt};
use crate::command_engine::Word;
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
static RUNNING:AtomicBool=AtomicBool::new(false);
struct Worker;impl Drop for Worker{fn drop(&mut self){RUNNING.store(false,Ordering::Release);}}
fn now()->i64{chrono::Utc::now().timestamp_millis()}
pub fn status(st:&Store)->Value{json!({"worker_running":RUNNING.load(Ordering::Acquire),"self_chat_enabled":true,"settings":settings(st),"third_party_sends":false})}
/// Saved choices over the defaults: Ghost speaks first, quiet at night, brief at eight.
pub fn settings(st:&Store)->Value{
 let mut v=json!({"reminders_enabled":true,"proactive":true,"only_when_called":false,"digest_hour":8,"quiet_from":23,"quiet_to":7,"timezone":"Europe/Rome"});
 if let Some(o)=st.dash_setting("organizer_settings").unwrap_or(Value::Null).as_object(){for(k,x)in o{v[k.as_str()]=x.clone();}}v
}
pub fn configure(st:&Store,v:&Value)->Result<Value>{
 let o=v.as_object().context("settings required")?;ensure!(o.keys().all(|k|matches!(k.as_str(),"confirmed_by_user"|"reminders_enabled"|"proactive"|"only_when_called"|"digest_hour"|"quiet_from"|"quiet_to"|"timezone"))&&v["confirmed_by_user"]==true,"explicit owner configuration required");
 let mut result=settings(st);
 for k in ["reminders_enabled","proactive","only_when_called"]{if let Some(x)=v.get(k){ensure!(x.is_boolean(),"invalid switch");result[k]=x.clone();}}
 for k in ["quiet_from","quiet_to"]{if let Some(x)=v.get(k){ensure!(x.as_u64().is_some_and(|h|h<24),"invalid quiet hour");result[k]=x.clone();}}
 if let Some(x)=v.get("digest_hour"){ensure!(x.is_null()||x.as_u64().is_some_and(|h|h<24),"invalid digest hour");result["digest_hour"]=x.clone();}
 if let Some(x)=v.get("timezone"){let tz=x.as_str().context("timezone")?;let _:chrono_tz::Tz=tz.parse().map_err(|_|anyhow::anyhow!("invalid timezone"))?;result["timezone"]=x.clone();}
 st.dash_save("organizer_settings",&result)?;Ok(json!({"settings":result,"local_notifications_only":true,"sent":false}))
}
// Owner-initiated local commitments. No external send or calendar write.
pub fn save_work(st:&Store,a:&Value)->Result<Value>{
    let id=a["record_id"].as_str().filter(|v|!v.is_empty()&&v.len()<=128);
    ensure!(a["record_id"].is_null()||id.is_some(),"invalid work id");
    let changes=a["changes"].as_object().context("work changes required")?;
    ensure!(!changes.is_empty()&&changes.keys().all(|k|matches!(k.as_str(),"title"|"state"|"due_at"|"remind_at")),"invalid work changes");
    let mut data=a["changes"].clone();
    if let Some(id)=id{follow_repeat(&st.record("work",id)?["data"],&mut data,crate::companion::zone(st))?;}
    if id.is_none(){data["owner"]=json!("me");data["state"]=json!("open");}
    if let Some(state)=data.get("state"){ensure!(state.as_str().is_some_and(|s|matches!(s,"open"|"waiting"|"done"|"skip"|"snoozed")),"invalid work state");}
    let saved=st.save_record("work",id,data)?;
    crate::events::publish("work");
    Ok(saved)
}
/// A new time for a repeating reminder moves the whole series; no time ends it.
fn follow_repeat(old:&Value,data:&mut Value,tz:chrono_tz::Tz)->Result<()>{
    let at=|v:&Value|v.as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok());
    if old["repeat"].is_null()||data.get("remind_at").is_none(){return Ok(())}
    let Some(new)=at(&data["remind_at"])else{data["repeat"]=Value::Null;return Ok(())};
    // The dashboard sends back the time it was given, to the minute.
    if at(&old["remind_at"]).is_some_and(|t|t.timestamp()/60==new.timestamp()/60){data["remind_at"]=old["remind_at"].clone();return Ok(())}
    let (repeat,first)=crate::proactive::repeating(old["repeat"]["rule"].as_str().unwrap_or(""),new,tz)?;
    data["repeat"]=repeat;data["remind_at"]=json!(first.to_rfc3339());Ok(())
}
#[derive(QueryableByName)]struct Record{#[diesel(sql_type=Text)]id:String,#[diesel(sql_type=Text)]chat:String,#[diesel(sql_type=Text)]payload:String}
#[derive(QueryableByName)]struct Count{#[diesel(sql_type=BigInt)]n:i64}
fn emit(c:&mut SqliteConnection,id:&str,chat:&str,kind:&str,data:&Value)->Result<bool>{
 let n=sql_query("INSERT OR IGNORE INTO organizer_events(id,state,created_ms) VALUES(?,'emitted',?)").bind::<Text,_>(id).bind::<BigInt,_>(now()).execute(c)?;
 if n==0{return Ok(false)}
 sql_query("INSERT OR IGNORE INTO records(kind,id,chat,payload,updated_ms) VALUES('notification',?,?,?,?)").bind::<Text,_>(id).bind::<Text,_>(chat).bind::<Text,_>(data.to_string()).bind::<BigInt,_>(now()).execute(c)?;
 sql_query("INSERT INTO activity(kind,record_id,state,created_ms) VALUES('notification',?,?,?)").bind::<Text,_>(id).bind::<Text,_>(kind).bind::<BigInt,_>(now()).execute(c)?;Ok(true)
}
impl Store{
 fn reminder_tick(&self)->Result<usize>{
    let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
    c.transaction::<usize,anyhow::Error,_>(|c|{
      let rows=sql_query("SELECT id,chat,payload FROM records WHERE kind='work' AND json_extract(payload,'$.state') IN ('open','waiting','snoozed') AND julianday(json_extract(payload,'$.remind_at'))<=julianday('now') AND NOT EXISTS (SELECT 1 FROM organizer_reminder_seen e WHERE e.work_id=records.id AND e.remind_at=json_extract(records.payload,'$.remind_at')) ORDER BY updated_ms LIMIT 500").load::<Record>(c)?;
      let mut emitted=0;
      for r in rows{
        let d:Value=serde_json::from_str(&r.payload)?;let Some(at)=d["remind_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok())else{continue};
        if at.timestamp_millis()>now(){continue}
        sql_query("INSERT OR IGNORE INTO organizer_reminder_seen(work_id,remind_at) VALUES(?,?)").bind::<Text,_>(&r.id).bind::<Text,_>(d["remind_at"].as_str().unwrap_or("")).execute(c)?;
        let id=crate::store::fingerprint("reminder",&json!({"work_id":r.id,"at_ms":at.timestamp_millis()}));
        if d["cancel_on_reply"]==true{
          if let Some(source)=d["source_message_id"].as_str(){
            let replied=sql_query("SELECT COUNT(*) AS n FROM messages source JOIN messages reply ON reply.chat=source.chat AND reply.own=0 AND (CASE WHEN CAST(reply.timestamp AS INTEGER)<100000000000 THEN CAST(reply.timestamp AS INTEGER)*1000 ELSE CAST(reply.timestamp AS INTEGER) END)>(CASE WHEN CAST(source.timestamp AS INTEGER)<100000000000 THEN CAST(source.timestamp AS INTEGER)*1000 ELSE CAST(source.timestamp AS INTEGER) END) WHERE source.chat=? AND source.id=? AND source.own<>0").bind::<Text,_>(&r.chat).bind::<Text,_>(source).get_result::<Count>(c)?.n>0;
            if replied{sql_query("INSERT OR IGNORE INTO organizer_events(id,state,created_ms) VALUES(?,'cancelled_by_reply',?)").bind::<Text,_>(&id).bind::<BigInt,_>(now()).execute(c)?;continue}
          }
        }
        let title=d["title"].as_str().unwrap_or("").chars().take(512).collect::<String>();
        if emit(c,&id,&r.chat,"reminder_ready",&json!({"type":"reminder","title":title,"work_id":r.id,"chat_jid":r.chat,"due_at":d["due_at"],"remind_at":d["remind_at"],"internal_only":true}))?{emitted+=1;}
        if emitted>=50{break}
      }Ok(emitted)
    })
 }
 /// The next time of what repeats. A series that is over closes a week after its last time.
 fn next_reminders(&self)->Result<()>{
   let tz=crate::companion::zone(self);
   let rows={let mut c=self.read()?;sql_query("SELECT id,chat,payload FROM records WHERE kind='work' AND json_type(payload,'$.repeat')='object' AND json_extract(payload,'$.state') IN ('open','waiting','snoozed') AND julianday(json_extract(payload,'$.remind_at'))<=julianday('now')").load::<Record>(&mut *c)?};
   for r in rows{
     let d:Value=serde_json::from_str(&r.payload)?;let past=d["remind_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok()).map_or(0,|t|t.timestamp_millis());
     match crate::proactive::next(&d["repeat"],tz,now()){
       Some(at)=>{self.save_record("work",Some(&r.id),json!({"remind_at":at.to_rfc3339()}))?;},
       None if past<now()-7*86_400_000=>{self.save_record("work",Some(&r.id),json!({"state":"done"}))?;},
       None=>{}
     }
   }Ok(())
 }
 /// Phone notification for a message Ghost started: WhatsApp stays silent for messages to oneself.
 pub(crate) fn companion_notice(&self,text:&str)->Result<()>{
   let id=crate::store::fingerprint("companion_notice",&json!({"at":now(),"text":text}));
   let mut c=self.0.lock()?;
   c.transaction::<_,anyhow::Error,_>(|c|emit(c,&id,"","companion_message",&json!({"type":"companion","title":text.chars().take(512).collect::<String>(),"internal_only":true})))?;Ok(())
 }
 fn claim_self(&self,j:&SelfJob)->Result<bool>{
    let id=crate::store::fingerprint("self_command",&json!({"chat":j.origin(),"id":j.id}));
    let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
    #[derive(QueryableByName)]struct Manual{#[diesel(sql_type=BigInt)]n:i64}
    let manual=sql_query("SELECT COUNT(*) AS n FROM messages m WHERE m.chat=? AND m.id=? AND m.own=1 AND m.text=? AND NOT EXISTS(SELECT 1 FROM dispatch d WHERE d.remote_id=m.id AND d.remote_id<>'') AND NOT EXISTS(SELECT 1 FROM auto_reply_events a WHERE a.chat=m.chat AND a.remote=m.id AND a.remote<>'')").bind::<Text,_>(j.origin()).bind::<Text,_>(&j.id).bind::<Text,_>(&j.text).get_result::<Manual>(&mut *c)?.n;
    if manual!=1||crate::self_context::generated(&mut *c,&j.text)?{return Ok(false)}
    if let Some(marker)=&j.media_marker{if crate::self_context::generated(&mut *c,marker)?{return Ok(false)}}
    Ok(sql_query("INSERT OR IGNORE INTO organizer_events(id,state,created_ms) VALUES(?,'claimed',?)").bind::<Text,_>(&id).bind::<BigInt,_>(now()).execute(&mut *c)?==1)
 }
}
pub async fn run(s:Arc<App>){
 RUNNING.store(true,Ordering::Release);let _worker=Worker;
 let mut tick=tokio::time::interval(std::time::Duration::from_secs(60));tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
 loop{
  tick.tick().await;if !s.client_running.load(Ordering::Acquire){return}
  if s.store.pause().unwrap_or(true){continue}
  let _=crate::claude_tasks::tick(&s).await;
  let st=s.store.clone();
 let _=tokio::task::spawn_blocking(move||->Result<()>{
    if settings(&st)["reminders_enabled"]==true&&st.reminder_tick()?>0{crate::events::publish("work");}st.next_reminders()
  }).await;
 }
}
/// `chat` is the owner's own chat, where Ghost answers. `group` is set when the owner
/// called Ghost from a group: the message, what it quotes and its file are there.
pub struct SelfJob{pub chat:String,pub group:Option<String>,pub id:String,pub text:String,pub media_kind:String,pub media_marker:Option<String>,pub quoted:Option<String>,pub timestamp_ms:i64}
impl SelfJob{pub fn origin(&self)->&str{self.group.as_deref().unwrap_or(&self.chat)}}
pub fn owner_chat(client:&whatsapp_rust::Client,chat:&str)->bool{
 let Some((id,domain))=chat.split_once('@')else{return false};
 if id.is_empty()||!id.bytes().all(|b|b.is_ascii_digit()){return false}
 match domain{"s.whatsapp.net"=>client.pn().is_some_and(|j|j.user.as_str()==id),"lid"=>client.lid().is_some_and(|j|j.user.as_str()==id),_=>false}
}
/// The only way a message prepared in this chat reaches a contact: a typed "invia"
/// after the preview was delivered, with the conversation still unchanged.
async fn confirm_draft(s:&Arc<App>,j:&SelfJob)->Result<String>{
 ensure!(!s.store.pause()?,"self chat paused");
 match chosen_draft(&s.store,j)?{
  Chosen::Main=>{},
  Chosen::Side(id,fp)=>{
   let draft=s.store.draft_status(&id,false)?;let target=draft["chat_jid"].as_str().context("missing contact")?.to_owned();
   ensure!(!owner_chat(&s.client,&target),"self recipient blocked");
   if draft["status"]!="pending"||!s.store.context_matches(&target,&json!(fp))?{return Ok(CHANGED.into())}
   ensure!(s.store.take_side_draft(&j.chat,&id,&fp,j.timestamp_ms)?,"draft already confirmed or expired");
   return send_confirmed(s,&id,&target).await
  },
  Chosen::Unclear=>return Ok("Ho più di una risposta pronta. Rispondi «invia» direttamente al messaggio di quella giusta.".into()),
  Chosen::Gone=>return Ok("Quella bozza non è più in attesa. Dimmi se la riscrivo.".into()),
 }
 let Some(focus)=s.store.self_focus(&j.chat)?else{return Ok("Non c'è nessuna bozza in attesa.".into())};
 let target=focus["target"].as_str().context("missing contact")?;
 ensure!(!owner_chat(&s.client,target),"self recipient blocked");
 let pending=focus["draft_id"].as_str().unwrap_or("");
 if pending.is_empty(){return Ok("Non c'è nessuna bozza in attesa.".into())}
 let fp=focus["context_fp"].as_str().context("missing context")?;
 if !s.store.context_matches(target,&json!(fp))?{return Ok(CHANGED.into())}
 let draft=s.store.draft_status(pending,false)?;
 ensure!(draft["chat_jid"]==target&&draft["status"]=="pending","draft not pending for this contact");
 ensure!(s.store.take_self_draft(&j.chat,target,pending,fp,j.timestamp_ms)?,"draft already confirmed or expired");
 send_confirmed(s,pending,target).await
}
const CHANGED:&str="Nel frattempo la conversazione è cambiata, quindi non l'ho inviata. Dimmi se la riscrivo.";
enum Chosen{Main,Side(String,String),Unclear,Gone}
/// Which draft "invia" means: the one the owner is answering, or the only one there is.
fn chosen_draft(st:&Store,j:&SelfJob)->Result<Chosen>{
 let side=st.side_drafts(&j.chat)?;
 if let Some(q)=j.quoted.as_deref(){
  let text=st.context(q,Some(&j.chat),0,0).ok().and_then(|v|v["message"]["content"].as_str().map(str::to_owned)).unwrap_or_default();
  return Ok(match st.preview_of(&j.chat,&text)?.as_deref(){
   Some("draft")=>Chosen::Main,
   Some(p)=>side.into_iter().find(|(id,_)|p.strip_prefix("draft:")==Some(id)).map_or(Chosen::Gone,|(id,fp)|Chosen::Side(id,fp)),
   None=>Chosen::Gone
  })
 }
 let ready=|id:&str,fp:&str|st.draft_status(id,false).is_ok_and(|d|d["status"]=="pending"&&st.context_matches(d["chat_jid"].as_str().unwrap_or(""),&json!(fp)).unwrap_or(false));
 let mut side=side.into_iter().filter(|(id,fp)|ready(id,fp)).collect::<Vec<_>>();
 let main=st.self_focus(&j.chat)?.is_some_and(|f|ready(f["draft_id"].as_str().unwrap_or(""),f["context_fp"].as_str().unwrap_or("")));
 Ok(match (main,side.len()){(_,0)=>Chosen::Main,(false,1)=>{let (id,fp)=side.remove(0);Chosen::Side(id,fp)},_=>Chosen::Unclear})
}
async fn send_confirmed(s:&Arc<App>,id:&str,target:&str)->Result<String>{
 let result=crate::assistant::invoke(s.clone(),"send_draft",json!({"draft_id":id})).await?;
 Ok(match result["status"].as_str(){Some("accepted")=>{let _=crate::proactive::mark_useful(&s.store,target);format!("Inviato a {}.",s.store.memory_contact_name(target)?)},_=>"Non so se è partito, quindi non lo rimando: controlla la chat.".into()})
}
/// Write a draft in the owner's style and stage it. `lead` is what Ghost says before it.
pub(crate) async fn prepare_draft(s:&Arc<App>,self_chat:&str,target:&str,instruction:&str,lead:&str)->Result<String>{
 ensure!(!s.store.pause()?&&!instruction.trim().is_empty()&&instruction.len()<=2000&&!crate::memory_backfill::credential_hint(instruction),"self draft unavailable");
 ensure!(!owner_chat(&s.client,target),"self recipient blocked");
 let before=s.store.self_focus(self_chat)?;
 let pending=before.as_ref().and_then(|f|f["draft_id"].as_str()).unwrap_or("").to_owned();
 let generated=crate::assistant::invoke(s.clone(),"gemini_draft_reply",json!({"recipient":target,"instruction":instruction})).await?;
 ensure!(generated["chat_jid"]==target&&generated["sent"]==false,"invalid draft recipient");
 let text=generated["draft"].as_str().filter(|x|!x.trim().is_empty()&&x.len()<=3200).context("draft too long for full owner preview")?;
 let fp=generated["context_fingerprint"].as_str().context("missing draft context")?;
 ensure!(s.store.context_matches(target,&json!(fp))?,"conversation changed; prepare a new draft");
 ensure!(!s.store.pause()?&&s.store.self_focus(self_chat)?==before,"self focus changed");
 if !pending.is_empty(){let _=s.store.draft_status(&pending,true);}
 stage_draft(s,self_chat,target,text,fp,lead).map(|(preview,_)|preview)
}
/// Put a ready text in front of the owner. Returns what Ghost says and the draft id.
pub(crate) fn stage_draft(s:&Arc<App>,self_chat:&str,target:&str,text:&str,fp:&str,lead:&str)->Result<(String,String)>{
 ensure!(!owner_chat(&s.client,target),"self recipient blocked");
 let draft=s.store.prepare_for(target,"","",text,"",crate::self_context::DRAFT_TTL)?;
 let id=draft["draft_id"].as_str().context("missing draft id")?;
 let ask=format!("Per {}:\n«{}»\nScrivi invia per mandarlo, oppure dimmi cosa cambiare.",s.store.memory_contact_name(target)?,text);
 // The preview must reach the owner whole: shorten the lead, never the draft.
 let room=4600usize.saturating_sub(ask.len()+2);
 let mut preview=String::new();for ch in lead.trim().chars(){if preview.len()+ch.len_utf8()>room{break}preview.push(ch)}
 if !preview.is_empty(){preview.push_str("\n\n");}preview.push_str(&ask);
 s.store.set_self_focus(self_chat,target)?;s.store.stage_self_draft(self_chat,target,id,fp,&preview)?;Ok((preview,id.to_owned()))
}
/// A voice note is the owner speaking, but it can never confirm a sending or a deletion.
fn spoken_text(content:&str)->Result<String>{
 let spoken=content.split_whitespace().collect::<Vec<_>>().join(" ");
 ensure!(spoken!="[UNINTELLIGIBLE]"&&crate::command_engine::free_text(&spoken),"unintelligible voice note");
 ensure!(!matches!(crate::command_engine::word(&spoken),Some(Word::Send|Word::Delete|Word::Add|Word::Move|Word::Confirm)),"typed confirmation required");Ok(spoken)
}
/// The whole answer, so that the preview the owner confirms is exactly what was shown.
pub(crate) fn stage_forget(st:&Store,self_chat:&str,id:&str,lead:&str)->Result<String>{
 let (kind,r)=if let Ok(r)=st.record("memory",id){("memory",r)}else{("correction",st.record("correction",id)?)};
 let text=r["data"]["text"].as_str().context("memory unavailable")?;
 let shown=if crate::memory_backfill::credential_hint(text){"[contenuto riservato]".to_owned()}else{text.chars().take(500).collect()};
 let ask=format!("Elimino questo ricordo?\n«{shown}»\nScrivi elimina per confermare. I messaggi originali e i backup restano.");
 let lead=lead.chars().take(800).collect::<String>();
 let preview=if lead.trim().is_empty(){ask}else{format!("{}\n\n{ask}",lead.trim())};
 st.drop_self_preview(self_chat,"change")?;st.stage_self_forget(self_chat,kind,id,&crate::store::fingerprint("memory_forget",&r),&preview)?;Ok(preview)
}
const SWITCHED_OFF:&str="Nella pagina Plugin hai scelto di non farmi toccare gli impegni: apri Calendario, cambia «Aggiunge, sposta ed elimina impegni» e richiedimelo.";
fn day_and_hours(x:chrono::DateTime<chrono_tz::Tz>,y:chrono::DateTime<chrono_tz::Tz>)->String{
 format!("{} {}{}",crate::companion::weekday(x.date_naive()),x.format("%d/%m/%Y dalle %H:%M"),if x.date_naive()==y.date_naive(){format!(" alle {}",y.format("%H:%M"))}else{format!(" al {}",y.format("%d/%m alle %H:%M"))})
}
/// Where Ghost writes, unless the owner names another calendar for that appointment.
const OWN_CALENDAR:&str="Impegni";
/// In front of the title of everything Ghost adds, so that the owner tells it at a glance.
pub(crate) const MARK:&str="👻";
fn is_own(name:&str)->bool{name.trim().to_lowercase()==OWN_CALENDAR.to_lowercase()}
/// The calendar the model gave back counts only if the owner really named it.
fn named<'a>(asked:&'a str,said:&str)->&'a str{if said.to_lowercase().contains(&asked.trim().to_lowercase()){asked}else{""}}
const TITLE_KEYS:[&str;14]=["text","title","summary","name","event","what","subject","label","content","description","titolo","nome","evento","cosa"];
const TIME_KEYS:[&str;10]=["at","start","when","datetime","date_time","start_time","starts_at","from","inizio","quando"];
/// An answer with its fields one level down ("event":{"title":…}) read as if they were on top.
fn flat(a:&Value)->Value{
 let mut out=a.clone();
 for inner in a.as_object().into_iter().flatten().filter_map(|(_,v)|v.as_object()){for (k,v) in inner{if k!="type"&&!v.is_object()&&(out[k].is_null()||out[k]==""||out[k].is_object()){out[k]=v.clone()}}}
 out
}
/// Which fields came back, never what they said: names of our own list, or only how many others.
pub(crate) fn log_shape(a:&Value){
 let names=|v:&Value|v.as_object().into_iter().flatten().filter(|(_,v)|!v.is_null()&&*v!="").map(|(k,v)|{let known=TITLE_KEYS.iter().chain(&TIME_KEYS).chain(&["type","hours","place","calendar","person","ref","repeat","date","time","day","data","params"]).any(|x|x==k);format!("{}{}",if known{k.as_str()}else{"other"},if v.is_object(){"{}"}else{""})}).collect::<Vec<_>>();
 println!("v20_event_shape {}",json!({"fields":names(a),"inside":names(&flat(a)).len()}));
}
/// The fields of an appointment under the names models give them, or as they told them in
/// `say`, with the day and the hour the owner typed when none that can be read came back.
pub(crate) fn event_fields(a:&Value,said:&str,say:&str,now:i64,tz:chrono_tz::Tz)->Value{
 let mut a=flat(a);
 let text=|a:&Value,k:&str|a[k].as_str().map(str::trim).filter(|v|!v.is_empty()).map(str::to_owned);
 let title=TITLE_KEYS.iter().find_map(|k|text(&a,k)).or_else(||{let (_,rest)=say.split_once('«')?;let (t,_)=rest.split_once('»')?;(!t.trim().is_empty()&&t.chars().count()<=80).then(||t.trim().to_owned())});
 if let Some(t)=title{a["text"]=json!(t)}
 let day=["date","day","data"].iter().find_map(|k|text(&a,k));let hour=["time","hour","ora"].iter().find_map(|k|text(&a,k));
 let mut times=TIME_KEYS.iter().filter_map(|k|text(&a,k)).collect::<Vec<_>>();
 if let (Some(d),Some(h))=(day,hour){times.push(format!("{d}T{h}"))}
 let read=|t:&String|crate::companion::future_time(t,now,tz);
 if times.iter().all(|t|read(t).is_err_and(|e|e.to_string()!="time past")){times.extend(crate::companion::said_time(said,now,tz))}
 if let Some(t)=times.iter().find(|t|read(t).is_ok()).or_else(||times.iter().find(|t|read(t).is_err_and(|e|e.to_string()=="time past"))).or(times.first()).cloned(){a["at"]=json!(t)}
 a
}
/// A title is never worth a question: what was kept from the request before, the person, or
/// a plain word the owner can change.
fn with_title(st:&Store,a:&Value,now:i64)->Value{
 let mut a=a.clone();
 if a["text"].as_str().is_none_or(|t|t.trim().is_empty()){
  let kept=st.dash_setting("event_title").ok().filter(|v|v["at_ms"].as_i64().is_some_and(|t|now-t<15*60_000)).and_then(|v|v["text"].as_str().map(str::to_owned));
  a["text"]=json!(kept.or_else(||a["person"].as_str().map(str::trim).filter(|p|!p.is_empty()).map(|p|format!("Impegno con {p}"))).unwrap_or_else(||"Impegno".into()));
 }
 a
}
pub(crate) fn event_problem(e:&anyhow::Error)->&'static str{match e.to_string().as_str(){"time missing"=>"no_time","time unreadable"=>"time_unreadable","time past"=>"time_past","invalid event title"=>"no_title",_=>"other"}}
/// The calendars to try: the one named and no other, else Ghost's own, else the last one that
/// took an appointment and then the rest. Not every iCloud list accepts appointments.
fn calendars_to_try(all:&[(String,String)],asked:&str,last:Option<&str>)->Vec<(String,String)>{
 let Some(first)=pick_calendar(all,asked,last)else{return vec![]};
 if first.1.to_lowercase()==asked.trim().to_lowercase()&&!asked.trim().is_empty(){return vec![first]}
 if is_own(&first.1){return vec![first]}
 std::iter::once(first.clone()).chain(all.iter().filter(|c|**c!=first).cloned()).collect()
}
/// "Dentista", Thursday at three, asked by the owner: it goes in the calendar at once, and
/// the answer says where and what it collides with. No page to open and no word to repeat.
pub(crate) async fn add_event(s:&Arc<App>,a:&Value,said:&str,lead:&str)->Result<String>{
 let tz=crate::companion::zone(&s.store);let mut why="";let a=&with_title(&s.store,a,now());
 let join=|text:&str|if lead.trim().is_empty(){text.to_owned()}else{format!("{}\n\n{text}",lead.trim().chars().take(800).collect::<String>())};
 let log=|code:&'static str|crate::ops_log::emit("calendar","event_add",code,1,0);
 if !crate::plugins::owner_may_book(&s.store){log("switched_off");return Ok(join(SWITCHED_OFF))}
 let Ok((title,from,to))=event_times(a,now(),tz).inspect_err(|e|{log(event_problem(e));why=event_problem(e);})else{
  // The answer may bring only the day and the hour: the title waits for it.
  if a["text"]!="Impegno"&&why!="no_title"{let _=s.store.dash_save("event_title",&json!({"text":a["text"],"at_ms":now()}));}
  return Ok(join(match why{"time_past"=>"Quell'ora è già passata, quindi non l'ho segnato: dimmi il giorno giusto.","no_title"=>"Con quel titolo non lo segno: è troppo lungo o sembra contenere un codice. Dimmene uno più breve.",_=>"Per segnarlo mi servono il giorno e l'ora."}))};
 let order=crate::calendar::writable(&s.calendar).await.map(|l|calendars_to_try(&l,named(a["calendar"].as_str().unwrap_or(""),said),s.store.dash_setting("event_calendar").ok().as_ref().and_then(Value::as_str))).unwrap_or_default();
 if order.is_empty(){log("no_calendar");return Ok(join("Non riesco ad aprire il calendario iCloud: controllalo nella pagina Plugin."))}
 let (x,y)=(from.with_timezone(&tz),to.with_timezone(&tz));
 let elsewhere=if named(a["calendar"].as_str().unwrap_or(""),said).is_empty()&&!is_own(&order[0].1){format!("\nNon vedo il calendario «{OWN_CALENDAR}» tra quelli scelti nella pagina Plugin: selezionalo lì e userò sempre quello.")}else{String::new()};
 // Read before writing, or the new appointment would collide with itself.
 let with=crate::calendar::titles_between(&crate::calendar::private_agenda(&s.calendar).await,&x.format("%Y-%m-%d %H:%M").to_string(),&y.format("%Y-%m-%d %H:%M").to_string());
 let place=a["place"].as_str().unwrap_or("").trim().chars().take(200).collect::<String>();
 for (alias,name) in order{
  let saved=s.store.save_record("meeting",None,json!({"title":title,"start":from.to_rfc3339(),"end":to.to_rfc3339(),"place":place,"state":"confirmed","calendar_alias":alias}))?;
  let id=saved["record_id"].as_str().context("meeting ID")?;
  let done=crate::calendar::book_for_owner(s,&s.store.record("meeting",id)?,&alias).await;
  match done.as_ref().map(|v|v["state"].as_str().unwrap_or("")){
   Ok("accepted")=>{
    let _=s.store.save_record("meeting",Some(id),json!({"external_event_id":done?["external_event_id"],"calendar_alias":alias,"calendar_provider":"icloud"}));
    let _=s.store.dash_save("event_calendar",&json!(alias));let _=s.store.dash_save("event_title",&Value::Null);
    return Ok(join(&format!("✓ Aggiunto al calendario{}: «{MARK} {title}», {}{}.{}{elsewhere}\nSe è sbagliato dimmi di spostarlo o di toglierlo.",if name.is_empty(){String::new()}else{format!(" «{name}»")},day_and_hours(x,y),if place.is_empty(){String::new()}else{format!(", {place}")},if with.is_empty(){String::new()}else{format!("\nAttenzione: in quell'ora hai già {with}.")})))
   }
   // Not in this calendar: the note goes back to being an idea and the next one is tried.
   Ok("failed")=>{let _=s.store.save_record("meeting",Some(id),json!({"state":"proposed"}));}
   Ok(_)=>{let _=s.store.save_record("meeting",Some(id),json!({"state":"proposed"}));return Ok(join("✗ Non so se il calendario l'ha salvato, quindi non riprovo: controlla prima lì."))}
   Err(e)=>{let _=s.store.save_record("meeting",Some(id),json!({"state":"proposed"}));log(if e.to_string()=="credentials missing"{"no_credentials"}else{"error"});return Ok(join("✗ Non sono riuscito ad aggiungerlo: iCloud non risponde o va ricollegato dalla pagina Plugin."))}
  }
 }
 Ok(join("✗ Nessuno dei calendari che hai scelto accetta nuovi impegni: nella pagina Plugin controlla quali calendari sono selezionati."))
}
/// Ghost's own idea, never the owner's request: shown with what it collides with, saved
/// in the calendar only after the owner writes "aggiungi".
pub(crate) async fn stage_event(s:&Arc<App>,self_chat:&str,a:&Value,lead:&str)->Result<String>{
 let join=|text:&str|if lead.trim().is_empty(){text.to_owned()}else{format!("{}\n\n{text}",lead.trim())};
 if !crate::plugins::may_book(&s.store){return Ok(join("Per aggiungere impegni mi serve il permesso: nella pagina Plugin apri Calendario e scegli «Aggiunge, sposta ed elimina impegni: Anche su mia proposta, dopo il tuo ok»."))}
 let Ok((title,from,to))=event_times(a,now(),crate::companion::zone(&s.store))else{return Ok(join("Per segnarlo mi servono il titolo, il giorno e l'ora."))};
 let Some((alias,name))=crate::calendar::writable(&s.calendar).await.ok().and_then(|l|pick_calendar(&l,a["calendar"].as_str().unwrap_or(""),s.store.dash_setting("event_calendar").ok().as_ref().and_then(Value::as_str)))else{return Ok(join("Non riesco ad aprire il calendario iCloud: controllalo nella pagina Plugin."))};
 let Ok(busy)=crate::calendar::availability(&s.calendar,from.to_utc(),to.to_utc()).await else{return Ok(join("Non riesco a controllare se in quell'ora sei libero, quindi non lo segno. Riprova tra poco."))};
 let taken=busy["busy"].as_array().is_some_and(|b|!b.is_empty());
 let tz=crate::companion::zone(&s.store);let (x,y)=(from.with_timezone(&tz),to.with_timezone(&tz));
 let place=a["place"].as_str().unwrap_or("").trim().chars().take(200).collect::<String>();
 let saved=s.store.save_record("meeting",None,json!({"title":title,"start":from.to_rfc3339(),"end":to.to_rfc3339(),"place":place,"state":"proposed","calendar_alias":alias,"overlap_shown":taken}))?;
 let clash=if taken{let with=crate::calendar::titles_between(&crate::calendar::private_agenda(&s.calendar).await,&x.format("%Y-%m-%d %H:%M").to_string(),&y.format("%Y-%m-%d %H:%M").to_string());if with.is_empty(){"\nAttenzione: in quell'ora risulti già occupato.".into()}else{format!("\nAttenzione: in quell'ora hai già {with}.")}}else{String::new()};
 let ask=format!("Aggiungo al calendario{}:\n«{title}», {}{}{clash}\nScrivi aggiungi per confermare, oppure dimmi cosa cambiare.",if name.is_empty(){String::new()}else{format!(" «{name}»")},day_and_hours(x,y),if place.is_empty(){String::new()}else{format!(", {place}")});
 let preview=if lead.trim().is_empty(){ask}else{format!("{}\n\n{ask}",lead.trim().chars().take(800).collect::<String>())};
 s.store.stage_self_event(self_chat,"event",&event_item(&saved),&preview)?;Ok(preview)
}
/// Move or delete one appointment of the calendar: shown as it is and as it would be,
/// done only after the owner writes "sposta" or "elimina".
pub(crate) async fn stage_change(s:&Arc<App>,self_chat:&str,a:&Value,lead:&str)->Result<String>{
 let join=|text:&str|if lead.trim().is_empty(){text.to_owned()}else{format!("{}\n\n{text}",lead.trim().chars().take(800).collect::<String>())};
 if !crate::plugins::owner_may_book(&s.store){return Ok(join(SWITCHED_OFF))}
 let e=match crate::calendar::find(&s.calendar,a["ref"].as_str().unwrap_or("")).await{Ok(e)=>e,Err(e)=>return Ok(join(match e.to_string().as_str(){
  "event repeats"=>"Questo impegno si ripete: per non toccare tutta la serie cambialo tu dal calendario.",
  "event has guests"=>"A questo impegno ci sono altri invitati e il calendario li avviserebbe: cambialo tu da lì.",
  "event unknown"|"event changed"=>"Non trovo quell'impegno nel calendario: dimmi il titolo e il giorno.",
  _=>"Non riesco ad aprire quell'impegno nel calendario: riprova tra poco."}))};
 let tz=crate::companion::zone(&s.store);
 let delete=a["type"]=="delete_event";
 let (from,to)=if delete{(e.from,e.to)}else{match new_time(a,&e,now(),tz){Ok(t)=>t,Err(_)=>return Ok(join("Per spostarlo mi servono il nuovo giorno e la nuova ora."))}};
 let old=span(e.from,e.to,e.all_day,tz);
 let ask=if delete{format!("Elimino dal calendario:\n«{}», {old}\nScrivi elimina per confermare.",e.title)}else{
  let Ok(busy)=crate::calendar::availability(&s.calendar,from,to).await else{return Ok(join("Non riesco a controllare se in quell'ora sei libero, quindi non lo sposto. Riprova tra poco."))};
  let (x,y)=(from.with_timezone(&tz),to.with_timezone(&tz));
  // The appointment itself may be what makes that time busy.
  let clash=if e.all_day||busy["busy"].as_array().is_none_or(|b|b.is_empty()){String::new()}else{
   let mut week=crate::calendar::week_from(&s.calendar,&x.format("%Y-%m-%d").to_string(),tz).await.unwrap_or_default();
   if let Some(l)=week["events"].as_array_mut(){l.retain(|v|v["id"]!=a["ref"]);}
   let with=crate::calendar::titles_between(&week,&x.format("%Y-%m-%d %H:%M").to_string(),&y.format("%Y-%m-%d %H:%M").to_string());
   if !with.is_empty(){format!("\nAttenzione: in quell'ora hai già {with}.")}else if from<e.to&&to>e.from{String::new()}else{"\nAttenzione: in quell'ora risulti già occupato.".into()}};
  format!("Sposto «{}»\nda {old}\na {}{clash}\nScrivi sposta per confermare, oppure dimmi cosa cambiare.",e.title,span(from,to,e.all_day,tz))};
 let kind=if delete{"delete"}else{"move"};
 let mut plan=json!({"kind":kind,"url":e.url,"etag":e.etag,"title":e.title,"from":from.to_rfc3339(),"to":to.to_rfc3339(),"at":now()});
 plan["id"]=json!(crate::store::fingerprint("event_change",&plan));
 let preview=join(&ask);
 s.store.dash_save("event_change",&plan)?;s.store.drop_self_preview(self_chat,"forget")?;
 s.store.stage_self_event(self_chat,"change",&change_item(&plan),&preview)?;Ok(preview)
}
fn change_item(plan:&Value)->String{format!("{}:{}",plan["kind"].as_str().unwrap_or(""),plan["id"].as_str().unwrap_or(""))}
fn waits_for(st:&Store,self_chat:&str,kind:&str)->Result<bool>{Ok(st.pending_self_event(self_chat,"change")?.is_some_and(|i|i.split(':').next()==Some(kind)))}
/// As long as before unless the owner says how long; a whole day moves by whole days.
fn new_time(a:&Value,e:&crate::calendar::Kept,now:i64,tz:chrono_tz::Tz)->Result<(chrono::DateTime<chrono::Utc>,chrono::DateTime<chrono::Utc>)>{
 use chrono::TimeZone;
 let at=crate::companion::read_time(a["at"].as_str().unwrap_or(""),tz).context("time unreadable")?;
 if e.all_day{
  let rome=chrono_tz::Europe::Rome;let day=|t:chrono::DateTime<chrono::Utc>|t.with_timezone(&rome).date_naive();
  let midnight=|d:chrono::NaiveDate|rome.from_local_datetime(&d.and_hms_opt(0,0,0).unwrap()).earliest().map(|t|t.to_utc()).context("ambiguous time");
  let first=at.date_naive();ensure!(first>=day(chrono::DateTime::from_timestamp_millis(now).context("time")?),"invalid event day");
  return Ok((midnight(first)?,midnight(first+(day(e.to)-day(e.from)))?))
 }
 let from=crate::companion::future_time(a["at"].as_str().unwrap_or(""),now,tz)?.to_utc();
 let long=match a["hours"].as_f64().filter(|h|*h>0.0){Some(h)=>{ensure!(h<=24.0*14.0,"invalid event length");chrono::Duration::minutes((h*60.0).round().max(5.0) as i64)},None=>e.to-e.from};
 Ok((from,from+long))
}
fn span(from:chrono::DateTime<chrono::Utc>,to:chrono::DateTime<chrono::Utc>,all_day:bool,tz:chrono_tz::Tz)->String{
 use crate::companion::weekday;
 if all_day{
  let day=|t:chrono::DateTime<chrono::Utc>|t.with_timezone(&chrono_tz::Europe::Rome).date_naive();let (a,b)=(day(from),day(to)-chrono::Duration::days(1));
  return if b<=a{format!("{} {}, tutto il giorno",weekday(a),a.format("%d/%m/%Y"))}else{format!("{} {} fino a {} {}",weekday(a),a.format("%d/%m/%Y"),weekday(b),b.format("%d/%m/%Y"))}
 }
 let (x,y)=(from.with_timezone(&tz),to.with_timezone(&tz));
 format!("{} {}{}",weekday(x.date_naive()),x.format("%d/%m/%Y dalle %H:%M"),if x.date_naive()==y.date_naive(){format!(" alle {}",y.format("%H:%M"))}else{format!(" al {}",y.format("%d/%m alle %H:%M"))})
}
async fn confirm_change(s:&Arc<App>,j:&SelfJob)->Result<Option<String>>{
 let Some(item)=s.store.pending_self_event(&j.chat,"change")?else{return Ok(None)};
 ensure!(!s.store.pause()?,"self chat paused");
 let plan=s.store.dash_setting("event_change")?;
 if change_item(&plan)!=item||!s.store.take_self_event(&j.chat,"change",&item,j.timestamp_ms)?{return Ok(Some("Non ho cambiato nulla: chiedimelo di nuovo.".into()))}
 let title=plan["title"].as_str().unwrap_or("").trim_end_matches('.');let delete=plan["kind"]=="delete";
 let done=crate::calendar::change(s,&plan).await;
 Ok(Some(match done.as_ref().map_err(|e|e.to_string()){
  Ok(&"accepted")=>{
   // An appointment Ghost had added is also in the archive.
   if let Some(id)=plan["url"].as_str().and_then(|u|u.rsplit('/').next()).and_then(|f|f.strip_suffix(".ics")).filter(|id|s.store.record("meeting",id).is_ok()){let _=s.store.save_record("meeting",Some(id),if delete{json!({"state":"cancelled"})}else{json!({"start":plan["from"],"end":plan["to"]})});}
   if delete{format!("Eliminato dal calendario: {title}.")}else{format!("Spostato: {title}.")}},
  Ok(&"changed")=>CHANGED_EVENT.into(),Err(e) if e=="event changed"=>CHANGED_EVENT.into(),
  Ok(&"failed")=>"Questo calendario non accetta modifiche: cambialo tu da lì.".into(),
  Ok(_)=>"Non so se il calendario ha registrato la modifica, quindi non riprovo: controlla prima lì.".into(),
  Err(_)=>"Non sono riuscito a cambiarlo: controlla il calendario nella pagina Plugin.".into()
 }))
}
const CHANGED_EVENT:&str="Nel frattempo l'impegno è cambiato nel calendario, quindi non l'ho toccato. Se lo vuoi ancora, chiedimelo di nuovo.";
fn event_item(r:&Value)->String{format!("{}:{}",r["record_id"].as_str().unwrap_or(""),r["updated_ms"])}
/// Title, start and end. An hour long when the owner does not say.
pub(crate) fn event_times(a:&Value,now:i64,tz:chrono_tz::Tz)->Result<(String,chrono::DateTime<chrono::FixedOffset>,chrono::DateTime<chrono::FixedOffset>)>{
 let title=a["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
 ensure!(!title.is_empty()&&title.len()<=200&&!crate::memory_backfill::credential_hint(&title),"invalid event title");
 let from=crate::companion::future_time(a["at"].as_str().unwrap_or(""),now,tz)?;
 let hours=a["hours"].as_f64().filter(|h|*h>0.0).unwrap_or(1.0);ensure!(hours<=24.0*14.0,"invalid event length");
 Ok((title,from,from+chrono::Duration::minutes((hours*60.0).round().max(5.0) as i64)))
}
/// The one the owner named, else Ghost's own, else the last one used, else the first.
fn pick_calendar(all:&[(String,String)],asked:&str,last:Option<&str>)->Option<(String,String)>{
 let asked=asked.trim().to_lowercase();
 all.iter().find(|(_,n)|!asked.is_empty()&&n.to_lowercase()==asked).or_else(||all.iter().find(|(_,n)|is_own(n))).or_else(||all.iter().find(|(a,_)|Some(a.as_str())==last)).or_else(||all.first()).cloned()
}
async fn confirm_event(s:&Arc<App>,j:&SelfJob)->Result<Option<String>>{
 let Some(item)=s.store.pending_self_event(&j.chat,"event")?else{return Ok(None)};
 ensure!(!s.store.pause()?,"self chat paused");
 let (id,_)=item.split_once(':').context("event item")?;
 let r=s.store.record("meeting",id)?;
 if event_item(&r)!=item||!s.store.take_self_event(&j.chat,"event",&item,j.timestamp_ms)?{return Ok(Some("Non ho aggiunto nulla: chiedimelo di nuovo.".into()))}
 let d=&r["data"];
 s.store.save_record("meeting",Some(id),json!({"state":"confirmed"}))?;
 let done=crate::workspace::invoke(s.clone(),"copilot_save",json!({"kind":"meeting","record_id":id,"data":{"calendar_booking":{"confirmed_by_user":true,"calendar_alias":d["calendar_alias"],"request_id":format!("event-{id}"),"overlap_shown":d["overlap_shown"]}}})).await;
 // Not in the calendar: it goes back to being only an idea.
 if !matches!(done.as_ref().map(|v|v["state"].as_str().unwrap_or("")),Ok(x) if x!="failed"){let _=s.store.save_record("meeting",Some(id),json!({"state":"proposed"}));}
 Ok(Some(match done.as_ref().map(|v|v["state"].as_str().unwrap_or("")){
  Ok("accepted")=>{let _=s.store.dash_save("event_calendar",&d["calendar_alias"]);format!("Aggiunto al calendario: {}.",d["title"].as_str().unwrap_or("").trim_end_matches('.'))},
  Ok("failed")=>"Questo calendario non accetta nuovi impegni: dimmi in quale altro metterlo.".into(),
  Ok(_)=>"Non so se il calendario l'ha salvato, quindi non riprovo: controlla prima lì.".into(),
  Err(e) if e.to_string()=="calendar busy"=>"Nel frattempo quell'ora si è riempita, quindi non l'ho aggiunto. Se lo vuoi lo stesso, chiedimelo di nuovo.".into(),
  Err(_)=>"Non sono riuscito ad aggiungerlo: controlla il calendario nella pagina Plugin.".into()
 }))
}
/// The words that need no model. None: the message is ordinary language.
async fn exact_word(s:&Arc<App>,j:&SelfJob,text:&str)->Result<Option<String>>{
 if j.group.is_some()&&matches!(crate::command_engine::word(text),Some(Word::Send|Word::Delete|Word::Add|Word::Move|Word::Confirm)){return Ok(Some("Le conferme valgono solo qui, non dai gruppi: scrivimi in questa chat «invia», «aggiungi», «sposta», «elimina» o «conferma».".into()))}
 Ok(Some(match crate::command_engine::word(text){
  Some(Word::Send)=>confirm_draft(s,j).await?,
  Some(Word::Delete) if waits_for(&s.store,&j.chat,"delete")?=>return confirm_change(s,j).await,
  Some(Word::Move) if waits_for(&s.store,&j.chat,"move")?=>return confirm_change(s,j).await,
  Some(Word::Move)=>return Ok(None),
  Some(Word::Delete)=>{
   let Some(id)=s.store.pending_self_forget(&j.chat)?else{return Ok(None)};
   ensure!(!s.store.pause()?,"self chat paused");
   let Some((kind,revision))=s.store.take_self_forget(&j.chat,&id,j.timestamp_ms)?else{return Ok(Some("Non ho eliminato nulla: chiedimelo di nuovo.".into()))};
   ensure!(s.store.forget_record_checked(&kind,&id,Some(&revision))?["deleted"]==true,"memory not deleted");"Ricordo eliminato.".into()
  },
  Some(Word::Add)=>return confirm_event(s,j).await,
  Some(Word::Confirm)=>return crate::actions::confirm(s,j).await,
  // Pause stops every message, this chat included: the notice goes to the phone.
  Some(Word::Pause)=>{s.store.set_pause(true)?;s.store.clear_self_focus(&j.chat,None)?;let _=s.store.companion_notice("Sono in pausa. Scrivimi «riprendi» per farmi ripartire.");"Sono in pausa.".into()},
  Some(Word::Resume)=>if s.store.pause()?{s.store.set_pause(false)?;"Eccomi, riprendo. Rispondo solo nelle chat dove mi avevi già autorizzato.".into()}else{"Sono già attivo. Se vuoi che riprenda con una persona, scrivimi «riprendi con» e il nome.".into()},
  None=>return Ok(None)
 }))
}
/// Who reads an answer.
enum Reply{Owner(String),Group(String)}
/// None: the owner wants Ghost only when called, and this message does not call it.
async fn respond(s:&Arc<App>,j:&SelfJob,only_when_called:bool)->Result<Option<Reply>>{
 use crate::command_engine::{called,only_called,plain};
 let mut attachment=None;let mut text=j.text.clone();
 if !j.media_kind.is_empty(){
  ensure!(!s.store.pause()?&&owner_chat(&s.client,&j.chat),"self chat unavailable");
  let evidence=crate::documents::attachment_evidence(s,&json!({"chat_jid":j.origin(),"message_id":j.id}),None).await;
  if j.media_kind=="audio"{
   let heard=evidence.and_then(|e|Ok(e["interpretation"].as_str().context("self attachment unavailable")?.to_owned()));
   if only_when_called&&!heard.as_ref().is_ok_and(|t|called(t)){return Ok(None)}
   text=spoken_text(&heard?)?;
  }else{attachment=Some(evidence?["interpretation"].as_str().context("self attachment unavailable")?.to_owned());}
 }
 if attachment.is_none(){if let Some(done)=exact_word(s,j,&text).await?{return Ok(Some(Reply::Owner(done)))}}
 let public=j.group.is_some()&&!crate::command_engine::in_private(&text);
 let ask=if only_called(&text)&&attachment.is_some(){"Guarda questo allegato: dimmi in breve cosa contiene e cosa mi conviene farne."}else if only_called(&text)&&j.quoted.is_some(){"Guarda il messaggio a cui sto rispondendo: dimmi in breve cosa contiene e cosa mi conviene farne."}else if only_called(&text)&&public{"Guarda gli ultimi messaggi di questo gruppo: riassumi in breve di cosa si parla."}else if only_called(&text)&&j.group.is_some(){"Guarda gli ultimi messaggi di questo gruppo: dimmi in breve di cosa si parla e se serve qualcosa da me."}else{plain(&text)};
 if public{match crate::companion::answer_group(s,j,ask,attachment.as_deref()).await{
  // It takes something that is not for the group: the owner gets it here, unless the order was to answer there.
  Err(e) if e.to_string()=="nothing_for_the_group"&&!crate::command_engine::aloud(&text)=>{}
  answer=>return answer.map(|x|Some(Reply::Group(x)))
 }}
 crate::companion::answer(s,j,ask,attachment.as_deref()).await.map(|x|Some(Reply::Owner(x)))
}
/// With "only when called" on, a written "invia" or "elimina" still answers what Ghost has just shown.
fn addressed(st:&Store,j:&SelfJob)->Result<bool>{
 if crate::command_engine::called(&j.text)||j.media_kind=="audio"{return Ok(true)}
 if !j.media_kind.is_empty(){return Ok(false)}
 Ok(match crate::command_engine::word(&j.text){
  Some(Word::Send)=>st.self_focus(&j.chat)?.is_some_and(|f|f["draft_id"].as_str().is_some_and(|d|!d.is_empty()))||!st.side_drafts(&j.chat)?.is_empty(),
  Some(Word::Delete)=>st.pending_self_forget(&j.chat)?.is_some()||waits_for(st,&j.chat,"delete")?,
  Some(Word::Move)=>waits_for(st,&j.chat,"move")?,
  Some(Word::Add)=>st.pending_self_event(&j.chat,"event")?.is_some(),
  Some(Word::Confirm)=>st.pending_self_event(&j.chat,"app")?.is_some(),
  _=>false
 })
}
fn failure(reason:&str)->&'static str{match reason{
 "provider_auth"|"provider_configuration"=>"Non riesco a usare l'AI: controlla la chiave nella pagina Plugin.",
 "provider_rate_limit"|"provider_unavailable"|"provider_timeout"|"provider_transport"=>"L'AI non risponde in questo momento. Riprova tra poco.",
 "provider_budget"|"monetary_budget_exhausted"=>"Il budget AI che hai impostato è esaurito.",
 "nothing_for_the_group"=>"Nel gruppo non ho scritto nulla: dai soli messaggi del gruppo non so rispondere. Se me lo chiedi qui posso usare anche il resto.",
 "credential_like_input"=>"Qui dentro sembra esserci una password o un codice: non lo mando al modello.",
 "typed confirmation required"=>"Per inviare, aggiungere o eliminare serve la parola scritta, non un vocale.",
 "unintelligible voice note"=>"Non ho capito il vocale. Me lo ripeti o me lo scrivi?",
 _=>"Non ci sono riuscito. Riprova con altre parole."
}}
/// The answer for the group. Returns what to tell the owner when it did not go.
async fn say_in_group(s:&Arc<App>,j:&SelfJob,reply:&str)->Option<&'static str>{
 match crate::group::say(s,j.origin(),&j.id,reply,j.media_kind.is_empty()).await{Ok(true)=>None,Ok(false)=>Some("Non so se la mia risposta è arrivata nel gruppo: controlla lì prima di richiedermela."),Err(_)=>Some("Non sono riuscito a scrivere nel gruppo.")}
}
pub async fn run_self(s:Arc<App>,mut rx:tokio::sync::mpsc::Receiver<SelfJob>){
 while let Some(mut j)=rx.recv().await{
  if j.group.is_none()&&!owner_chat(&s.client,&j.chat)||j.timestamp_ms<now()-crate::live_queue::FRESH_MS||j.timestamp_ms>now()+5000||!s.writes||!s.connected.load(Ordering::Acquire){continue}
  // Only process a real, already materialized owner message in the exact self chat or group.
  let mut found=false;for _ in 0..20{if let Ok(v)=s.store.context(&j.id,Some(j.origin()),0,0){let m=&v["message"];let media_ok=if j.media_kind.is_empty(){m["media_type"]==""&&j.media_marker.is_none()}else{let actual=m["media_type"].as_str().unwrap_or("");let kind_ok=actual==j.media_kind||(j.media_kind=="audio"&&matches!(actual,"voice"|"ptt"));kind_ok&&j.media_marker.as_ref().is_some_and(|marker|s.store.descriptor(j.origin(),&j.id).is_ok_and(|d|d.self_marker()==*marker))};if m["is_from_me"]==true&&m["content"]==j.text&&media_ok{found=true;break}}tokio::time::sleep(std::time::Duration::from_millis(100)).await;}
  // In a group the message is here only because it calls Ghost by name.
  let only_when_called=j.group.is_none()&&settings(&s.store)["only_when_called"]==true;
  if !found||only_when_called&&!addressed(&s.store,&j).unwrap_or(false)||!s.store.claim_self(&j).unwrap_or(false){continue}
  if j.group.is_some(){let Some(own)=crate::companion::own_chat(&s)else{continue};j.chat=own;}else{let _=s.store.dash_save("companion_chat",&json!(j.chat));}
  let answer=respond(&s,&j,only_when_called).await;
  let(reply,shared)=match answer{Ok(Some(Reply::Owner(x)))=>(x,false),Ok(Some(Reply::Group(x)))=>(x,true),Ok(None)=>continue,Err(e)=>(failure(&e.to_string()).into(),false)};
  if !owner_chat(&s.client,&j.chat){continue}
  // A global pause blocks all outbound messages, including the acknowledgment.
  // Persist the word and expose the state in the dashboard. "riprendi" remains
  // receivable while paused, but no other outbound gate is bypassed.
  if s.store.pause().unwrap_or(true){continue}
  if j.group.is_some(){
   // The answer does not appear where the owner wrote, so the phone gets a notice as well.
   let text=if shared{match say_in_group(&s,&j,&reply).await{Some(problem)=>problem.to_owned(),None=>continue}}else{reply};
   let _=crate::companion::say(&s,&j.chat,&text,&[]).await;continue
  }
  let id=crate::store::fingerprint("self_response",&json!({"chat":j.chat,"id":j.id}));
  let mut text=String::from(crate::command_engine::PREFIX);for ch in reply.chars(){if text.len()+ch.len_utf8()>4800{break}text.push(ch)}
  if let Ok(result)=crate::send(axum::extract::State(s.clone()),axum::Json(crate::Send{request_id:id,recipient:j.chat.clone(),text:text.clone(),mentioned_jids:None,quoted_message_id:None})).await{if result.0["state"]=="accepted"{let _=s.store.self_preview_accepted(&j.chat,&text);}}
 }
}
#[cfg(test)]mod tests{use super::*;
#[test]fn a_repeating_reminder_notifies_each_time_and_can_be_edited(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();let tz=chrono_tz::Europe::Rome;
let first=chrono::Utc::now()-chrono::Duration::minutes(1);let (repeat,at)=crate::proactive::repeating("FREQ=DAILY",first.fixed_offset(),tz).unwrap();
let r=s.save_record("work",None,json!({"title":"Pillola","owner":"me","state":"open","remind_at":at.to_rfc3339(),"repeat":repeat})).unwrap();let id=r["record_id"].as_str().unwrap();
assert_eq!(s.reminder_tick().unwrap(),1);s.next_reminders().unwrap();assert_eq!(s.reminder_tick().unwrap(),0);
let next=|s:&Store|chrono::DateTime::parse_from_rfc3339(s.record("work",id).unwrap()["data"]["remind_at"].as_str().unwrap()).unwrap();
assert!(next(&s)>chrono::Utc::now()&&next(&s)<=chrono::Utc::now()+chrono::Duration::hours(25));
let same=next(&s).to_utc().format("%Y-%m-%dT%H:%M:00.000Z").to_string();
let v=save_work(&s,&json!({"record_id":id,"changes":{"title":"Pillola blu","due_at":null,"remind_at":same}})).unwrap();assert_eq!((v["data"]["title"].as_str(),v["data"]["repeat"]["from"].clone()),(Some("Pillola blu"),r["data"]["repeat"]["from"].clone()));
let v=save_work(&s,&json!({"record_id":id,"changes":{"remind_at":"2099-01-01T07:30:00Z"}})).unwrap();assert_eq!(v["data"]["repeat"]["from"],"2099-01-01T08:30:00");
assert!(save_work(&s,&json!({"record_id":id,"changes":{"remind_at":null}})).unwrap()["data"]["repeat"].is_null());}
#[test]fn a_moved_event_keeps_its_length_and_elimina_means_the_last_thing_shown(){
let e=|from:&str,to:&str,all_day:bool|crate::calendar::Kept::sample(from,to,all_day);let n=chrono::DateTime::parse_from_rfc3339("2027-01-01T00:00:00Z").unwrap().timestamp_millis();
let (a,b)=new_time(&json!({"at":"2027-01-09T16:00:00+01:00"}),&e("2027-01-08T14:00:00Z","2027-01-08T15:30:00Z",false),n,chrono_tz::Europe::Rome).unwrap();assert_eq!(span(a,b,false,chrono_tz::Europe::Rome),"sabato 09/01/2027 dalle 16:00 alle 17:30");
let (a,b)=new_time(&json!({"at":"2027-03-28T10:00:00+02:00"}),&e("2027-01-07T23:00:00Z","2027-01-08T23:00:00Z",true),n,chrono_tz::Europe::Rome).unwrap();assert_eq!(span(a,b,true,chrono_tz::Europe::Rome),"domenica 28/03/2027, tutto il giorno");
assert!(new_time(&json!({"at":"2020-01-09T16:00:00+01:00"}),&e("2027-01-08T14:00:00Z","2027-01-08T15:30:00Z",false),n,chrono_tz::Europe::Rome).is_err());
let s=Store::open(std::path::Path::new(":memory:")).unwrap();let r=s.save_record("memory",None,json!({"text":"Preferisce il treno"})).unwrap();let me="123@lid";
s.stage_self_event(me,"change","delete:1","anteprima").unwrap();assert!(waits_for(&s,me,"delete").unwrap()&&!waits_for(&s,me,"move").unwrap());
stage_forget(&s,me,r["record_id"].as_str().unwrap(),"").unwrap();assert!(!waits_for(&s,me,"delete").unwrap()&&s.pending_self_forget(me).unwrap().is_some());
s.drop_self_preview(me,"forget").unwrap();assert!(s.pending_self_forget(me).unwrap().is_none());}
#[test]fn reminders_emit_once(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();let at=(chrono::Utc::now()-chrono::Duration::minutes(1)).to_rfc3339();s.save_record("work",None,json!({"title":"fixture reminder","owner":"me","state":"open","remind_at":at})).unwrap();assert_eq!(s.reminder_tick().unwrap(),1);assert_eq!(s.reminder_tick().unwrap(),0);s.companion_notice("Luca aspetta una risposta").unwrap();assert_eq!(s.records("notification",None,None,100).unwrap().len(),2);}
#[test]fn configuration_is_explicit(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();assert!(configure(&s,&json!({"reminders_enabled":true})).is_err());assert!(configure(&s,&json!({"confirmed_by_user":true,"digest_hour":25})).is_err());assert_eq!(configure(&s,&json!({"confirmed_by_user":true,"digest_hour":9})).unwrap()["settings"]["digest_hour"],9);}
}

#[cfg(test)]mod work_tests{
    use super::*;
    #[test]fn owner_work_can_be_created_edited_and_closed(){
        let st=Store::open(std::path::Path::new(":memory:")).unwrap();
        let r=save_work(&st,&json!({"changes":{"title":"fixture task"}})).unwrap();
        assert_eq!(r["data"]["owner"],"me");assert_eq!(r["data"]["state"],"open");
        let id=r["record_id"].as_str().unwrap();
        let r=save_work(&st,&json!({"record_id":id,"changes":{"title":"revised task","state":"done"}})).unwrap();
        assert_eq!(r["data"]["state"],"done");
        assert_eq!(st.records("work",None,None,100).unwrap().len(),1);
        assert!(save_work(&st,&json!({"record_id":id,"changes":{"owner":"them"}})).is_err());
    }
}

#[cfg(test)]mod self_media_tests{use super::*;#[test]fn audio_never_confirms(){for x in ["invia"," Invia. ","Ghost, elimina","Bea, elimina","aggiungi","[UNINTELLIGIBLE]",""]{assert!(spoken_text(x).is_err());}assert_eq!(spoken_text("Dille che arrivo domani").unwrap(),"Dille che arrivo domani");}
fn typed(text:&str)->SelfJob{SelfJob{chat:"123@lid".into(),group:None,id:"a".into(),text:text.into(),media_kind:"".into(),media_marker:None,quoted:None,timestamp_ms:now()+1000}}
#[test]fn when_called_only_the_name_or_a_pending_confirmation_counts(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();assert_eq!(settings(&s)["only_when_called"],false);assert_eq!(configure(&s,&json!({"confirmed_by_user":true,"only_when_called":true})).unwrap()["settings"]["only_when_called"],true);
for x in ["chi mi aspetta?","invia","elimina","fermati"]{assert!(!addressed(&s,&typed(x)).unwrap(),"{x}");}for x in ["Ghost chi mi aspetta?","ciao @Ghost","/ghost fermati","Bea chi mi aspetta?","ciao @Bea","/bea fermati"]{assert!(addressed(&s,&typed(x)).unwrap(),"{x}");}
s.set_self_focus("123@lid","456@lid").unwrap();assert!(!addressed(&s,&typed("invia")).unwrap());s.stage_self_draft("123@lid","456@lid","draft-a","fp","anteprima").unwrap();assert!(addressed(&s,&typed("Invia!")).unwrap());assert!(!addressed(&s,&typed("ok")).unwrap());}
#[test]fn an_event_is_added_only_after_it_was_shown_as_it_is(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();
let r=s.save_record("meeting",None,json!({"title":"Dentista","start":"2099-01-08T15:00:00+01:00","end":"2099-01-08T16:00:00+01:00","state":"proposed"})).unwrap();let item=event_item(&r);
assert!(!addressed(&s,&typed("aggiungi")).unwrap());s.stage_self_event("123@lid","event",&item,"anteprima").unwrap();assert!(addressed(&s,&typed("aggiungi")).unwrap());
assert!(!s.take_self_event("123@lid","event",&item,now()+1000).unwrap());s.self_preview_accepted("123@lid","Ghost — anteprima").unwrap();
assert!(!s.take_self_event("123@lid","event","altro:1",now()+1000).unwrap()&&!s.take_self_event("123@lid","event",&item,now()-1000).unwrap());
assert!(s.take_self_event("123@lid","event",&item,now()+1000).unwrap()&&s.pending_self_event("123@lid","event").unwrap().is_none());}
#[test]fn an_event_needs_a_title_and_a_future_time(){let t=now();let at=chrono::DateTime::from_timestamp_millis(t+86_400_000).unwrap().to_rfc3339();
let (title,a,b)=event_times(&json!({"text":" Dentista ","at":at}),t,chrono_tz::Europe::Rome).unwrap();assert_eq!((title.as_str(),(b-a).num_minutes()),("Dentista",60));
assert_eq!(event_times(&json!({"text":"Corso","at":at,"hours":1.5}),t,chrono_tz::Europe::Rome).map(|(_,a,b)|(b-a).num_minutes()).unwrap(),90);
for bad in [json!({"text":"","at":at}),json!({"text":"Dentista","at":"giovedì"}),json!({"text":"Dentista","at":"2020-01-01T10:00:00+01:00"}),json!({"text":"Dentista","at":at,"hours":9999})]{assert!(event_times(&bad,t,chrono_tz::Europe::Rome).is_err(),"{bad}");}}
#[test]fn what_the_owner_typed_fills_what_the_model_left_out(){let tz=chrono_tz::Europe::Rome;let at=chrono::DateTime::parse_from_rfc3339("2026-12-30T07:39:00+01:00").unwrap().timestamp_millis();
let got=|a:Value,said:&str|event_times(&event_fields(&a,said,"",at,tz),at,tz).map(|(t,x,_)|(t,x.to_rfc3339())).map_err(|e|event_problem(&e));
let ten=Ok(("Alcol".to_owned(),"2026-12-30T10:00:00+01:00".to_owned()));
assert_eq!(got(json!({"text":"Alcol","at":"2026-12-30T10:00:00"}),"Alcol, oggi, 10"),ten);
assert_eq!(got(json!({"title":"Alcol","start":"2026-12-30 10:00"}),"Aggiungi"),ten);
assert_eq!(got(json!({"text":"Alcol"}),"AGGIUNGI L’EVENTO ALCOL ALLE 10 DI OGGI"),ten);
assert_eq!(got(json!({"text":"Alcol"}),"Aggiungi"),Err("no_time"));assert_eq!(got(json!({"at":"2026-12-30T10:00:00"}),"Aggiungi"),Err("no_title"));assert_eq!(got(json!({"text":"Alcol","at":"2026-12-30T06:00:00"}),"oggi alle 6"),Err("time_past"));}
#[test]fn an_event_keeps_its_title_however_it_comes_back(){let tz=chrono_tz::Europe::Rome;let at=chrono::DateTime::parse_from_rfc3339("2026-12-30T09:03:00+01:00").unwrap().timestamp_millis();
for (a,say) in [(json!({"type":"event","event":{"title":"Alcol","start":"2026-12-30T10:00:00+01:00"}}),""),(json!({"type":"event","text":"","at":"","titolo":"Alcol","date":"2026-12-30","time":"10:00"}),""),(json!({"type":"event","text":"","at":"2026-12-30T10:00"}),"Ok, «Alcol» alle 10 da Angelica, un'ora."),(json!({"type":"event","event":"Alcol","params":{"when":"2026-12-30 10:00"}}),"")]{
let e=event_fields(&a,"Segna in calendario quello che avevamo detto con Angelica",say,at,tz);let (t,x,_)=event_times(&e,at,tz).unwrap();assert_eq!((t.as_str(),x.to_rfc3339().as_str()),("Alcol","2026-12-30T10:00:00+01:00"),"{a}");}
let s=Store::open(std::path::Path::new(":memory:")).unwrap();let named=|a:Value|with_title(&s,&a,at)["text"].as_str().unwrap().to_owned();
assert_eq!(named(json!({"person":"Angelica"})),"Impegno con Angelica");assert_eq!(named(json!({})),"Impegno");
s.dash_save("event_title",&json!({"text":"Alcol","at_ms":at-60_000})).unwrap();assert_eq!(named(json!({"person":"Angelica"})),"Alcol");assert_eq!(named(json!({"text":"Cena"})),"Cena");}
#[test]fn ghost_writes_in_its_own_calendar_unless_the_owner_names_another(){let l=[("a".to_owned(),"Casa".to_owned()),("b".to_owned(),"impegni".to_owned()),("c".to_owned(),"Scuola".to_owned())];
let to=|asked:&str,said:&str|calendars_to_try(&l,named(asked,said),Some("a")).into_iter().map(|c|c.1).collect::<Vec<_>>();
assert_eq!(to("","segna dentista domani alle 10"),["impegni"]);assert_eq!(to("Scuola","segna verifica domani alle 10"),["impegni"]);assert_eq!(to("Scuola","segna verifica nel calendario scuola"),["Scuola"]);}
#[test]fn a_calendar_that_refuses_gives_way_to_the_next_unless_it_was_named(){let l=[("cal_a".to_owned(),"Promemoria".to_owned()),("cal_b".to_owned(),"Casa".to_owned()),("cal_c".to_owned(),"Scuola".to_owned())];
let names=|asked:&str,last:Option<&str>|calendars_to_try(&l,asked,last).into_iter().map(|c|c.1).collect::<Vec<_>>();
assert_eq!(names("",None),["Promemoria","Casa","Scuola"]);assert_eq!(names("",Some("cal_b")),["Casa","Promemoria","Scuola"]);assert_eq!(names(" scuola ",Some("cal_b")),["Scuola"]);assert!(calendars_to_try(&[],"",None).is_empty());}
#[test]fn the_calendar_is_the_one_named_or_the_last_used(){let l=[("cal_a".to_owned(),"Casa".to_owned()),("cal_b".to_owned(),"Scuola".to_owned())];let p=|asked:&str,last:Option<&str>|pick_calendar(&l,asked,last).unwrap().1;
assert_eq!([p("scuola",None),p("",Some("cal_b")),p("Lavoro",None),p("casa",Some("cal_b"))],["Scuola","Scuola","Casa","Casa"]);assert!(pick_calendar(&[],"casa",None).is_none());}
#[test]fn a_memory_goes_only_after_the_shown_text_is_confirmed(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();let r=s.save_record("memory",None,json!({"text":"Preferisce il treno","confirmed_by_user":true,"shareable":false,"origin":"owner_chat","subject":"owner"})).unwrap();let id=r["record_id"].as_str().unwrap();
let shown=stage_forget(&s,"123@lid",id,"Eccolo.").unwrap();assert!(shown.starts_with("Eccolo.")&&shown.contains("Preferisce il treno"));assert!(addressed(&s,&typed("elimina")).unwrap());assert!(s.take_self_forget("123@lid",id,now()+1000).unwrap().is_none());
s.self_preview_accepted("123@lid",&format!("{}{shown}",crate::command_engine::PREFIX)).unwrap();let (kind,revision)=s.take_self_forget("123@lid",id,now()+1000).unwrap().unwrap();assert_eq!(s.forget_record_checked(&kind,id,Some(&revision)).unwrap()["deleted"],true);assert!(stage_forget(&s,"123@lid","missing-memory-id","").is_err());}
#[test]fn defaults_apply_until_the_owner_changes_them(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();assert_eq!(settings(&s)["proactive"],true);configure(&s,&json!({"confirmed_by_user":true,"proactive":false,"digest_hour":null})).unwrap();let v=settings(&s);assert_eq!(v["proactive"],false);assert!(v["digest_hour"].is_null());assert_eq!(v["quiet_from"],23);}}
