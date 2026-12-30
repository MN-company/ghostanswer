//! Direct Google Decisions API. Model output is evidence, never permission.
use crate::store::Store;
use anyhow::{Context,Result,ensure};
use serde_json::{Value,json};
use std::time::Duration;
use diesel::{RunQueryDsl,sql_query,QueryableByName,sql_types::{Text,BigInt}};
use std::sync::atomic::{AtomicBool,AtomicU64,Ordering};
pub const MODEL:&str="gemini-decision-1";
const URL:&str="https://generativelanguage.googleapis.com/v1beta/decisions";
static CALLS:AtomicU64=AtomicU64::new(0);
static VALID:AtomicU64=AtomicU64::new(0);
static INPUT_TOKENS:AtomicU64=AtomicU64::new(0);
static QUALIFIED:AtomicBool=AtomicBool::new(false);
pub fn configured()->bool{crate::config::google()}
pub fn enabled()->bool{configured()&&QUALIFIED.load(Ordering::Acquire)}
pub fn status()->Value{json!({"enabled":enabled(),"configured":configured(),"startup_probe_passed":QUALIFIED.load(Ordering::Acquire),"model":MODEL,"direct_google":true,"calls":CALLS.load(Ordering::Relaxed),"valid_responses":VALID.load(Ordering::Relaxed),"reported_input_tokens":INPUT_TOKENS.load(Ordering::Relaxed),"scope":"current_process","actual_billing_verified":false})}
pub fn init(c:&mut diesel::SqliteConnection)->Result<()>{
 sql_query("CREATE TABLE IF NOT EXISTS v16_decision_usage(day TEXT NOT NULL,kind TEXT NOT NULL,requests INTEGER NOT NULL,questions INTEGER NOT NULL,valid INTEGER NOT NULL,input_tokens INTEGER NOT NULL,unknown_usage INTEGER NOT NULL,PRIMARY KEY(day,kind))").execute(c)?;
 Ok(())
}
fn meter(st:&Store,day:&str,kind:&str,calls:i64,questions:i64,valid:i64,tokens:i64,unknown:i64)->Result<()>{
 let mut c=st.0.lock()?;
 sql_query("INSERT INTO v16_decision_usage(day,kind,requests,questions,valid,input_tokens,unknown_usage) VALUES(?,?,?,?,?,?,?) ON CONFLICT(day,kind) DO UPDATE SET requests=requests+excluded.requests,questions=questions+excluded.questions,valid=valid+excluded.valid,input_tokens=input_tokens+excluded.input_tokens,unknown_usage=unknown_usage+excluded.unknown_usage")
 .bind::<Text,_>(day).bind::<Text,_>(kind).bind::<BigInt,_>(calls).bind::<BigInt,_>(questions).bind::<BigInt,_>(valid).bind::<BigInt,_>(tokens).bind::<BigInt,_>(unknown).execute(&mut *c)?;
 Ok(())
}
pub fn usage(st:&Store)->Result<Value>{
 #[derive(QueryableByName)]struct Row{#[diesel(sql_type=Text)]day:String,#[diesel(sql_type=Text)]kind:String,#[diesel(sql_type=BigInt)]requests:i64,#[diesel(sql_type=BigInt)]questions:i64,#[diesel(sql_type=BigInt)]valid:i64,#[diesel(sql_type=BigInt)]input_tokens:i64,#[diesel(sql_type=BigInt)]unknown_usage:i64}
 let mut c=st.read()?;
 let rows=sql_query("SELECT day,kind,requests,questions,valid,input_tokens,unknown_usage FROM v16_decision_usage WHERE day>=date('now','-29 days') ORDER BY day DESC,kind").load::<Row>(&mut *c)?;
 let requests=rows.iter().map(|r|r.requests).sum::<i64>();let questions=rows.iter().map(|r|r.questions).sum::<i64>();let tokens=rows.iter().map(|r|r.input_tokens).sum::<i64>();
 Ok(json!({"window_days":30,"requests":requests,"questions":questions,"reported_input_tokens":tokens,"estimated_usd":tokens as f64*0.0000001,"unknown_usage":rows.iter().map(|r|r.unknown_usage).sum::<i64>(),"actual_billing_verified":false,"by_day_kind":rows.into_iter().map(|r|json!({"day":r.day,"kind":r.kind,"requests":r.requests,"questions":r.questions,"valid":r.valid,"input_tokens":r.input_tokens,"unknown_usage":r.unknown_usage})).collect::<Vec<_>>()}))
}
pub fn noul(instructions:&str)->Value{json!({"type":"noul","instructions":instructions})}
fn probability(v:&Value)->Result<f64>{v.as_f64().filter(|n|(0.0..=1.0).contains(n)).context("provider_invalid_decision")}
fn validate(questions:&Value,response:&Value)->Result<()>{
 let qs=questions.as_object().context("provider_invalid_decision")?;
 let answers=response["answers"].as_object().context("provider_invalid_decision")?;
 ensure!(answers.len()==qs.len(),"provider_invalid_decision");
 for (id,q) in qs{
  let a=answers.get(id).context("provider_invalid_decision")?;
  ensure!(a["type"]==q["type"],"provider_invalid_decision");probability(&a["confidence"])?;
  probability(&a["noul"])?;
 }
 Ok(())
}
pub async fn evaluate(st:&Store,kind:&str,input:&Value,questions:Value,timeout:Duration)->Result<Value>{
 evaluate_inner(st,kind,input,questions,timeout,false).await
}
async fn evaluate_inner(st:&Store,kind:&str,input:&Value,questions:Value,timeout:Duration,recovery:bool)->Result<Value>{
 ensure!(configured()&&(enabled()||kind=="decision_startup_probe"||recovery),"provider_configuration");
 let input=input.to_string();
 ensure!(input.len()<=100_000&&questions.as_object().is_some_and(|q|!q.is_empty()&&q.len()<=64),"provider_configuration");
 let key=crate::credentials::var("GEMINI_API_KEY").context("provider_configuration")?;
 ensure!(timeout>=Duration::from_secs(1),"provider_timeout");
 let permit=if recovery{crate::provider_circuit::Permit::acquire_recovery(MODEL)?}else{crate::provider_circuit::Permit::acquire(MODEL)?};
 let attempt=st.provider_reserve_model(kind,Some(MODEL),1).context("provider_budget")?;
 let day=chrono::Utc::now().format("%Y-%m-%d").to_string();
 meter(st,&day,kind,1,questions.as_object().map_or(0,|q|q.len()) as i64,0,0,1)?;
 CALLS.fetch_add(1,Ordering::Relaxed);
 let mut reported:Option<u64>=None;
 let started=std::time::Instant::now();let mut metered=false;
 let result:Result<Value>=async{
  let response=crate::provider_http::client()?.post(URL).header("x-goog-api-key",key).timeout(timeout.min(Duration::from_secs(8))).json(&json!({"model":MODEL,"input":input,"questions":questions})).send().await.map_err(|e|anyhow::anyhow!(crate::provider_http::request_reason(&e)))?;
  let value=crate::provider_http::bounded_json(response).await?;
  crate::provider_budget::record(st,MODEL,kind,Some(&value),started.elapsed().as_millis() as u64);metered=true;
  reported=value["usage"]["total_input_tokens"].as_u64();
  if let Some(n)=reported{INPUT_TOKENS.fetch_add(n,Ordering::Relaxed);}
  validate(&questions,&value)?;
  if recovery{ensure!(probe_passed(&value["answers"]),"provider_invalid_decision");}
  VALID.fetch_add(1,Ordering::Relaxed);
  Ok(value["answers"].clone())
 }.await;
 if !metered{crate::provider_budget::record(st,MODEL,kind,None,started.elapsed().as_millis() as u64);}
 permit.finish(match &result{Ok(_)=>crate::provider_circuit::Outcome::Success,Err(e)=>crate::provider_circuit::classify(&e.to_string())});
 let _=meter(st,&day,kind,0,0,if result.is_ok(){1}else{0},reported.unwrap_or(0).min(i64::MAX as u64) as i64,if reported.is_some(){-1}else{0});
 crate::cost_ledger::settle(st,&attempt,reported.map(crate::cost_ledger::decision_cost))?;
 result
}
/// Only yes or no questions are ever asked: a true one and a false one are enough to know it works.
fn probe_questions()->Value{json!({"red":noul("Is the apple red?"),"blue":noul("Is the apple blue?")})}
fn probe_passed(a:&Value)->bool{yes(&a["red"])&&no(&a["blue"])}
pub async fn qualify_startup(st:&Store){
 QUALIFIED.store(false,Ordering::Release);
 if !configured(){return}
 // One synthetic request, no account data, no dispatch. The guardian asks again when it fails.
 let outcome=evaluate_inner(st,"decision_startup_probe",&json!("A red apple is red."),probe_questions(),Duration::from_secs(8),false).await;
 let ok=outcome.is_ok_and(|a|probe_passed(&a));
 QUALIFIED.store(ok,Ordering::Release);
 println!("v16_decision_startup_probe qualified={ok}");
}
pub async fn recovery_probe(st:&Store)->Result<Value>{
 let start=std::time::Instant::now();
 let a=evaluate_inner(st,"guardian_provider_probe",&json!("A red apple is red."),probe_questions(),Duration::from_secs(8),true).await?;
 ensure!(probe_passed(&a),"provider_invalid_decision");
 QUALIFIED.store(true,Ordering::Release);
 Ok(json!({"ok":true,"model":MODEL,"role":"decision","synthetic":true,"latency_ms":start.elapsed().as_millis() as u64}))
}
pub fn yes(a:&Value)->bool{a["confidence"].as_f64().unwrap_or(0.0)>=0.80&&a["noul"].as_f64().unwrap_or(0.0)>=0.80}
pub fn no(a:&Value)->bool{a["confidence"].as_f64().unwrap_or(0.0)>=0.85&&a["noul"].as_f64().unwrap_or(1.0)<=0.15}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn an_answer_outside_the_contract_is_refused(){
  let q=json!({"a":noul("ok?")});
  let v=|a:Value|json!({"answers":{"a":a}});
  assert!(validate(&q,&v(json!({"type":"noul","noul":0.9,"confidence":0.95}))).is_ok());
  for bad in [json!({"type":"choice","choice":"send_money","confidence":0.95}),json!({"type":"noul","noul":1.4,"confidence":0.95}),json!({"type":"noul","noul":0.9})]{assert!(validate(&q,&v(bad)).is_err());}
  assert!(validate(&q,&json!({"answers":{}})).is_err());
 }
 #[test]fn uncertain_never_counts_as_positive_or_negative(){let a=json!({"noul":0.50,"confidence":0.50});assert!(!yes(&a)&&!no(&a));}
}

#[cfg(test)]mod security_probe_tests{use super::*;#[test]fn the_probe_needs_a_clear_yes_and_a_clear_no(){
 let mut a=json!({"red":{"confidence":0.99,"noul":0.99},"blue":{"confidence":0.99,"noul":0.01}});assert!(probe_passed(&a));
 a["blue"]["noul"]=json!(0.9);assert!(!probe_passed(&a));assert!(!probe_passed(&json!({"red":{"confidence":0.99,"noul":0.99}})));
}}
