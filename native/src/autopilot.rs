//! Explicitly opted-in autopilot. Live exact-chat input only; never processes offline history.
use crate::{App,store::Store};
use anyhow::{Result,Context,ensure};
use serde_json::{Value,json};
use diesel::{RunQueryDsl,sql_query,QueryableByName,Connection};
use diesel::sql_types::{Text,Integer,BigInt};
use std::{sync::{Arc,atomic::{Ordering,AtomicBool,AtomicU64}},time::Duration};
#[derive(Clone,Debug)]pub struct Job{pub chat:String,pub id:String,pub timestamp_ms:i64}
pub fn enabled()->bool{crate::config::allowed("V12_ENABLE_AUTOPILOT")&&crate::config::ai()}
fn now()->i64{chrono::Utc::now().timestamp_millis()}
static RUNNING:AtomicBool=AtomicBool::new(false);
static RECEIVED:AtomicU64=AtomicU64::new(0);
static COMPLETED:AtomicU64=AtomicU64::new(0);
static DROPPED:AtomicU64=AtomicU64::new(0);
static LIVE_READY:AtomicBool=AtomicBool::new(false);
static LIVE_SEEN:AtomicU64=AtomicU64::new(0);
static OFFLINE_SEEN:AtomicU64=AtomicU64::new(0);
static STALE_SKIPPED:AtomicU64=AtomicU64::new(0);
static JOB_ERRORS:AtomicU64=AtomicU64::new(0);
static TASK_RECOVERIES:AtomicU64=AtomicU64::new(0);
static FINALIZATION_PENDING:AtomicU64=AtomicU64::new(0);
pub fn note_ready(v:bool){LIVE_READY.store(v,Ordering::Release);}
#[derive(Clone,Copy)]pub(crate) enum ReadinessEvent{Connected,OfflineComplete,Interrupted}
pub(crate) fn transition_ready(ready:&AtomicBool,event:ReadinessEvent){
 match event{ReadinessEvent::Connected=>{},ReadinessEvent::OfflineComplete=>{ready.store(true,Ordering::Release);note_ready(true);},ReadinessEvent::Interrupted=>{ready.store(false,Ordering::Release);note_ready(false);}}
}

/// Messages that arrived during a restart or a lost connection count too, while they
/// are fresh: the queue waits for the end of the sync before touching any of them,
/// and by then an answer the owner gave meanwhile is known.
pub fn admit(offline:bool,sent_ms:i64,t:i64)->bool{
 if sent_ms<=t-super::live_queue::FRESH_MS{STALE_SKIPPED.fetch_add(1,Ordering::Relaxed);return false}
 if offline{OFFLINE_SEEN.fetch_add(1,Ordering::Relaxed);}else{LIVE_SEEN.fetch_add(1,Ordering::Relaxed);}
 true
}
struct Running;
impl Drop for Running{fn drop(&mut self){RUNNING.store(false,Ordering::Release);note_ready(false);}}
pub fn note_drop(){DROPPED.fetch_add(1,Ordering::Relaxed);}
pub fn status()->Value{json!({"configured":enabled(),"worker_running":RUNNING.load(Ordering::Acquire),"jobs_received":RECEIVED.load(Ordering::Relaxed),"jobs_completed":COMPLETED.load(Ordering::Relaxed),"jobs_dropped":DROPPED.load(Ordering::Relaxed),"job_errors":JOB_ERRORS.load(Ordering::Relaxed),"terminated_tasks_recovered":TASK_RECOVERIES.load(Ordering::Relaxed),"local_finalization_pending":FINALIZATION_PENDING.load(Ordering::Relaxed),"live_event_gate_ready":LIVE_READY.load(Ordering::Acquire),"live_events_seen":LIVE_SEEN.load(Ordering::Relaxed),"offline_events_recovered":OFFLINE_SEEN.load(Ordering::Relaxed),"stale_events_skipped":STALE_SKIPPED.load(Ordering::Relaxed),"reply_engine_revision":env!("CARGO_PKG_VERSION"),"private_ingress_policy_skipped":left_alone(),"group_ingress":{"observed":GROUP_OBSERVED.load(Ordering::Relaxed),"policy_blocked":GROUP_POLICY_BLOCKED.load(Ordering::Relaxed),"unsupported_or_disabled":GROUP_UNSUPPORTED.load(Ordering::Relaxed),"autopilot_disabled":GROUP_DISABLED.load(Ordering::Relaxed),"non_text":GROUP_NON_TEXT.load(Ordering::Relaxed),"seen":GROUP_SEEN.load(Ordering::Relaxed),"no_identity":GROUP_NO_IDENTITY.load(Ordering::Relaxed),"not_addressed":GROUP_NOT_ADDRESSED.load(Ordering::Relaxed),"protocol_match":GROUP_PROTOCOL_MATCH.load(Ordering::Relaxed),"rendered_match":GROUP_RENDERED_MATCH.load(Ordering::Relaxed),"quote_match":GROUP_QUOTE_MATCH.load(Ordering::Relaxed),"enqueued":GROUP_ENQUEUED.load(Ordering::Relaxed),"enqueue_rejected":GROUP_ENQUEUE_REJECTED.load(Ordering::Relaxed)},"counter_scope":"current_process"})}
pub(crate) fn private_chat(chat:&str)->bool{
    chat.split_once('@').is_some_and(|(id,domain)|!id.is_empty()&&id.bytes().all(|b|b.is_ascii_digit())&&matches!(domain,"s.whatsapp.net"|"lid"))
}
pub(crate) const GROUP_SCOPE:&str="group_directed_text";
/// Messages nobody asked Ghost to answer, by reason and since the start. No chat, no words.
static LEFT_ALONE:std::sync::Mutex<std::collections::BTreeMap<&'static str,u64>>=std::sync::Mutex::new(std::collections::BTreeMap::new());
pub(crate) fn left_alone()->Value{json!(*LEFT_ALONE.lock().unwrap_or_else(|e|e.into_inner()))}
static GROUP_OBSERVED:AtomicU64=AtomicU64::new(0);
static GROUP_POLICY_BLOCKED:AtomicU64=AtomicU64::new(0);
static GROUP_UNSUPPORTED:AtomicU64=AtomicU64::new(0);
static GROUP_DISABLED:AtomicU64=AtomicU64::new(0);
static GROUP_NON_TEXT:AtomicU64=AtomicU64::new(0);
static GROUP_SEEN:AtomicU64=AtomicU64::new(0);
static GROUP_NO_IDENTITY:AtomicU64=AtomicU64::new(0);
static GROUP_NOT_ADDRESSED:AtomicU64=AtomicU64::new(0);
static GROUP_PROTOCOL_MATCH:AtomicU64=AtomicU64::new(0);
static GROUP_RENDERED_MATCH:AtomicU64=AtomicU64::new(0);
static GROUP_QUOTE_MATCH:AtomicU64=AtomicU64::new(0);
static GROUP_ENQUEUED:AtomicU64=AtomicU64::new(0);
static GROUP_ENQUEUE_REJECTED:AtomicU64=AtomicU64::new(0);
pub(crate) fn group_ingress_note(kind:&str){
    let counter=match kind{"observed"=>&GROUP_OBSERVED,"policy_blocked"=>&GROUP_POLICY_BLOCKED,"unsupported"=>&GROUP_UNSUPPORTED,"disabled"=>&GROUP_DISABLED,"non_text"=>&GROUP_NON_TEXT,"seen"=>&GROUP_SEEN,"no_identity"=>&GROUP_NO_IDENTITY,"not_addressed"=>&GROUP_NOT_ADDRESSED,"protocol_match"=>&GROUP_PROTOCOL_MATCH,"rendered_match"=>&GROUP_RENDERED_MATCH,"quote_match"=>&GROUP_QUOTE_MATCH,"enqueued"=>&GROUP_ENQUEUED,_=>&GROUP_ENQUEUE_REJECTED};
    counter.fetch_add(1,Ordering::Relaxed);
    if matches!(kind,"disabled"|"non_text"){GROUP_UNSUPPORTED.fetch_add(1,Ordering::Relaxed);}
}
// Disabled automation and non-text messages require different remedies.
pub(crate) fn group_ingress_gate(auto_enabled:bool,has_text:bool)->Option<&'static str>{
    if !auto_enabled{Some("disabled")}else if !has_text{Some("non_text")}else{None}
}
// Compare account identities, never exact device-address strings. Only
// accepted PN/LID families and the authenticated account's own IDs qualify.
fn owner_account(raw:&str)->Option<(&str,&'static str)>{
    let (left,domain)=raw.rsplit_once('@')?;
    let (id,device)=left.split_once(':').map_or((left,None),|(id,device)|(id,Some(device)));
    if id.is_empty()||!id.bytes().all(|b|b.is_ascii_digit())||device.is_some_and(|d|d.is_empty()||!d.bytes().all(|b|b.is_ascii_digit())){return None}
    let family=match domain{"lid"|"hosted.lid"=>"lid","s.whatsapp.net"|"c.us"|"hosted"=>"pn",_=>return None};
    Some((id,family))
}
pub(crate) fn owner_identity_matches(candidate:&str,owners:&[String])->bool{
    owner_account(candidate).is_some_and(|x|owners.iter().any(|o|owner_account(o)==Some(x)))
}
// WA can render an actual mention as @<numeric user> in the visible text,
// including when the decoded wrapper no longer carries ContextInfo. Match
// only the exact authenticated account's user component, with boundaries.
pub(crate) fn rendered_owner_mention(text:&str,owners:&[String])->bool{
    let bytes=text.as_bytes();
    for (i,c) in bytes.iter().enumerate(){
        if *c!=b'@'||i>0&&(bytes[i-1].is_ascii_alphanumeric()||bytes[i-1]==b'_'||bytes[i-1]==b'@'){continue}
        let tail=&bytes[i+1..];
        let n=tail.iter().take_while(|b|b.is_ascii_digit()).count();
        if n==0||tail.get(n).is_some_and(|b|b.is_ascii_alphanumeric()||*b==b'_'){continue}
        // An @number@domain form is not a rendered mention: use protocol metadata.
        if tail.get(n)==Some(&b'@'){continue}
        if owners.iter().filter_map(|o|owner_account(o)).any(|(id,_)|id.as_bytes()==&tail[..n]){return true}
    }
    false
}
pub(crate) fn group_addressed(text:&str,mentions:&[String],quote_is_owner:bool,owners:&[String])->&'static str{
    if owners.iter().all(|o|owner_account(o).is_none()){return "no_identity"}
    if mentions.iter().any(|id|owner_identity_matches(id,owners)){return "protocol_match"}
    if quote_is_owner{return "quote_match"}
    if rendered_owner_mention(text,owners){return "rendered_match"}
    "not_addressed"
}
pub(crate) fn group_chat(chat:&str)->bool{chat.split_once('@').is_some_and(|(id,domain)|domain=="g.us"&&!id.is_empty()&&id.split('-').all(|part|!part.is_empty()&&part.bytes().all(|b|b.is_ascii_digit())))}
pub(crate) fn group_policy(p:&Value)->bool{p["scope"]==GROUP_SCOPE&&p["confirmed_by_user"]==true&&p["allow_freeform"]==true&&p["media_enabled"]!=true&&p["learn_persona"]!=true&&p["organize_commitments"]!=true&&["approved_reactions","approved_sticker_ids"].iter().all(|k|p[*k].as_array().is_none_or(|a|a.is_empty()))}
fn ineligible(p:&Value,job:&Job,t:i64)->Option<&'static str>{
    if !private_chat(&job.chat)&&!(group_chat(&job.chat)&&group_policy(p)){return Some("not_direct_chat")}
    if job.timestamp_ms<=t-super::live_queue::FRESH_MS||job.timestamp_ms>t+5_000{return Some("message_outside_freshness")}
    if p["paused"]!=false{return Some("contact_paused")}
    if !matches!(p["mode"].as_str(),Some("draft"|"automatic")){return Some("manual_mode")}
    if p["confirmed_by_user"]!=true||p["legacy_review_required"]==true{return Some("owner_consent_missing")}
    if !p["activated_ms"].as_i64().is_some_and(|v|job.timestamp_ms>v){return Some("before_policy_activation")}
    if !p["scope"].as_str().is_some_and(|v|!v.trim().is_empty()){return Some("scope_missing")}
    if !p["expires_at"].is_null()&&!p["expires_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok()).is_some_and(|d|d.timestamp_millis()>t){return Some("policy_expired")}
    if !super::policy_window::allows(&p["active_window"],job.timestamp_ms)||!super::policy_window::allows(&p["active_window"],t){return Some("outside_active_window")}
    None
}
pub(crate) fn eligible(p:&Value,job:&Job)->bool{ineligible(p,job,now()).is_none()}
pub(crate) fn private_ingress_eligible(p:&Value,job:&Job,reply:bool,learn:bool)->bool{private_chat(&job.chat)&&((reply&&eligible(p,job))||(learn&&super::learning::eligible(p,job)))}
/// The gate that stopped a message. The same person can write from two addresses, and the
/// owner's choice holds only for the one it was made on: that case gets its own name.
fn why_not(st:&Store,p:&Value,j:&Job)->&'static str{
    let reason=ineligible(p,j,now()).unwrap_or("not_eligible");
    if reason=="manual_mode"&&st.known_person(&j.chat).ok().flatten().is_some_and(|v|v["verified_identities"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|id|id!=j.chat&&st.policy(id).is_ok_and(|p|super::contact_profile::level(&p,false)!="osserva"))){return "granted_under_other_address"}
    reason
}
pub(crate) fn private_ingress_skipped(st:&Store,p:&Value,j:&Job){*LEFT_ALONE.lock().unwrap_or_else(|e|e.into_inner()).entry(why_not(st,p,j)).or_default()+=1;}
#[cfg(test)]mod v18_ingress_tests{use super::*;
#[test]fn a_choice_made_on_the_other_address_is_named(){let st=Store::open(std::path::Path::new(":memory:")).unwrap();let(pn,lid)=("123@s.whatsapp.net","456@lid");
 let j=Job{chat:lid.into(),id:"a".into(),timestamp_ms:now()};let why=|st:&Store|why_not(st,&st.policy(lid).unwrap(),&j);
 st.set_person_level(pn,"risponde",&super::super::assistant::hash(&st.policy(pn).unwrap())).unwrap();assert_eq!(why(&st),"manual_mode");
 st.remember_verified_person(pn,lid).unwrap();assert_eq!(why(&st),"granted_under_other_address");assert!(!eligible(&st.policy(lid).unwrap(),&j));}#[test]fn manual_chat_not_queued_unless_learning_allowed(){let t=now();let job=Job{chat:"123@s.whatsapp.net".into(),id:"a".into(),timestamp_ms:t};let mut p=json!({"paused":false,"mode":"manual","confirmed_by_user":true,"activated_ms":t-1000,"scope":"any"});assert!(!private_ingress_eligible(&p,&job,true,true));p["learn_memory"]=json!(true);assert!(private_ingress_eligible(&p,&job,true,true));assert!(!private_ingress_eligible(&p,&job,true,false));p["mode"]=json!("automatic");assert!(private_ingress_eligible(&p,&job,true,false));p["paused"]=json!(true);assert!(!private_ingress_eligible(&p,&job,true,true));}}
#[derive(QueryableByName)]struct Event{#[diesel(sql_type=Text)]message_id:String,#[diesel(sql_type=Text)]state:String,#[diesel(sql_type=Text)]reply:String,#[diesel(sql_type=Text)]remote:String,#[diesel(sql_type=Text)]reason:String,#[diesel(sql_type=BigInt)]created_ms:i64,#[diesel(sql_type=BigInt)]updated_ms:i64,#[diesel(sql_type=Integer)]receipt:i32}
impl Store{
    fn auto_claim(&self,j:&Job)->Result<bool>{
        let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
        Ok(sql_query("INSERT OR IGNORE INTO auto_reply_events(chat,message_id,state,reply,remote,reason,created_ms,updated_ms) VALUES(?,?,'processing','','','',?,?)").bind::<Text,_>(&j.chat).bind::<Text,_>(&j.id).bind::<BigInt,_>(now()).bind::<BigInt,_>(now()).execute(&mut *c)?==1)
    }
    fn auto_finish(&self,j:&Job,state:&str,reply:&str,remote:&str,reason:&str)->Result<()>{
        let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
        let changed=c.transaction::<bool,anyhow::Error,_>(|c|{
            let changed=sql_query("UPDATE auto_reply_events SET state=?,reply=?,remote=?,reason=?,updated_ms=? WHERE chat=? AND message_id=? AND state='processing'").bind::<Text,_>(state).bind::<Text,_>(reply).bind::<Text,_>(remote).bind::<Text,_>(reason).bind::<BigInt,_>(now()).bind::<Text,_>(&j.chat).bind::<Text,_>(&j.id).execute(c)?;
            if changed==0{return Ok(false)}
            // Durable queue/processing evidence without duplicating chat identifiers.
            sql_query("INSERT INTO v20_latency_samples(queue_ms,processing_ms,total_ms,at_ms,state) SELECT MAX(0,e.created_ms-j.queued_ms),MAX(0,e.updated_ms-e.created_ms),MAX(0,e.updated_ms-j.queued_ms),e.updated_ms,e.state FROM auto_reply_events e JOIN live_jobs j ON j.chat=e.chat AND j.id=e.message_id WHERE e.chat=? AND e.message_id=? AND j.state='claimed' AND e.updated_ms>=e.created_ms AND e.created_ms>=j.queued_ms").bind::<Text,_>(&j.chat).bind::<Text,_>(&j.id).execute(c)?;
            sql_query("DELETE FROM v20_latency_samples WHERE seq < (SELECT seq FROM v20_latency_samples ORDER BY seq DESC LIMIT 1 OFFSET 2047)").execute(c)?;
            if matches!(state,"accepted"|"draft_ready"|"failed_no_retry"|"unknown_no_retry"|"blocked_before_dispatch"|"needs_owner"){
                sql_query("INSERT INTO activity(kind,record_id,state,created_ms) VALUES('autopilot',?,?,?)").bind::<Text,_>(&j.id).bind::<Text,_>(state).bind::<BigInt,_>(now()).execute(c)?;
                sql_query("INSERT INTO activity(kind,record_id,state,created_ms) VALUES('bark_auto',?,?,?)").bind::<Text,_>(json!({"chat":j.chat,"id":j.id}).to_string()).bind::<Text,_>(state).bind::<BigInt,_>(now()).execute(c)?;
            }
            Ok(true)
        })?;
        // Release the writer only after the commit, then notify dashboard readers.
        drop(c);
        if changed{crate::ops_log::emit("autopilot","decision",crate::ops_log::outcome(state),1,0);crate::ops_log::emit("autopilot","decision_reason",crate::ops_log::reason(reason),1,0);crate::events::publish("decisions");}
        Ok(())
    }
    // Completion of a worker job is not delivery or a successful reply.
    // Count only actual journal outcomes, without names or message contents.
    // Persisted rolling SLO samples, independent of process restart. No chat or message IDs.
    pub(crate) fn efficiency_status(&self)->Result<Value>{
        #[derive(QueryableByName)]struct Latency{#[diesel(sql_type=BigInt)]ms:i64}
        #[derive(QueryableByName)]struct Route{#[diesel(sql_type=Text)]model:String,#[diesel(sql_type=BigInt)]n:i64,#[diesel(sql_type=BigInt)]success:i64}
        let mut c=self.read()?;let since=now().saturating_sub(86400000);
        let mut durations=sql_query("SELECT updated_ms-created_ms AS ms FROM auto_reply_events WHERE created_ms>=? AND state IN ('accepted','draft_ready','needs_owner','failed_no_retry','unknown_no_retry','blocked_before_dispatch') AND updated_ms>=created_ms ORDER BY updated_ms DESC LIMIT 200").bind::<BigInt,_>(since).load::<Latency>(&mut *c)?.into_iter().map(|r|r.ms).collect::<Vec<_>>();
        durations.sort_unstable();let n=durations.len();
        let p95=if n==0{None}else{Some(durations[(n*95).div_ceil(100)-1])};
        let p50=if n==0{None}else{Some(durations[(n*50).div_ceil(100)-1])};
        let routes=sql_query("SELECT model,COUNT(*) AS n,SUM(CASE WHEN result='ok' THEN 1 ELSE 0 END) AS success FROM (SELECT model,result FROM auto_model_attempts WHERE at_ms>=? ORDER BY seq DESC LIMIT 500) GROUP BY model ORDER BY n DESC").bind::<BigInt,_>(since).load::<Route>(&mut *c)?;
        #[derive(QueryableByName)]struct Timing{#[diesel(sql_type=BigInt)]queue_ms:i64,#[diesel(sql_type=BigInt)]processing_ms:i64,#[diesel(sql_type=BigInt)]total_ms:i64}
        let timings=sql_query("SELECT queue_ms,processing_ms,total_ms FROM v20_latency_samples WHERE at_ms>=? ORDER BY seq DESC LIMIT 200").bind::<BigInt,_>(since).load::<Timing>(&mut *c)?;
        let percentile=|mut v:Vec<i64>|{v.sort_unstable();if v.is_empty(){None}else{Some(v[(v.len()*95).div_ceil(100)-1])}};
        let queue_p95=percentile(timings.iter().map(|r|r.queue_ms).collect());let processing_p95=percentile(timings.iter().map(|r|r.processing_ms).collect());let total_p95=percentile(timings.iter().map(|r|r.total_ms).collect());
        let state=if n<10{"insufficient_evidence"}else if p95.is_some_and(|v|v>45000){"attention"}else{"within_target"};
        Ok(json!({"state":state,"window_hours":24,"samples":n,"p50_ms":p50,"p95_ms":p95,"target_p95_ms":45000,"sample_limit":200,"end_to_end_samples":timings.len(),"queue_p95_ms":queue_p95,"processing_p95_ms":processing_p95,"total_p95_ms":total_p95,"queue_includes_owner_hold_and_debounce":true,"routes":routes.into_iter().map(|r|json!({"model":r.model,"attempts":r.n,"success":r.success})).collect::<Vec<_>>(),"billing_verified":false}))
    }
    pub fn autopilot_health(&self)->Result<Value>{
        #[derive(QueryableByName)]struct Outcome{#[diesel(sql_type=Text)]state:String,#[diesel(sql_type=Text)]reason:String,#[diesel(sql_type=BigInt)]n:i64,#[diesel(sql_type=BigInt)]delivered:i64}
        let mut c=self.read()?;
        let rows=sql_query("SELECT e.state,e.reason,COUNT(*) AS n,COALESCE(SUM(CASE WHEN e.state='accepted' AND e.remote<>'' AND EXISTS(SELECT 1 FROM message_receipts r WHERE r.chat=e.chat AND r.id=e.remote AND r.stage>=2) THEN 1 ELSE 0 END),0) AS delivered FROM auto_reply_events e JOIN conversation_policies p ON p.chat=e.chat WHERE e.created_ms>=? AND json_extract(p.payload,'$.confirmed_by_user')=1 AND json_extract(p.payload,'$.mode') IN ('draft','automatic') GROUP BY e.state,e.reason").bind::<BigInt,_>(now()-86_400_000).load::<Outcome>(&mut *c)?;
        let(mut accepted,mut delivered,mut drafts,mut technical,mut review,mut skipped,mut processing)=(0,0,0,0,0,0,0);
        let mut reasons=serde_json::Map::new();
        for r in rows{
            if r.state=="accepted"{accepted+=r.n;delivered+=r.delivered}
            else if r.state=="draft_ready"{drafts+=r.n}
            else if matches!(r.state.as_str(),"failed_no_retry"|"unknown_no_retry"|"expired")||r.reason.starts_with("media_")&&r.reason!="media_unavailable"||r.reason.starts_with("provider_")||r.reason=="ingestion_not_observed"||r.reason=="document_extraction_failed"||r.reason=="persistent_queue_full"{technical+=r.n;}
            else if matches!(r.state.as_str(),"needs_owner"|"blocked_before_dispatch"){review+=r.n}
            else if r.state=="processing"{processing+=r.n}else{skipped+=r.n}
            if !r.reason.is_empty(){let n=reasons.get(&r.reason).and_then(Value::as_i64).unwrap_or(0)+r.n;reasons.insert(r.reason,json!(n));}
        }
        let status=if technical>0{"attention"}else if review>0{"review_required"}else if processing>0{"processing"}else if accepted+drafts==0{"awaiting_evidence"}else{"observed_success"};
        Ok(json!({"window_hours":24,"state":status,"accepted":accepted,"delivery_evidence":delivered,"drafts":drafts,"technical_failures":technical,"needs_review":review,"skipped":skipped,"processing":processing,"reasons":reasons,"media_default":super::assistant::media_default(),"provider_media_enabled":crate::config::ai(),"full_parity_verified":false}))
    }
    pub(crate) fn model_attempt(&self,chat:&str,mid:&str,model:&str,attempt:usize,latency:u64,result:&str)->Result<()>{
        let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
        sql_query("INSERT INTO auto_model_attempts(chat,mid,model,attempt,latency_ms,result,at_ms) VALUES(?,?,?,?,?,?,?)").bind::<Text,_>(chat).bind::<Text,_>(mid).bind::<Text,_>(model).bind::<Integer,_>(attempt as i32).bind::<BigInt,_>(latency as i64).bind::<Text,_>(result).bind::<BigInt,_>(now()).execute(&mut *c)?;drop(c);crate::ops_log::emit("autopilot","model_attempt",crate::ops_log::reason(result),attempt as u64+1,latency);Ok(())
    }
    pub fn actual_auto_replies(&self,limit:i32)->Result<Value>{
        #[derive(QueryableByName)]struct Actual{
            #[diesel(sql_type=Text)]chat:String,#[diesel(sql_type=Text)]mid:String,#[diesel(sql_type=Text)]name:String,#[diesel(sql_type=Text)]reply:String,#[diesel(sql_type=Text)]reason:String,#[diesel(sql_type=Text)]remote:String,#[diesel(sql_type=Text)]model:String,#[diesel(sql_type=BigInt)]at_ms:i64,#[diesel(sql_type=Integer)]receipt:i32
        }
        let mut c=self.read()?;
        let rows=sql_query("SELECT e.chat,e.message_id AS mid,COALESCE(n.name,s.name,e.chat) AS name,e.reply,e.reason,e.remote,COALESCE((SELECT model FROM auto_model_attempts a WHERE a.chat=e.chat AND a.mid=e.message_id AND a.result='ok' ORDER BY a.seq DESC LIMIT 1),'') AS model,e.updated_ms AS at_ms,COALESCE((SELECT MAX(r.stage) FROM message_receipts r WHERE r.chat=e.chat AND r.id=e.remote),0) AS receipt FROM auto_reply_events e LEFT JOIN chat_names n ON n.jid=e.chat LEFT JOIN saved_contacts s ON s.jid=e.chat WHERE e.state='accepted' AND e.remote<>'' ORDER BY e.updated_ms DESC LIMIT ?").bind::<Integer,_>(limit.clamp(1,100)).load::<Actual>(&mut *c)?;
        Ok(json!({"items":rows.into_iter().map(|r|json!({"jid":r.chat,"mid":r.mid,"name":r.name,"reply":r.reply,"kind":match r.reason.as_str(){"sticker"=>"sticker","reaction"=>"reaction",_=>"text"},"model":r.model,"remote_message_id":r.remote,"at":r.at_ms as f64/1000.0,"accepted":true,"delivery_verified":r.receipt>=2,"receipt_stage":r.receipt})).collect::<Vec<_>>(),"source":"auto_reply_events","manual_messages_included":false}))
    }
    pub fn reply_events(&self,j:&str,limit:i32)->Result<Value>{
        let mut c=self.read()?;
        let rows=sql_query("SELECT e.message_id,e.state,e.reply,e.remote,e.reason,e.created_ms,e.updated_ms,COALESCE((SELECT MAX(r.stage) FROM message_receipts r WHERE e.state='accepted' AND e.remote<>'' AND r.chat=e.chat AND r.id=e.remote),0) AS receipt FROM auto_reply_events e WHERE e.chat=? ORDER BY e.created_ms DESC,e.message_id DESC LIMIT ?").bind::<Text,_>(j).bind::<Integer,_>(limit.clamp(1,100)).load::<Event>(&mut *c)?;
        Ok(json!({"chat_jid":j,"events":rows.iter().map(|r|json!({"message_id":r.message_id,"state":r.state,"reply":r.reply,"remote_message_id":r.remote,"reason":r.reason,"created_ms":r.created_ms,"updated_ms":r.updated_ms,"delivery_verified":r.receipt>=2,"receipt_stage":r.receipt})).collect::<Vec<_>>(),"worker_enabled":enabled(),"worker_running":RUNNING.load(Ordering::Acquire),"legacy_imported":false}))
    }
}
fn credential_review()->Value{json!({"decision":"needs_owner","reply":"","reason":"sensitive_or_action","messages":[],"provider_calls":0})}
fn credential_media(media:&Value)->bool{
 media.as_array().into_iter().flatten().any(|r|r["interpretation"].as_str().is_some_and(crate::memory_backfill::credential_hint))
}
async fn choose(s:&App,p:&Value,ctx:&Value,media:&Value,preferences:&Value,memory:&[Value],simulation:bool)->Result<Value>{
    let _measure=super::telemetry::Measure::new(&super::telemetry::AUTOPILOT_INFERENCE);
    // Nothing that looks like a credential reaches a provider.
    if ctx["messages"][0]["content"].as_str().is_some_and(crate::memory_backfill::credential_hint)||credential_media(media){return Ok(credential_review())}
    super::brain::decide(s,p,ctx,media,preferences,memory,simulation).await
}
/// A message of the archive: the owner's real policy limits, no
/// live calendar, no memory granted later, nothing sent.
pub(crate) async fn replay(s:&App,ctx:&Value,preferences:&Value)->Result<Value>{
    ensure!(ctx["history_case"]==true,"invalid historical case");
    // The owner's own words about the chat, or none: a made-up limit sends every reply to the second opinion.
    let scope=ctx["chat_jid"].as_str().map(|c|s.store.policy(c)).transpose()?.map_or(Value::Null,|p|p["scope"].clone());
    let p=json!({"mode":"automatic","confirmed_by_user":true,"allow_freeform":true,"scope":scope,"approved_replies":[],"approved_reactions":[],"approved_sticker_ids":[]});
    choose(s,&p,ctx,&Value::Null,preferences,&[],true).await
}
/// Dry run: no queue, no real JID, no external sends or real memory.
pub async fn simulate(s:&App,a:&Value)->Result<Value>{
    let turns=a["turns"].as_array().context("test turns required")?;
    ensure!(!turns.is_empty()&&turns.len()<=40,"test conversation limit");
    let mut messages=Vec::new();let mut total=0usize;
    for (i,t) in turns.iter().enumerate(){
        let text=t["text"].as_str().filter(|v|!v.trim().is_empty()&&v.len()<=2000).context("invalid test message")?;
        let role=t["role"].as_str().filter(|v|matches!(*v,"contact"|"bea")).context("invalid test role")?;
        total+=text.len();ensure!(total<=24000,"test context limit");
        messages.push(json!({"id":format!("test-{i}"),"content":text,"is_from_me":role=="bea","media_type":"","timestamp_ms":now().to_string()}));
    }
    ensure!(turns.last().is_some_and(|t|t["role"]=="contact"),"test must end with incoming message");
    messages.reverse();let latest=messages[0]["content"].as_str().unwrap_or("");
    if emoji_only(latest){return Ok(json!({"decision":"skip","reply":"","reason":"no_response_needed","simulation":true,"sent":false,"engine":"shared_autopilot"}))}
    let reactions=a["approved_reactions"].as_array().cloned().unwrap_or_default();
    ensure!(reactions.len()<=12&&reactions.iter().all(|v|v.as_str().is_some_and(|t|t.len()<=32&&emoji_only(t))),"invalid test reactions");
    let synthetic=a["sticker_candidates"].as_array().cloned().unwrap_or_default();
    ensure!(synthetic.len()<=8&&synthetic.iter().all(|v|v["record_id"].as_str().is_some_and(|s|s.starts_with("test-")&&s.len()<=64)&&v["description"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=400)&&v["tone"].as_str().is_some_and(|s|s.len()<=100)&&v["avoid"].as_str().is_some_and(|s|s.len()<=200)),"invalid synthetic stickers");
    let ctx=json!({"chat_jid":"simulation","reply_to":messages[0]["id"],"messages":messages,"simulation_stickers":synthetic});
    let policy=json!({"mode":"automatic","confirmed_by_user":true,"allow_freeform":true,"scope":"Ordinary social conversation, public knowledge, advice, same-conversation recall, informal invitations without commitments, coarse calendar categories and polite boundaries. No sensitive disclosures, actual commitments or external actions.","approved_replies":[],"approved_reactions":reactions,"approved_sticker_ids":synthetic.iter().map(|v|v["record_id"].clone()).collect::<Vec<_>>()});
    let mut result=choose(s,&policy,&ctx,&Value::Null,&json!({}),&[],true).await?;
    // No dispatch function is reachable on this path. Unapproved actions stay blocked.
    // Approved synthetic actions are returned for inspection; never dispatched.
    result["synthetic_visual_candidates"]=json!(true);
    result["simulation"]=json!(true);result["sent"]=json!(false);result["engine"]=json!("shared_autopilot");
    Ok(result)
}
fn decision_reason(x:&Value)->&'static str{
 match x["reason"].as_str(){Some("outside_scope")=>"outside_scope",Some("no_response_needed")=>"no_response_needed",Some("sensitive_or_action")=>"owner_decision_required",Some("media_unavailable")=>"media_unavailable",Some("clarification")=>"clarification",Some("in_scope")=>"in_scope",_=>"uncertain"}}

fn media_reason(e:&str)->&'static str{match e{"media_authorization_changed"=>"media_authorization_changed","stale context"=>"context_changed","media_download_failed"=>"media_download_failed","media_size_limit"=>"media_size_limit","media_unsupported_mime"=>"media_unsupported_mime","document_extraction_failed"=>"document_extraction_failed","media_timeout"=>"media_timeout",_=>"media_provider_failed"}}
fn media_reason_code(e:&str)->&'static str{if e=="media_unavailable"{"media_unavailable"}else{media_reason(e)}}
fn voice_type(t:&str)->bool{matches!(t,"audio"|"voice"|"ptt")}
fn emoji_only(text:&str)->bool{
    let t=text.trim(); if t.is_empty(){return false}
    let mut emoji=false;
    for c in t.chars(){
        if c.is_whitespace()||matches!(c,'\u{200d}'|'\u{fe0e}'|'\u{fe0f}'|'\u{20e3}'|'\u{e0020}'..='\u{e007f}') {continue}
        if matches!(c,'\u{1f000}'..='\u{1faff}'|'\u{2600}'..='\u{27bf}'|'\u{2300}'..='\u{23ff}'|'\u{2b00}'..='\u{2bff}'|'\u{2194}'..='\u{21aa}'|'©'|'®'|'™'|'‼'|'⁉'|'〰'|'〽'|'㊗'|'㊙'){emoji=true;continue}
        return false
    }
    emoji
}
fn recent_incoming_media<'a>(ctx:&'a Value,latest:i64,activation:i64)->impl Iterator<Item=&'a Value>{
    ctx["messages"].as_array().into_iter().flatten().take_while(|r|r["is_from_me"]==false)
        .filter(move |r|r["timestamp_ms"].as_str().and_then(|t|t.parse::<i64>().ok()).is_some_and(|t|t>activation&&t>=latest-60_000&&t<=latest))
}
fn required_voices(ctx:&Value,latest:i64,activation:i64)->Vec<String>{
    recent_incoming_media(ctx,latest,activation).filter(|r|r["media_type"].as_str().is_some_and(voice_type))
        .filter_map(|r|r["id"].as_str().map(str::to_owned)).collect()
}
fn usable_voice(e:&Value)->bool{
    e["status"]!="unavailable"&&e["interpretation"].as_str().is_some_and(|t|{
        let t=t.trim();!t.is_empty()&&!matches!(t.to_lowercase().as_str(),"[unintelligible]"|"[inaudible]"|"[audio]"|"[voice]"|"[silence]"|"[incomprensibile]"|"[inaudibile]")
    })
}
fn recent_attachments(ctx:&Value,latest:i64,activation:i64)->Vec<String>{
    let mut rows=recent_incoming_media(ctx,latest,activation)
        .filter(|r|r["media_type"]!="sticker"&&r["media_type"].as_str().is_some_and(super::documents::attachment_type)).collect::<Vec<_>>();
    rows.sort_by_key(|r|!r["media_type"].as_str().is_some_and(voice_type));
    rows.into_iter().filter_map(|r|r["id"].as_str().map(str::to_owned)).take(3).collect()
}
/// Nothing has left yet: the message waits in the queue, or ends as `state` when it is too old.
fn later(s:&App,j:&Job,wait:i64,state:&str,reason:&'static str)->Result<()>{
    if s.store.queue_release(j,wait)?{return Ok(())}
    s.store.auto_finish(j,state,"","",reason)
}
/// A fault that can pass by itself: the same message is worth another try.
fn passing(reason:&str)->bool{super::provider_http::text_retryable(reason)||matches!(reason,"provider_budget"|"media_timeout"|"media_download_failed"|"media_provider_failed")}
/// As long as the message is old, from one to fifteen minutes.
fn patience(j:&Job,t:i64)->i64{(t-j.timestamp_ms).clamp(60_000,900_000)}
fn unopened(s:&App,j:&Job,reason:&str)->Result<()>{
    let reason=media_reason_code(reason);
    if passing(reason){later(s,j,patience(j,now()),"needs_owner",reason)}else{s.store.auto_finish(j,"needs_owner","","",reason)}
}
async fn process(s:&Arc<App>,j:&Job)->Result<()>{
    let _measure=super::telemetry::Measure::new(&super::telemetry::AUTOPILOT_PROCESS);
    if !s.store.auto_claim(j)?{return Ok(())}
    let finish=|state:&str,reason:&str|s.store.auto_finish(j,state,"","",reason);
    if !s.connected.load(Ordering::Acquire){return later(s,j,0,"skipped","disconnected_before_processing")}
    if s.store.pause()?{return finish("skipped","global_pause")}
    let p=s.store.policy(&j.chat)?;
    let blocked=if !enabled(){Some("autopilot_disabled")}else{ineligible(&p,j,now())};
    let group=group_chat(&j.chat);
    let alone=group&&super::group::alone(&p);
    if group&&!s.store.group_target_verified(j)?{return finish("skipped","group_target_not_verified")}
    let reply_enabled=blocked.is_none();let learn=!group&&super::learning::enabled()&&super::learning::eligible(&p,j);
    let blocked=blocked.map(|r|if r=="manual_mode"{why_not(&s.store,&p,j)}else{r});
    if !reply_enabled&&!learn{return finish("skipped",blocked.unwrap_or("not_eligible"))}
    // Bot ingestion and observer event delivery are asynchronous. Wait only for this exact row.
    let mut ctx=Value::Null;
    for _ in 0..25{
        ctx=s.store.conversation_at(&j.chat,&j.id,60)?;
        if ctx["messages"][0]["id"]==j.id{break}
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if ctx["reply_to"]!=j.id{
        let seen=ctx["messages"].as_array().is_some_and(|v|v.iter().any(|m|m["id"]==j.id));
        if !seen{return finish("needs_owner","ingestion_not_observed")}
        let owner_replied=ctx["messages"].as_array().into_iter().flatten().take_while(|m|group&&m["id"]!=j.id).chain(ctx["messages"].get(0)).any(|m|m["is_from_me"]==true);
        let state=if owner_replied{"handled_outgoing"}else{"superseded"};
        // Preserve the terminal no-send decision before the independent learning step.
        finish(state,"newer_message_or_owner_reply")?;
        if owner_replied&&learn{
            let _=super::learning::enqueue(&s.store,j,&p,&ctx);
        }
        return Ok(())
    }
    let latest=&ctx["messages"][0];
    if crate::stop_signals::matches(&p,latest["content"].as_str().unwrap_or(""),latest["media_type"].as_str().unwrap_or("")){
        return finish("skipped","configured_stop_signal")
    }
    if learn{let _=super::learning::enqueue(&s.store,j,&p,&ctx);}
    let reply_task=async{if !reply_enabled{return finish("skipped",blocked.unwrap_or("not_eligible"))}
    if s.store.owner_hold(&j.chat)?>now(){return later(s,j,0,"skipped","owner_active")}
    let media_type=ctx["messages"][0]["media_type"].as_str().unwrap_or("");
    let content=ctx["messages"][0]["content"].as_str().unwrap_or("");
    if crate::memory_backfill::credential_hint(content){return finish("needs_owner","credential_like_input")}
    if content.starts_with(super::corrections::DELETED){return finish("skipped","message_deleted")}
    if media_type=="sticker"||(media_type.is_empty()&&emoji_only(content)){return finish("skipped","no_response_needed")}
    // Ghost never answers a sincere "are you a bot?": the owner does.
    if super::brain::asks_if_bot(&ctx){
        finish("needs_owner","bot_question")?;
        if super::brain::bot_question(content){super::companion::ask_owner(s,&j.chat,&j.id,content,&json!({"question":"Vuole sapere se sta parlando con un bot. Non rispondo più in questa chat finché non scrivi tu."}),"").await?;}
        return Ok(())
    }
    let has_media=super::documents::attachment_type(media_type);
    let activation=p["activated_ms"].as_i64().unwrap_or(i64::MAX);
    if group&&(!media_type.is_empty()||content.trim().is_empty()){return finish("skipped","group_text_only")}
    let mut voices=if group{vec![]}else{required_voices(&ctx,j.timestamp_ms,activation)};
    if voice_type(media_type)&&!voices.contains(&j.id){voices.insert(0,j.id.clone())}
    if has_media||!voices.is_empty(){
        if p["media_enabled"]!=true{return finish("needs_owner","media_permission_disabled")}
        if !crate::config::ai(){return finish("needs_owner","media_provider_disabled")}
    }else if !media_type.is_empty(){return finish("needs_owner","unsupported_message_type")}else if ctx["messages"][0]["content"].as_str().is_none_or(|t|t.trim().is_empty()){return finish("skipped","empty_message")}
    if p["mode"]=="automatic"&&crate::allow_write(s).is_err(){return if s.writes&&!s.store.pause()?{later(s,j,0,"blocked_before_dispatch","write_gate_closed")}else{finish("blocked_before_dispatch","write_gate_closed")}}
    let result=async{
        let media=if p["media_enabled"]==true&&crate::config::ai(){
            // The exact source is already claimed, with explicit per-chat media consent.
            ensure!(s.store.policy(&j.chat)?==p&&!s.store.pause()?,"policy changed");
            let mut ids=recent_attachments(&ctx,j.timestamp_ms,activation);
            if has_media&&!ids.contains(&j.id){ids.insert(0,j.id.clone());ids.truncate(3);}
            let policy=&p;
            let tasks=ids.iter().map(|id|async move{
                let r=tokio::time::timeout(Duration::from_secs(45),super::documents::attachment_evidence(s,&json!({"chat_jid":j.chat,"message_id":id}),Some((j,policy)))).await;
                match r{Ok(Ok(v))=>v,Ok(Err(e))=>{eprintln!("v20_media failed={}",super::brain::code(&e.to_string()));json!({"message_id":id,"status":"unavailable","reason":media_reason(&e.to_string())})},Err(_)=>json!({"message_id":id,"status":"unavailable","reason":"media_timeout"})}
            });
            let mut evidence=futures_util::future::join_all(tasks).await;
            if voices.iter().any(|id|!evidence.iter().any(|r|r["message_id"].as_str()==Some(id.as_str())&&usable_voice(r))){
                let reason=evidence.iter().find(|r|r["status"]=="unavailable").and_then(|r|r["reason"].as_str()).unwrap_or("media_unavailable");
                return unopened(s,j,reason)
            }
            // Something just sent that Ghost could not open is never answered blind.
            if let Some(r)=evidence.iter().find(|r|r["status"]=="unavailable"){
                return unopened(s,j,r["reason"].as_str().unwrap_or("media_unavailable"))
            }
            if has_media&&!evidence.iter().any(|r|r["message_id"]==j.id)&&ctx["messages"][0]["content"].as_str().is_none_or(|t|t.trim().is_empty()){
                return unopened(s,j,"media_unavailable")
            }
            // Reuse persisted same-chat transcripts; do not make a new provider call for history.
            for row in ctx["messages"].as_array().into_iter().flatten().take(40){
                if evidence.len()>=8{break}
                if !row["media_type"].as_str().is_some_and(voice_type){continue}
                let Some(id)=row["id"].as_str()else{continue};
                if evidence.iter().any(|r|r["message_id"].as_str()==Some(id)){continue}
                if let Some(t)=s.store.media_analysis(&j.chat,id)?{
                    let item=json!({"message_id":id,"interpretation":super::context_engine::clip(&t,2400),"untrusted":true,"cached":true});
                    if usable_voice(&item){evidence.push(item)}
                }
            }
            for item in &mut evidence{
                if let Some(t)=item["interpretation"].as_str(){item["interpretation"]=json!(super::context_engine::clip(t,2800));}
            }
            json!(evidence)
        }else{Value::Null};
        ensure!(s.store.policy(&j.chat)?==p&&eligible(&p,j)&&!s.store.pause()?,"policy changed");
        ensure!(s.store.conversation_at(&j.chat,&j.id,60)?["reply_to"]==j.id,"stale context");
        let learned=super::learning::approved_style(&s.store,&j.chat).unwrap_or_default();
        let preferences=json!({"expressive":p["stickers_enabled"]!=false,"approved_style_observations":learned});
        let mut retrieval_context=ctx.clone();
        if voice_type(media_type){
            if let Some(t)=media.as_array().into_iter().flatten().find(|r|r["message_id"]==j.id).and_then(|r|r["interpretation"].as_str()){
                retrieval_context["messages"][0]["content"]=json!(super::context_engine::clip(t,1000));
            }
        }
        let memory=if (p["mode"]=="draft"||p["allow_freeform"]==true)&&(!group||(!alone&&p["learn_memory"]==true)){let _measure=super::telemetry::Measure::new(&super::telemetry::AUTOPILOT_RECALL);super::context_engine::approved_memory_for_route(s,&j.chat,&retrieval_context).await?}else{vec![]};
        let mut decision=choose(s,&p,&ctx,&media,&preferences,&memory,false).await?;
        let mut effective_context=ctx.clone();
        let fresh=s.store.conversation_at(&j.chat,&j.id,60)?;
        if fresh["context_fingerprint"]!=ctx["context_fingerprint"]{
            ensure!(fresh["reply_to"]==j.id&&!fresh["messages"][0]["content"].as_str().unwrap_or("").starts_with(super::corrections::DELETED),"stale context");
            ensure!(s.store.policy(&j.chat)?==p&&eligible(&p,j)&&!s.store.pause()?,"policy changed");
            // Refresh once when older context changed. Never reuse an inference
            // if a new incoming message or owner reply became the latest.
            decision=choose(s,&p,&fresh,&media,&preferences,&memory,false).await?;
            effective_context=fresh;
        }
        if s.store.owner_hold(&j.chat)?>now(){return later(s,j,0,"skipped","owner_active")}
        let fp=effective_context["context_fingerprint"].as_str().context("missing context")?;
        // What needs the owner is asked in the owner's chat, with the reply ready.
        // "Propone" chats always go through there, and so do groups the owner did not free.
        if decision["decision"]=="reply"&&((group&&!alone)||p["mode"]=="draft"){
            decision=json!({"decision":"needs_owner","reply":"","reason":"in_scope","ask":{"question":"","draft":decision["reply"]}});
        }
        if decision["decision"]=="needs_owner"&&decision["ask"].is_object(){
            let told=super::companion::ask_owner(s,&j.chat,&j.id,content,&decision["ask"],fp).await?;
            let draft=decision["ask"]["draft"].as_str().unwrap_or("");
            let outside=decision["reason"]=="outside_scope";let why=|r:&'static str|if outside{"outside_scope"}else{r};
            return match told{
                Some(id) if !id.is_empty()=>s.store.auto_finish(j,"draft_ready",draft,&id,why("owner_review_required")),
                Some(_)=>s.store.auto_finish(j,"needs_owner","","",why("owner_decision_required")),
                None if !draft.is_empty()&&!crate::memory_backfill::credential_hint(draft)=>{let d=s.store.prepare(&j.chat,&j.id,fp,draft,"")?;s.store.auto_finish(j,"draft_ready",draft,d["draft_id"].as_str().unwrap_or(""),why("owner_review_required"))},
                None=>s.store.auto_finish(j,"needs_owner","","",why("owner_decision_required")),
            }
        }
        if matches!(decision["decision"].as_str(),Some("skip"|"needs_owner")){s.store.auto_finish(j,if decision["decision"]=="needs_owner"{"needs_owner"}else{"skipped"},"","",decision_reason(&decision))?;return Ok(())}
        let reply=decision["reply"].as_str().context("missing reply")?;
        if decision["decision"]=="reply"&&crate::memory_backfill::credential_hint(reply){return finish("needs_owner","credential_like_output")}
        let current=s.store.policy(&j.chat)?;
        ensure!(current==p&&eligible(&current,j)&&!s.store.pause()?,"policy changed");
        ensure!(super::context_engine::grants_current(&s.store,&j.chat,&memory),"memory grant changed");
        if decision["decision"]=="sticker"{
            ensure!(current["mode"]=="automatic"&&current["allow_freeform"]==true&&private_chat(&j.chat),"sticker not approved");
            let id=super::live_queue::dispatch_id(&j.chat,&j.id);
            let r=super::media::send_auto_sticker(s.clone(),j,fp,&current,reply,id,&memory).await?;
            let state=match r["state"].as_str(){Some("accepted")=>"accepted",Some("blocked_before_dispatch")=>"blocked_before_dispatch",_=>"unknown_no_retry"};
            s.store.auto_finish(j,state,reply,r["message_id"].as_str().unwrap_or(""),"sticker")?;return Ok(())
        }
        if decision["decision"]=="react"{
            ensure!(current["mode"]=="automatic"&&current["approved_reactions"].as_array().is_some_and(|v|v.iter().any(|x|x.as_str()==Some(reply))),"reaction not approved");
            let fresh=s.store.conversation_at(&j.chat,&j.id,60)?;
            ensure!(fresh["context_fingerprint"]==fp&&fresh["reply_to"]==j.id,"stale reaction");
            let id=super::live_queue::dispatch_id(&j.chat,&j.id);
            ensure!(s.store.policy(&j.chat)?==current&&eligible(&current,j)&&!s.store.pause()?,"policy changed before reaction");
            let r=super::native_ops::auto_react(s.clone(),j,fp,&current,reply,id,&memory).await?;
            let state=match r["state"].as_str(){Some("accepted")=>"accepted",Some("blocked_before_dispatch")=>"blocked_before_dispatch",_=>"unknown_no_retry"};
            s.store.auto_finish(j,state,reply,r["message_id"].as_str().unwrap_or(""),"reaction")?;
            return Ok(())
        }
        if current["allow_freeform"]!=true{
            ensure!(current["approved_replies"].as_array().is_some_and(|v|v.iter().any(|x|x.as_str()==Some(reply))),"reply not approved");
        }
        let id=super::live_queue::dispatch_id(&j.chat,&j.id);
        let guard=super::assistant::AutoReplyGuard{policy:current,memory,job:j.clone()};
        let parts=super::reply_quality::text_parts(&decision)?;
        let r=super::assistant::auto_reply_parts(s.clone(),&guard,fp,&id,&parts).await?;
        if r["state"]=="accepted"{s.store.auto_finish(j,"accepted",r["sent_text"].as_str().unwrap_or(reply),r["message_id"].as_str().unwrap_or(""),r["reason"].as_str().unwrap_or(""))?;}
        else if r["state"]=="blocked_before_dispatch"{s.store.auto_finish(j,"blocked_before_dispatch","","","policy_or_context_changed")?;}
        else{s.store.auto_finish(j,"unknown_no_retry","","","dispatch_not_verified")?;}
        Ok::<(),anyhow::Error>(())
    }.await;
    if let Err(e)=result{let msg=e.to_string();let reason=match msg.as_str(){"owner active"=>"owner_active","policy changed"|"policy changed before reaction"=>"policy_changed","stale reaction"|"stale context"|"target is no longer latest incoming"=>"context_changed","memory grant changed"=>"memory_grant_changed","provider_circuit_open"=>"provider_circuit_open","provider_timeout"=>"provider_timeout","provider_transport"=>"provider_transport","provider_auth"=>"provider_auth","provider_rate_limit"=>"provider_rate_limit","provider_configuration"=>"provider_configuration","provider_unavailable"=>"provider_unavailable","provider_output_limit"=>"provider_output_limit","provider_empty_output"=>"provider_empty_output","provider_invalid_json"=>"provider_invalid_json","provider_invalid_decision"=>"provider_invalid_decision","provider_safety_block"=>"provider_safety_block","provider_incomplete"=>"provider_incomplete","provider_budget"=>"provider_budget","provider_http_error"=>"provider_http_error","media_download_failed"=>"media_download_failed","media_size_limit"=>"media_size_limit","media_unsupported_mime"=>"media_unsupported_mime","media_provider_failed"=>"media_provider_failed","document_extraction_failed"=>"document_extraction_failed","context budget"=>"context_budget","reply not approved"|"reaction not approved"|"sticker not approved"=>"action_not_approved",_=>"local_processing_failed"};let state=if reason=="owner_active"{"skipped"}else if reason=="context_changed"{"superseded"}else if matches!(reason,"policy_changed"|"memory_grant_changed"|"action_not_approved"){"blocked_before_dispatch"}else if reason.starts_with("media_")||reason=="document_extraction_failed"||reason=="provider_safety_block"{"needs_owner"}else{"failed_no_retry"};if reason=="owner_active"{later(s,j,0,state,reason)?}else if passing(reason){later(s,j,patience(j,now()),state,reason)?}else{s.store.auto_finish(j,state,"","",reason)?}}
    Ok::<(),anyhow::Error>(())};
    reply_task.await
}
pub async fn run(s:Arc<App>,mut rx:tokio::sync::mpsc::Receiver<Job>){
    if !enabled()&&!super::learning::enabled(){return}
    // Recovery before any durable claim is safe. Never retry a dispatched job.
    let mut failures=0u32;
    while super::provider_http::client().is_err(){
        if !s.client_running.load(Ordering::Acquire){return}
        failures=failures.saturating_add(1);
        let seconds=match failures{1=>30,2=>60,3=>120,_=>300};
        eprintln!("autopilot provider transport initialization unavailable; retry in {seconds}s");
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }
    RUNNING.store(true,Ordering::Release);let _running=Running;
    let concurrency=3usize;
    let mut tasks=tokio::task::JoinSet::<()>::new();
    let mut active=std::collections::HashMap::<tokio::task::Id,Job>::new();
    // A terminated task is never executed again. Only its local journal
    // finalization may be retried, with that chat blocked until it succeeds.
    let mut finalizing=std::collections::HashMap::<String,(Job,bool)>::new();
    let mut next_finalize=std::time::Instant::now();
    FINALIZATION_PENDING.store(0,Ordering::Relaxed);
    // Incoming signals and task completions wake the loop immediately. The
    // periodic fallback is only for quiet-window and durable recovery checks.
    let mut tick=tokio::time::interval(Duration::from_millis(1000));tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop{
        tokio::select!{
            _=tick.tick()=>{},
            Some(_)=rx.recv()=>{},
            Some(done)=tasks.join_next_with_id(),if !tasks.is_empty()=>{
                let (id,failed)=match done{Ok((id,()))=>(id,false),Err(err)=>(err.id(),true)};
                if failed{JOB_ERRORS.fetch_add(1,Ordering::Relaxed);}
                if let Some(job)=active.remove(&id){
                    finalizing.insert(job.chat.clone(),(job,failed));
                    FINALIZATION_PENDING.store(finalizing.len() as u64,Ordering::Relaxed);
                }else{
                    // Unknown task identity is a structural invariant violation.
                    // Do not guess which claim can safely be cleared.
                    JOB_ERRORS.fetch_add(1,Ordering::Relaxed);
                    eprintln!("autopilot: task identity missing; claims preserved");
                    return
                }
            }
        }
        if !s.client_running.load(Ordering::Acquire){return}
        if !finalizing.is_empty()&&std::time::Instant::now()>=next_finalize{
            let st=s.store.clone();
            let pending=finalizing.values().map(|(job,_)|job.clone()).collect::<Vec<_>>();
            // This transaction is idempotent and only changes local queue state.
            let result=tokio::task::spawn_blocking(move||{
                pending.into_iter().filter_map(|j|st.queue_finish(&j).ok().map(|_|j.chat)).collect::<Vec<_>>()
            }).await;
            if let Ok(chats)=result{
                for chat in chats{if let Some((_,interrupted))=finalizing.remove(&chat){
                    if interrupted{TASK_RECOVERIES.fetch_add(1,Ordering::Relaxed);}
                    COMPLETED.fetch_add(1,Ordering::Relaxed);
                }}
            }
            FINALIZATION_PENDING.store(finalizing.len() as u64,Ordering::Relaxed);
            if !finalizing.is_empty(){JOB_ERRORS.fetch_add(1,Ordering::Relaxed);}
            next_finalize=std::time::Instant::now()+Duration::from_secs(if finalizing.is_empty(){0}else{30});
        }
        let ready=s.connected.load(Ordering::Acquire)&&LIVE_READY.load(Ordering::Acquire);
        let st=s.store.clone();
        let blocked=active.values().map(|j|j.chat.clone()).chain(finalizing.keys().cloned()).collect::<std::collections::HashSet<_>>();
        let free=concurrency.saturating_sub(blocked.len());
        let rows=match tokio::task::spawn_blocking(move||st.queue_claim(&blocked,free,ready)).await{Ok(Ok(v))=>v,_=>{JOB_ERRORS.fetch_add(1,Ordering::Relaxed);continue}};
        for j in rows{
            RECEIVED.fetch_add(1,Ordering::Relaxed);
            let task_job=j.clone();let s=s.clone();
            let handle=tasks.spawn(async move{
                if process(&s,&task_job).await.is_err(){
                    JOB_ERRORS.fetch_add(1,Ordering::Relaxed);
                    let _=s.store.auto_finish(&task_job,"failed_no_retry","","","local_processing_failed");
                }
            });
            active.insert(handle.id(),j);
        }
    }
}

#[cfg(test)]mod tests{use super::*;#[test]fn future_baseline_and_exact_scope(){
    let t=now();let p=json!({"confirmed_by_user":true,"paused":false,"mode":"automatic","scope":"greetings","activated_ms":t-1000});
    assert!(eligible(&p,&Job{chat:"1@s.whatsapp.net".into(),id:"a".into(),timestamp_ms:t}));
    assert!(!eligible(&p,&Job{chat:"1@g.us".into(),id:"a".into(),timestamp_ms:t}));
    assert!(!eligible(&p,&Job{chat:"1@s.whatsapp.net".into(),id:"a".into(),timestamp_ms:t-2000}));
}}

#[cfg(test)]mod live_identity_tests{use super::*;
#[test]fn lid_and_phone_are_exact_private_chats(){
    let t=now();let p=json!({"confirmed_by_user":true,"paused":false,"mode":"automatic","scope":"greetings","activated_ms":t-1000});
    assert!(eligible(&p,&Job{chat:"123456@lid".into(),id:"a".into(),timestamp_ms:t}));
    assert!(eligible(&p,&Job{chat:"123456@s.whatsapp.net".into(),id:"a".into(),timestamp_ms:t}));
    for chat in ["123@g.us","123@newsletter","bad@lid","@lid"]{assert!(!eligible(&p,&Job{chat:chat.into(),id:"a".into(),timestamp_ms:t}));}
}
#[test]fn journal_terminal_state_is_idempotent(){
    let s=Store::open(std::path::Path::new(":memory:")).unwrap();
    let j=Job{chat:"123@lid".into(),id:"fixture".into(),timestamp_ms:now()};
    assert!(s.auto_claim(&j).unwrap());assert!(!s.auto_claim(&j).unwrap());
    s.auto_finish(&j,"unknown_no_retry","","","fixture").unwrap();
    s.auto_finish(&j,"accepted","unexpected","remote","").unwrap();
    let v=s.reply_events(&j.chat,10).unwrap();assert_eq!(v["events"][0]["state"],"unknown_no_retry");assert_eq!(v["events"][0]["remote_message_id"],"");
}}

#[cfg(test)]mod admission_tests{use super::*;
#[test]fn what_arrived_during_a_restart_counts_while_it_is_fresh(){let t=now();for offline in [false,true]{assert!(admit(offline,t-60_000,t));assert!(!admit(offline,t-crate::live_queue::FRESH_MS,t));}}
#[test]fn only_faults_that_can_pass_are_tried_again(){
 for r in ["provider_timeout","provider_unavailable","provider_circuit_open","provider_rate_limit","provider_budget","media_timeout"]{assert!(passing(r),"{r}");}
 for r in ["provider_safety_block","provider_auth","local_processing_failed","policy_changed","media_size_limit","media_permission_disabled"]{assert!(!passing(r),"{r}");}
 let j=|age:i64|Job{chat:"1@lid".into(),id:"a".into(),timestamp_ms:-age};
 assert_eq!([patience(&j(1000),0),patience(&j(120_000),0),patience(&j(3_600_000),0)],[60_000,120_000,900_000]);
}}

#[cfg(test)]mod live_gate_order_tests{use super::*;
#[test]fn sync_complete_before_connected_is_not_lost(){
 let r=AtomicBool::new(false);
 transition_ready(&r,ReadinessEvent::OfflineComplete);
 transition_ready(&r,ReadinessEvent::Connected);
 assert!(r.load(Ordering::Acquire));
 transition_ready(&r,ReadinessEvent::Interrupted);
 transition_ready(&r,ReadinessEvent::Connected);
 assert!(!r.load(Ordering::Acquire));
 transition_ready(&r,ReadinessEvent::OfflineComplete);
 assert!(r.load(Ordering::Acquire));
}
}


#[cfg(test)]mod attachment_batch_tests{use super::*;
 #[test]fn burst_uses_only_recent_incoming_attachments_after_activation(){
    let v=json!({"messages":[{"id":"text","timestamp_ms":"100000","is_from_me":false,"media_type":""},{"id":"image","timestamp_ms":"99000","is_from_me":false,"media_type":"image"},{"id":"doc","timestamp_ms":"98000","is_from_me":false,"media_type":"document"},{"id":"own","timestamp_ms":"97000","is_from_me":true,"media_type":""},{"id":"older","timestamp_ms":"96000","is_from_me":false,"media_type":"video"}]});
    assert_eq!(recent_attachments(&v,100000,90000),vec!["image","doc"]);
    assert_eq!(recent_attachments(&v,100000,98500),vec!["image"]);
 }
}

#[cfg(test)]mod outcome_tests{use super::*;
 #[test]fn completed_failure_does_not_turn_health_green(){
    let st=Store::open(std::path::Path::new(":memory:")).unwrap();
    let j=Job{chat:"123@lid".into(),id:"fixture".into(),timestamp_ms:now()};
    st.change_policy_checked(&j.chat,&json!({"mode":"automatic","scope":"fixture","confirmed_by_user":true}),None).unwrap();
    assert_eq!(st.autopilot_health().unwrap()["state"],"awaiting_evidence");
    st.auto_claim(&j).unwrap();st.auto_finish(&j,"failed_no_retry","","","provider_output_limit").unwrap();
    let h=st.autopilot_health().unwrap();assert_eq!(h["state"],"attention");assert_eq!(h["technical_failures"],1);assert_eq!(h["accepted"],0);
 }
}

#[cfg(test)]mod actual_auto_reply_tests{use super::*;
 #[test]fn actual_replies_exclude_drafts_failures_and_manual_and_match_receipts(){
    let st=Store::open(std::path::Path::new(":memory:")).unwrap();
    let chat="123@lid";let other="456@lid";
    for (id,state,remote) in [("sent","accepted","remote"),("draft","draft_ready","draft"),("failed","failed_no_retry",""),("unknown","unknown_no_retry","unknown")]{
        let j=Job{chat:chat.into(),id:id.into(),timestamp_ms:now()};assert!(st.auto_claim(&j).unwrap());st.auto_finish(&j,state,"fixture",remote,"").unwrap();
    }
    st.model_attempt(chat,"sent","gemini-3.5-flash-lite",0,200,"ok").unwrap();
    {let mut c=st.0.lock().unwrap();sql_query("INSERT INTO message_receipts(chat,id,actor,stage,at_ms) VALUES(?,'remote',?,3,?)").bind::<Text,_>(other).bind::<Text,_>(other).bind::<BigInt,_>(now()).execute(&mut *c).unwrap();}
    assert!(st.reply_events(chat,20).unwrap()["events"].as_array().unwrap().iter().all(|e|e["delivery_verified"]==false));
    let v=st.actual_auto_replies(20).unwrap();assert_eq!(v["items"].as_array().unwrap().len(),1);assert_eq!(v["items"][0]["model"],"gemini-3.5-flash-lite");assert_eq!(v["items"][0]["delivery_verified"],false);
    {let mut c=st.0.lock().unwrap();sql_query("INSERT INTO message_receipts(chat,id,actor,stage,at_ms) VALUES(?,'remote',?,2,?)").bind::<Text,_>(chat).bind::<Text,_>(chat).bind::<BigInt,_>(now()).execute(&mut *c).unwrap();}
    assert_eq!(st.actual_auto_replies(20).unwrap()["items"][0]["delivery_verified"],true);
    let events=st.reply_events(chat,20).unwrap()["events"].as_array().unwrap().clone();
    assert_eq!(events.iter().find(|e|e["message_id"]=="sent").unwrap()["delivery_verified"],true);
    assert_eq!(events.iter().find(|e|e["message_id"]=="sent").unwrap()["receipt_stage"],2);
    assert!(events.iter().filter(|e|e["message_id"]!="sent").all(|e|e["delivery_verified"]==false));
 }
}

#[cfg(test)]mod conversational_regressions{use super::*;
 #[test]fn standalone_emoji_and_sticker_acknowledgments(){
   for t in ["😂","❤️","👍🏽","👨‍👩‍👧‍👦","😂 😂","🇮🇹"]{assert!(emoji_only(t),"{t}")}
   for t in ["","ciao 😂","sì","?","20","a che ora? 😊"]{assert!(!emoji_only(t),"{t}")}
 }
 #[test]fn voice_must_have_actual_evidence(){
   assert!(!usable_voice(&json!({"interpretation":"[UNINTELLIGIBLE]"})));
   assert!(!usable_voice(&json!({"status":"unavailable","interpretation":"placeholder"})));
   assert!(!usable_voice(&json!({"message_id":"voice"})));
   assert!(usable_voice(&json!({"interpretation":"Ci vediamo alle otto"})));
   let ctx=json!({"messages":[{"id":"text","timestamp_ms":"100000","is_from_me":false,"media_type":""},{"id":"voice","timestamp_ms":"70000","is_from_me":false,"media_type":"ptt"},{"id":"sticker","timestamp_ms":"69000","is_from_me":false,"media_type":"sticker"},{"id":"owner","timestamp_ms":"68000","is_from_me":true,"media_type":""},{"id":"old","timestamp_ms":"67000","is_from_me":false,"media_type":"voice"}]});
   assert_eq!(required_voices(&ctx,100000,50000),vec!["voice"]);
   assert_eq!(recent_attachments(&ctx,100000,50000),vec!["voice"]);
 }
}

#[cfg(test)]mod group_autopilot_tests{use super::*;
#[test]fn groups_require_exact_text_only_opt_in(){let t=now();let job=Job{chat:"123@g.us".into(),id:"a".into(),timestamp_ms:t};let mut p=json!({"confirmed_by_user":true,"paused":false,"mode":"automatic","scope":GROUP_SCOPE,"allow_freeform":true,"activated_ms":t-1000});assert!(eligible(&p,&job));p["scope"]=json!("any");assert!(!eligible(&p,&job));p["scope"]=json!(GROUP_SCOPE);p["media_enabled"]=json!(true);assert!(!eligible(&p,&job));}
}

#[cfg(test)]mod group_address_tests{use super::*;
 #[test]fn device_and_namespace_variants_match_only_the_authenticated_account(){
    let owners=vec!["12345:8@lid".to_owned(),"67890:3@s.whatsapp.net".to_owned()];
    assert!(owner_identity_matches("12345@lid",&owners));
    assert!(owner_identity_matches("12345:2@hosted.lid",&owners));
    assert!(owner_identity_matches("67890@c.us",&owners));
    assert!(!owner_identity_matches("12345@s.whatsapp.net",&owners));
    assert!(!owner_identity_matches("12345@g.us",&owners));
    assert_eq!(group_addressed("ciao",&["12345@lid".into()],false,&owners),"protocol_match");
    assert_eq!(group_addressed("ciao",&[],true,&owners),"quote_match");
    assert_eq!(group_addressed("ciao @12345 stasera?",&[],false,&owners),"rendered_match");
    assert_eq!(group_addressed("@123450 stasera?",&[],false,&owners),"not_addressed");
    assert_eq!(group_addressed("a@12345", &[],false,&owners),"not_addressed");
    assert_eq!(group_addressed("@12345abc", &[],false,&owners),"not_addressed");
    assert_eq!(group_addressed("@12345@g.us", &[],false,&owners),"not_addressed");
    assert_eq!(group_addressed("@12345",&[],false,&[]),"no_identity");
 }
}


#[cfg(test)]mod v17_credential_review_tests{
 use super::*;
 #[test]fn credential_review_never_contains_dispatchable_content(){
  assert!(credential_media(&json!([{"interpretation":"codice di recupero fixture"}])));
  assert!(!credential_media(&json!([{"interpretation":"ci vediamo domani"}])));
  let r=credential_review();assert_eq!(r["decision"],"needs_owner");assert_eq!(r["reply"],"");assert_eq!(r["provider_calls"],0);assert!(r["messages"].as_array().unwrap().is_empty());
 }
}

#[cfg(test)]mod group_ingress_gate_tests{use super::*;
#[test]fn separates_disabled_autopilot_from_non_text_group_input(){
 assert_eq!(group_ingress_gate(false,true),Some("disabled"));
 assert_eq!(group_ingress_gate(false,false),Some("disabled"));
 assert_eq!(group_ingress_gate(true,false),Some("non_text"));
 assert_eq!(group_ingress_gate(true,true),None);
}}
