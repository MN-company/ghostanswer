//! Shared HTTPS transport to the AI providers: reuse connections, not credentials or payloads.
//! OpenRouter does all the work; Google keeps only the decisions and the live calls.
use anyhow::Result;
use reqwest::Client;
use std::{sync::OnceLock,time::Duration};
static HTTP:OnceLock<Client>=OnceLock::new();
// A temporary construction error must not poison the transport forever.
fn cached<T:Clone>(slot:&OnceLock<T>,build:impl FnOnce()->Result<T>)->Result<T>{
    if let Some(value)=slot.get(){return Ok(value.clone())}
    let value=build()?;
    Ok(slot.get_or_init(||value).clone())
}
pub fn client()->Result<Client>{
    cached(&HTTP,||Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(3)).timeout(Duration::from_secs(25)).pool_max_idle_per_host(4).pool_idle_timeout(Duration::from_secs(90)).build().map_err(|_|anyhow::anyhow!("provider client unavailable")))
}
#[cfg(test)]mod cache_tests{
    use super::*;
    #[test]fn transient_initialization_failure_can_recover(){
        let slot=OnceLock::<u32>::new();
        assert!(cached(&slot,||Err(anyhow::anyhow!("temporary"))).is_err());
        assert!(slot.get().is_none());
        assert_eq!(cached(&slot,||Ok(7)).unwrap(),7);
        assert_eq!(cached(&slot,||panic!("must reuse successful client")).unwrap(),7);
    }
}

use serde_json::{Value,json};
pub fn generation_config(structured:bool)->Value{
    // Thinking tokens count against the output cap. Keep sufficient room
    // for the actual reply.
    let mut cfg=json!({"maxOutputTokens":4096});
    if structured{cfg["responseMimeType"]=json!("application/json");cfg["responseSchema"]=json!({"type":"OBJECT","properties":{"decision":{"type":"STRING","enum":["reply","skip","react","sticker","needs_owner"]},"reply":{"type":"STRING"},"reason":{"type":"STRING","enum":["in_scope","clarification","outside_scope","no_response_needed","sensitive_or_action","uncertain","media_unavailable"]}},"required":["decision","reply","reason"]});}
    cfg
}
pub fn http_reason(code:u16)->&'static str{match code{401|403=>"provider_auth",429=>"provider_rate_limit",400|404|422=>"provider_configuration",500..=599=>"provider_unavailable",_=>"provider_http_error"}}
pub fn candidate_text(v:&Value)->Result<String>{
    use anyhow::{ensure,bail};
    if v["promptFeedback"]["blockReason"].is_string(){bail!("provider_safety_block")}
    let c=&v["candidates"][0];
    match c["finishReason"].as_str(){
        Some("MAX_TOKENS")=>bail!("provider_output_limit"),
        Some("STOP")|None=>{},
        Some("SAFETY"|"BLOCKLIST"|"PROHIBITED_CONTENT"|"SPII"|"RECITATION")=>bail!("provider_safety_block"),
        _=>bail!("provider_incomplete"),
    }
    let text=c["content"]["parts"].as_array().into_iter().flatten().filter(|p|p["thought"]!=true).filter_map(|p|p["text"].as_str()).collect::<Vec<_>>().join("");
    ensure!(!text.trim().is_empty(),"provider_empty_output");Ok(text)
}
// Bound all buffered provider JSON responses, including chunked responses.
// The limit is for decoded HTTP bytes, not generated tokens or billing.
pub const JSON_RESPONSE_LIMIT:usize=256_000;
pub async fn bounded_json(mut r:reqwest::Response)->Result<Value>{
    use anyhow::ensure;
    ensure!(r.status().is_success(),http_reason(r.status().as_u16()));
    ensure!(r.content_length().is_none_or(|n|n<=JSON_RESPONSE_LIMIT as u64),"provider_response_too_large");
    let mut body=Vec::new();
    while let Some(chunk)=r.chunk().await.map_err(|e|anyhow::anyhow!(request_reason(&e)))?{
        append_bounded(&mut body,&chunk)?;
    }
    serde_json::from_slice(&body).map_err(|_|anyhow::anyhow!("provider_invalid_json"))
}
/// The economical text model, also for questions a call hands over in writing.
pub const TEXT_MODEL:&str="deepseek/deepseek-v4.1-flash-1214";
/// Sees photos, stickers and videos, and answers when the text model cannot.
pub const VISION_MODEL:&str="meta/muse-ember-1.1";
const SPEECH_MODEL:&str="openai/whisper-large-v3";
const MODELS:[&str;2]=[TEXT_MODEL,VISION_MODEL];
fn google(model:&str)->bool{model.starts_with("gemini-")}
fn key_name(model:&str)->&'static str{if google(model){"GEMINI_API_KEY"}else{"OPENROUTER_API_KEY"}}
/// Only hosts that keep nothing and do not train on what they receive.
pub fn private_hosts()->Value{json!({"zdr":true,"data_collection":"deny"})}
fn json_schema(v:&Value)->Value{
    match v{
        Value::Object(o)=>{
            let mut out=o.iter().filter(|(k,_)|*k!="propertyOrdering").map(|(k,x)|(k.clone(),match (k.as_str(),x.as_str()){("type",Some(t))=>json!(t.to_ascii_lowercase()),_=>json_schema(x)})).collect::<serde_json::Map<_,_>>();
            if out.get("type").is_some_and(|t|t=="object"){out.insert("additionalProperties".into(),json!(false));}
            Value::Object(out)
        }
        Value::Array(a)=>Value::Array(a.iter().map(json_schema).collect()),
        _=>v.clone()
    }
}
/// The request callers write, in OpenRouter's words.
fn openrouter_body(model:&str,body:&Value)->Result<Value>{
    use anyhow::Context;
    // Every caller writes one turn: refuse more rather than lose them.
    anyhow::ensure!(body["contents"].as_array().is_some_and(|c|c.len()==1),"provider_configuration");
    let content=|v:&Value|->Result<Vec<Value>>{
        v["parts"].as_array().into_iter().flatten().map(|p|{
            if let Some(t)=p["text"].as_str(){return Ok(json!({"type":"text","text":t}))}
            let (mime,data)=(p["inlineData"]["mimeType"].as_str().context("provider_configuration")?,p["inlineData"]["data"].as_str().context("provider_configuration")?);
            let kind=if mime.starts_with("image/"){"image_url"}else if mime.starts_with("video/"){"video_url"}else{anyhow::bail!("provider_configuration")};
            Ok(json!({"type":kind,(kind):{"url":format!("data:{mime};base64,{data}")}}))
        }).collect()
    };
    let mut system=content(&body["systemInstruction"])?.iter().filter_map(|p|p["text"].as_str()).collect::<Vec<_>>().join("\n");
    let user=content(&body["contents"][0])?;
    anyhow::ensure!(!user.is_empty(),"provider_configuration");
    let cfg=&body["generationConfig"];
    // Thinking counts against the cap, so a caller's short cap would cut the answer.
    let mut out=json!({"model":model,"max_tokens":cfg["maxOutputTokens"].as_u64().unwrap_or(4096).max(4096),"reasoning":{"effort":"low"},"stream":false,"provider":private_hosts()});
    out["provider"]["require_parameters"]=json!(true);
    // Only the open model is served in cut-down versions.
    if model==TEXT_MODEL{out["provider"]["quantizations"]=json!(["fp8","mxfp8","fp16","bf16","fp32"]);}
    out["provider"]["max_price"]=json!({"prompt":0.3,"completion":0.9});
    if body["webSearch"]==true{out["tools"]=json!([{"type":"openrouter:web_search","parameters":{"engine":"parallel","mode":"fast","max_results":5,"max_uses":2}}]);}
    if cfg["responseSchema"].is_object(){
        let schema=json_schema(&cfg["responseSchema"]);
        system+=&format!("\n\nReturn only one JSON object that follows this schema: {schema}");
        out["response_format"]=json!({"type":"json_schema","json_schema":{"name":"answer","strict":false,"schema":schema}});
    }else if cfg["responseMimeType"]=="application/json"{out["response_format"]=json!({"type":"json_object"});}
    let mut messages=vec![];
    if !system.trim().is_empty(){messages.push(json!({"role":"system","content":system.trim()}))}
    messages.push(json!({"role":"user","content":user}));
    out["messages"]=json!(messages);Ok(out)
}
/// OpenRouter's answer in the shape callers read, so there is one reader and one meter.
fn openrouter_answer(v:&Value)->Result<Value>{
    let c=&v["choices"][0];
    if c["error"].is_object(){anyhow::bail!("provider_unavailable")}
    let finish=match c["finish_reason"].as_str(){Some("stop")=>"STOP",Some("length")=>"MAX_TOKENS",Some("content_filter")=>"SAFETY",_=>"OTHER"};
    let u=&v["usage"];let n=|x:&Value|x.as_u64().unwrap_or(0);
    let thinking=n(&u["completion_tokens_details"]["reasoning_tokens"]);
    let mut out=json!({"candidates":[{"finishReason":finish,"content":{"parts":[{"text":c["message"]["content"].as_str().unwrap_or("")}]}}]});
    let sources=c["message"]["annotations"].as_array().into_iter().flatten().filter(|a|a["type"]=="url_citation").map(|a|{let s=&a["url_citation"];json!({"web":{"title":if s["title"].as_str().is_some_and(|t|!t.trim().is_empty()){&s["title"]}else{&s["url"]}}})}).collect::<Vec<_>>();
    if !sources.is_empty(){out["candidates"][0]["groundingMetadata"]=json!({"groundingChunks":sources});}
    if u["prompt_tokens"].is_u64(){out["usageMetadata"]=json!({"promptTokenCount":n(&u["prompt_tokens"]),"candidatesTokenCount":n(&u["completion_tokens"]).saturating_sub(thinking),"thoughtsTokenCount":thinking,"cachedContentTokenCount":n(&u["prompt_tokens_details"]["cached_tokens"]),"totalTokenCount":n(&u["prompt_tokens"])+n(&u["completion_tokens"])});}
    Ok(out)
}
/// A refusal of one model or an empty host is a reason to try the spare one.
fn openrouter_reason(code:u16)->&'static str{match code{403=>"provider_configuration",402=>"provider_unavailable",408=>"provider_timeout",c=>http_reason(c)}}
fn reported_cost(v:&Value)->Option<i64>{v["usage"]["cost"].as_f64().filter(|c|c.is_finite()&&(0.0..=100.0).contains(c)).map(|c|(c*1e6).ceil() as i64)}
/// One OpenRouter request: the raw answer and, when it says so, the cost in
/// millionths of a dollar.
pub(crate) async fn post(path:&str,body:&Value,timeout:Duration)->Result<(Value,Option<i64>)>{
    use anyhow::Context;
    let key=crate::credentials::var("OPENROUTER_API_KEY").context("provider_configuration")?;
    let r=client()?.post(format!("https://openrouter.ai/api/v1/{path}")).bearer_auth(key).timeout(timeout).json(body).send().await.map_err(|e|anyhow::anyhow!(request_reason(&e)))?;
    anyhow::ensure!(r.status().is_success(),openrouter_reason(r.status().as_u16()));
    let v=bounded_json(r).await?;
    if v["error"].is_object(){anyhow::bail!(openrouter_reason(v["error"]["code"].as_u64().unwrap_or(500) as u16))}
    let cost=reported_cost(&v);Ok((v,cost))
}
/// One written answer from `model`, without breaker, budget or meter.
pub async fn send(model:&str,body:&Value,timeout:Duration)->Result<(Value,Option<i64>)>{
    let (v,cost)=post("chat/completions",&openrouter_body(model,body)?,timeout).await?;
    Ok((openrouter_answer(&v)?,cost))
}
/// A request inside the budget and on the meter.
pub(crate) async fn counted(st:&crate::store::Store,model:&str,kind:&str,request:impl std::future::Future<Output=Result<(Value,Option<i64>)>>)->Result<Value>{
    use anyhow::Context;
    let attempt=st.provider_reserve_model(kind,Some(model),1).context("provider_budget")?;
    let started=std::time::Instant::now();
    let result=request.await;
    crate::provider_budget::record(st,model,kind,result.as_ref().ok().map(|r|&r.0),started.elapsed().as_millis() as u64);
    crate::cost_ledger::reconcile(st,attempt.as_deref(),result.as_ref().ok().and_then(|r|r.1))?;
    result.map(|r|r.0)
}
/// The same behind the circuit breaker.
async fn metered(st:&crate::store::Store,model:&str,kind:&str,request:impl std::future::Future<Output=Result<(Value,Option<i64>)>>)->Result<Value>{
    let permit=super::provider_circuit::Permit::acquire(model)?;
    let result=counted(st,model,kind,request).await;
    permit.finish(match &result{Ok(_)=>super::provider_circuit::Outcome::Success,Err(e)=>super::provider_circuit::classify(&e.to_string())});
    result
}
pub async fn generate(st:&crate::store::Store,model:&str,kind:&str,body:&Value,timeout:Duration)->Result<Value>{
    metered(st,model,kind,send(model,body,timeout)).await
}
/// What a voice note says, in its own language. Silence is an empty text.
pub async fn transcribe(st:&crate::store::Store,mime:&str,audio:&str)->Result<String>{
    use anyhow::Context;
    let format=match mime{"audio/ogg"=>"ogg","audio/mp4"=>"m4a",_=>anyhow::bail!("media_unsupported_mime")};
    let body=json!({"model":SPEECH_MODEL,"input_audio":{"data":audio,"format":format},"temperature":0,"provider":private_hosts()});
    let v=metered(st,SPEECH_MODEL,"audio_transcription",post("audio/transcriptions",&body,Duration::from_secs(40))).await?;
    Ok(v["text"].as_str().context("provider_invalid_json")?.trim().to_owned())
}
pub async fn embedding(st:&crate::store::Store,kind:&str,body:&Value,timeout:Duration)->Result<Value>{
    metered(st,body["model"].as_str().unwrap_or(""),kind,post("embeddings",body,timeout)).await
}
/// Background extraction and review of memories, with a longer timeout than chat.
pub async fn memory_text(st:&crate::store::Store,model:&str,request:&Value)->Result<String>{
    candidate_text(&generate(st,model,"memory_backfill",request,Duration::from_secs(60)).await?)
}
fn append_bounded(body:&mut Vec<u8>,chunk:&[u8])->Result<()>{
    anyhow::ensure!(body.len().saturating_add(chunk.len())<=JSON_RESPONSE_LIMIT,"provider_response_too_large");
    body.extend_from_slice(chunk);Ok(())
}
#[cfg(test)]mod bounded_tests{
    use super::*;
    #[test]fn rejects_oversized_chunks_without_extending_buffer(){
        let mut b=vec![0;JSON_RESPONSE_LIMIT-1];
        append_bounded(&mut b,b"x").unwrap();
        assert_eq!(b.len(),JSON_RESPONSE_LIMIT);
        assert!(append_bounded(&mut b,b"x").is_err());
        assert_eq!(b.len(),JSON_RESPONSE_LIMIT);
    }
}
pub fn retryable(reason:&str)->bool{matches!(reason,"provider_timeout"|"provider_transport"|"provider_rate_limit"|"provider_unavailable"|"provider_output_limit"|"provider_empty_output"|"provider_invalid_json"|"provider_invalid_decision"|"provider_incomplete")}
#[cfg(test)]mod response_tests{use super::*;
 #[test]fn thought_parts_and_truncation_are_not_replies(){
    assert_eq!(candidate_text(&json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"hidden"},{"text":"Ciao"}]}}]})).unwrap(),"Ciao");
    assert_eq!(candidate_text(&json!({"candidates":[{"finishReason":"MAX_TOKENS","content":{"parts":[{"text":"partial"}]}}]})).unwrap_err().to_string(),"provider_output_limit");
    assert_eq!(candidate_text(&json!({"promptFeedback":{"blockReason":"SAFETY"}})).unwrap_err().to_string(),"provider_safety_block");
    assert!(!retryable("provider_auth"));assert!(retryable("provider_output_limit"));
    assert_eq!(generation_config(true)["responseSchema"]["type"],"OBJECT");
 }
}

// Expose model identifiers only, never provider credentials or arbitrary env values.
fn safe_model_name(raw:&str)->Option<&str>{if MODELS.contains(&raw){return Some(raw)}let v=raw.strip_prefix("models/").unwrap_or(raw);if v.starts_with("gemini-")&&v.len()<=100&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'.'||b==b'_'){Some(v)}else{None}}
const ROLES:[&str;7]=["text","fallback","media","learning","reasoning","search","live"];
fn defaults()->Value{
    let live=std::env::var("GEMINI_LIVE_MODEL").ok().filter(|m|compatible("live",m)).unwrap_or_else(||"gemini-3.8-live".into());
    json!({"text":TEXT_MODEL,"fallback":VISION_MODEL,"media":VISION_MODEL,"learning":TEXT_MODEL,"reasoning":TEXT_MODEL,"search":TEXT_MODEL,"live":live})
}
fn compatible(role:&str,model:&str)->bool{match role{
    "live"=>safe_model_name(model)==Some(model)&&google(model)&&model.contains("live")&&!model.contains("tts"),
    "media"=>model==VISION_MODEL,
    _=>MODELS.contains(&model)
}}
fn merge_settings(mut current:Value,changes:&Value)->Result<Value>{
    use anyhow::ensure;
    let fields=changes.as_object().ok_or_else(||anyhow::anyhow!("model_selection_invalid"))?;
    ensure!(!fields.is_empty()&&fields.len()<=ROLES.len(),"model_selection_invalid");
    for(role,model)in fields{
        let name=model.as_str().ok_or_else(||anyhow::anyhow!("model_selection_invalid"))?;
        ensure!(ROLES.contains(&role.as_str())&&compatible(role,name),"model_selection_invalid");
        current[role]=json!(name);
    }
    ensure!(current["text"]!=current["fallback"],"model_fallback_same");Ok(current)
}
/// A saved choice that the role no longer accepts gives way to the default.
fn selected(st:&crate::store::Store)->Result<Value>{
    let saved=st.dash_setting("gemini_model_selection")?;
    let mut v=defaults();
    for role in ROLES{if let Some(name)=saved[role].as_str().filter(|m|compatible(role,m)){v[role]=json!(name);}}
    if v["fallback"]==v["text"]{v["fallback"]=json!(if v["text"]==TEXT_MODEL{VISION_MODEL}else{TEXT_MODEL});}
    Ok(v)
}
pub fn selected_model(st:&crate::store::Store,role:&str)->Result<String>{selected(st)?[role].as_str().map(str::to_owned).ok_or_else(||anyhow::anyhow!("provider_configuration"))}
pub fn text_model(st:&crate::store::Store)->Result<String>{selected_model(st,"text")}
pub fn expert_model(st:&crate::store::Store,search:bool)->Result<String>{selected_model(st,if search{"search"}else{"reasoning"})}
pub fn text_attempt_models(st:&crate::store::Store)->Result<Vec<String>>{let v=selected(st)?;let mut result=vec![v["text"].as_str().ok_or_else(||anyhow::anyhow!("provider_configuration"))?.to_owned()];let fallback=v["fallback"].as_str().ok_or_else(||anyhow::anyhow!("provider_configuration"))?;if !result.iter().any(|m|m==fallback){result.push(fallback.to_owned())}Ok(result)}
// Preserve the reviewed list, but never let a cost-table tie, latency, or
// subjective complexity label put the spare model first.
fn economy_order(mut names:Vec<String>)->Vec<String>{
    names.sort_by_key(|m|m!=TEXT_MODEL);
    names
}
pub fn routed_text_models(st:&crate::store::Store,kind:&str)->Result<Vec<String>>{
    use crate::cost_router::{Model,Task};
    let names=text_attempt_models(st)?;
    let Some((budget,costs))=st.v18_route_snapshot(kind,&names)?else{return Ok(economy_order(names))};
    let tests=st.dash_setting("gemini_model_tests")?;
    let circuit=crate::provider_circuit::status();
    let now=chrono::Utc::now().timestamp();
    let candidates=names.iter().zip(costs).map(|(name,cost)|{
        let record=["text","fallback"].iter().filter_map(|role|tests.get(*role)).find(|v|v["model"]==name.as_str()&&v["ok"]==true&&v["credential_revision"].as_i64()==Some(crate::credentials::revision(key_name(name)))&&v["at"].as_i64().is_some_and(|t|t<=now&&now-t<=30*86400));
        let available=!circuit["models"].as_array().into_iter().flatten().any(|v|v["model"]==name.as_str()&&matches!(v["state"].as_str(),Some("open"|"half_open")));
        Model{id:name.as_str(),tasks:&[Task::Text],qualified:record.is_some(),available,privacy_approved:true,max_cost_micros:cost,latency_ms:record.and_then(|v|v["latency_ms"].as_u64()).unwrap_or(u64::MAX)}
    }).collect::<Vec<_>>();
    let mut remaining=candidates;let mut ordered=Vec::new();
    while let Some(m)=crate::cost_router::route(Task::Text,&remaining,budget,false){let id=m.id.to_owned();ordered.push(id.clone());remaining.retain(|v|v.id!=id.as_str());}
    Ok(economy_order(ordered))
}
pub fn model_status(st:&crate::store::Store)->Value{let v=selected(st).unwrap_or(Value::Null);json!({"text":v["text"],"text_attempt_models":text_attempt_models(st).ok(),"media":v["media"],"learning":v["learning"],"voice_reasoning":v["reasoning"],"voice_search":v["search"],"live":v["live"],"embedding":crate::semantic::MODEL,"speech":SPEECH_MODEL,"text_request_timeout_ms":12000,"generation_routing":"economy_first","complexity_promotes_model":false,"same_model_repair":true,"memory_interactive_fallback":false,"configuration_only":true,"decisions":crate::gemini_decisions::status()})}
pub fn model_settings(st:&crate::store::Store)->Result<Value>{
    let config=selected(st)?;let catalog=st.dash_setting("gemini_model_catalog")?;
    let mut options=json!({});
    for role in ROLES{
        let mut list=if role=="live"{catalog["models"].as_array().into_iter().flatten().filter_map(|v|v["name"].as_str()).filter(|m|compatible(role,m)).map(str::to_owned).collect::<Vec<_>>()}else{MODELS.iter().filter(|m|compatible(role,m)).map(|m|m.to_string()).collect()};
        if let Some(m)=config[role].as_str(){if !list.iter().any(|v|v==m){list.push(m.to_owned())}}
        options[role]=json!(list);
    }
    Ok(json!({"selection":config,"options":options,"catalog_checked_at":catalog["checked_at"],"last_test":st.dash_setting("gemini_model_tests")?,"embedding":crate::semantic::MODEL,"speech":SPEECH_MODEL,"applies_to":"next_request","credentials_exposed":false}))
}
/// The voice models Google offers for calls; the others are chosen here.
pub async fn refresh_model_catalog(st:&crate::store::Store)->Result<Value>{
    use anyhow::{Context,ensure};
    let key=crate::credentials::var("GEMINI_API_KEY").context("provider_auth")?;let client=client()?;
    let mut token=String::new();let mut result=Vec::new();
    for _ in 0..5{
        let attempt=st.provider_reserve_tracked("model_catalog",1)?;
        let mut request=client.get("https://generativelanguage.googleapis.com/v1beta/models").header("x-goog-api-key",&key).query(&[("pageSize","100")]).timeout(Duration::from_secs(8));
        if !token.is_empty(){request=request.query(&[("pageToken",&token)]);}
        let started=std::time::Instant::now();let response=async{bounded_json(request.send().await.map_err(|e|anyhow::anyhow!(request_reason(&e)))?).await}.await;
        crate::provider_budget::record(st,"catalog","model_catalog",response.as_ref().ok(),started.elapsed().as_millis() as u64);crate::cost_ledger::reconcile(st,attempt.as_deref(),None)?;let v=response?;
        for entry in v["models"].as_array().into_iter().flatten(){
            let Some(name)=entry["name"].as_str().and_then(safe_model_name)else{continue};
            if compatible("live",name)&&entry["supportedGenerationMethods"].as_array().is_some_and(|a|a.iter().any(|v|v=="bidiGenerateContent")){result.push(json!({"name":name}));}
        }
        token=v["nextPageToken"].as_str().unwrap_or("").to_owned();if token.is_empty(){break}
    }
    ensure!(token.is_empty(),"provider_catalog_incomplete");
    st.dash_save("gemini_model_catalog",&json!({"models":result,"checked_at":chrono::Utc::now().timestamp()}))?;model_settings(st)
}
async fn probe_text(st:&crate::store::Store,role:&str,model:&str,kind:&str)->Result<Value>{
    use anyhow::{Context,ensure};
    let structured=matches!(role,"text"|"fallback");
    let mut cfg=generation_config(structured);cfg["maxOutputTokens"]=json!(1024);
    let prompt=if structured{"Return exactly a valid decision object: decision reply, reply OK, reason in_scope."}else{"Reply only OK."};
    let mut body=json!({"contents":[{"parts":[{"text":prompt}]}],"generationConfig":cfg});
    if role=="search"{body["webSearch"]=json!(true);body["contents"][0]["parts"][0]["text"]=json!("Search the web to identify the official European Space Agency website. Return a short answer with grounding.");}
    let started=std::time::Instant::now();let v=counted(st,model,kind,send(model,&body,Duration::from_secs(20))).await?;let t=candidate_text(&v)?;
    if structured{let d:Value=serde_json::from_str(&t).context("provider_invalid_json")?;ensure!(d["decision"]=="reply"&&d["reply"]=="OK"&&d["reason"]=="in_scope","provider_invalid_decision");}
    else if role=="search"{ensure!(v["candidates"][0]["groundingMetadata"]["groundingChunks"].as_array().is_some_and(|a|!a.is_empty()),"provider_grounding_missing");}
    else{ensure!(t.trim().trim_end_matches('.')=="OK","provider_invalid_decision");}
    Ok(json!({"model":model,"role":role,"ok":true,"latency_ms":started.elapsed().as_millis() as u64,"at":chrono::Utc::now().timestamp(),"synthetic":true}))
}

pub(crate) fn guardian_probe_models(st:&crate::store::Store)->Result<Vec<String>>{
    let mut models=text_attempt_models(st)?;
    for role in ["media","learning","reasoning","search"]{
        let model=selected_model(st,role)?;
        if !models.contains(&model){models.push(model);}
    }
    Ok(models)
}
pub async fn guardian_probe(st:&crate::store::Store,model:&str)->Result<Value>{
    use anyhow::ensure;
    if model==crate::gemini_decisions::MODEL{return crate::gemini_decisions::recovery_probe(st).await}
    if model==crate::semantic::MODEL{return crate::semantic::guardian_probe(st).await}
    ensure!(guardian_probe_models(st)?.iter().any(|m|m==model),"provider_configuration");
    let permit=super::provider_circuit::Permit::acquire_recovery(model)?;
    let result=probe_text(st,"text",model,"guardian_provider_probe").await;
    permit.finish(match &result{Ok(_)=>super::provider_circuit::Outcome::Success,Err(e)=>super::provider_circuit::classify(&e.to_string())});
    result
}
async fn test_selection_inner(st:&crate::store::Store,role:&str,model:&str)->Result<Value>{
    use anyhow::ensure;ensure!(ROLES.contains(&role)&&compatible(role,model),"model_selection_invalid");
    if role=="live"{
        let mut cfg=st.voice_config()?;cfg["live_model"]=json!(model);
        let r=crate::gemini::preflight(st,&cfg).await;
        return Ok(json!({"model":model,"role":role,"ok":r["duplex_provider_verified"]==true,"output_verified":r["provider_verified"],"duplex_verified":r["duplex_provider_verified"],"latency_ms":r["first_audio_ms"],"reason":if r["duplex_provider_verified"]==true{Value::Null}else if r["provider_verified"]==true{r["input_probe"]["failure_reason"].clone()}else{r["failure_reason"].clone()},"at":chrono::Utc::now().timestamp(),"synthetic":true}));
    }
    let result=probe_text(st,role,model,"model_selection_probe").await;
    Ok(result.unwrap_or_else(|e|{let s=e.to_string();let reason=match s.as_str(){"provider_auth"|"provider_configuration"|"provider_timeout"|"provider_transport"|"provider_invalid_json"|"provider_invalid_decision"|"provider_empty_output"|"provider_output_limit"|"provider_rate_limit"|"provider_unavailable"|"provider_safety_block"|"provider_grounding_missing"=>s,_=>"provider_probe_failed".into()};json!({"model":model,"role":role,"ok":false,"reason":reason,"at":chrono::Utc::now().timestamp(),"synthetic":true})}))
}
pub async fn test_selection(st:&crate::store::Store,role:&str,model:&str)->Result<Value>{
 let revision=crate::credentials::revision(key_name(model));let mut result=test_selection_inner(st,role,model).await?;anyhow::ensure!(revision==crate::credentials::revision(key_name(model)),"provider_credentials_changed");result["credential_revision"]=json!(revision);
 let _guard=SAVE_LOCK.lock().await;let mut history=st.dash_setting("gemini_model_tests")?;if !history.is_object(){history=json!({});}history[role]=result.clone();st.dash_save("gemini_model_tests",&history)?;Ok(result)
}
static SAVE_LOCK:tokio::sync::Mutex<()>=tokio::sync::Mutex::const_new(());
pub async fn save_selection(st:&crate::store::Store,changes:&Value)->Result<Value>{
    let _guard=SAVE_LOCK.lock().await;let before=selected(st)?;let next=merge_settings(before.clone(),changes)?;
    let roles=ROLES.into_iter().filter(|r|before[*r]!=next[*r]).collect::<Vec<_>>();
    let revisions=||["GEMINI_API_KEY","OPENROUTER_API_KEY"].map(crate::credentials::revision);let before_test=revisions();
    let tests=futures_util::future::join_all(roles.iter().map(|r|test_selection_inner(st,r,next[*r].as_str().unwrap_or("")))).await;
    let mut results=tests.into_iter().collect::<Result<Vec<_>>>()?;anyhow::ensure!(before_test==revisions(),"provider_credentials_changed");for v in &mut results{v["credential_revision"]=json!(crate::credentials::revision(key_name(v["model"].as_str().unwrap_or(""))));}
    let mut history=st.dash_setting("gemini_model_tests")?;if !history.is_object(){history=json!({});}
    for v in &results{if let Some(r)=v["role"].as_str(){history[r]=v.clone();}}
    st.dash_save("gemini_model_tests",&history)?;
    if results.iter().any(|r|r["ok"]!=true){return Ok(json!({"saved":false,"tests":results,"settings":model_settings(st)?}));}
    st.dash_save("gemini_model_selection",&next)?;
    Ok(json!({"saved":true,"tests":results,"settings":model_settings(st)?}))
}
#[cfg(test)]mod selector_tests{use super::*;#[test]fn selection_persists_and_rejects_cross_role_and_same_fallback(){
    let st=crate::store::Store::open(std::path::Path::new(":memory:")).unwrap();
    let next=merge_settings(defaults(),&json!({"learning":VISION_MODEL})).unwrap();st.dash_save("gemini_model_selection",&next).unwrap();
    assert_eq!(selected_model(&st,"learning").unwrap(),VISION_MODEL);assert_eq!(text_model(&st).unwrap(),TEXT_MODEL);
    for bad in [json!({"text":VISION_MODEL}),json!({"text":"gemini-3.8-live"}),json!({"text":"gemini-3.5-flash-lite"}),json!({"media":TEXT_MODEL}),json!({"live":TEXT_MODEL}),json!({"embedding":TEXT_MODEL})]{assert!(merge_settings(defaults(),&bad).is_err(),"{bad}");}
    // What was saved while Google answered does not bring it back.
    st.dash_save("gemini_model_selection",&json!({"text":"gemini-3.6-flash","media":"gemini-3.6-flash","live":"gemini-3.9-live"})).unwrap();
    assert_eq!(text_attempt_models(&st).unwrap(),[TEXT_MODEL,VISION_MODEL]);assert_eq!(selected_model(&st,"media").unwrap(),VISION_MODEL);assert_eq!(selected_model(&st,"live").unwrap(),"gemini-3.9-live");
}}
pub fn text_retryable(reason:&str)->bool{retryable(reason)||matches!(reason,"provider_configuration"|"provider_circuit_open"|"provider_free_cost_unverified"|"provider_model_mismatch"|"provider_credentials_changed")}
pub fn request_reason(e:&reqwest::Error)->&'static str{if e.is_timeout(){"provider_timeout"}else{"provider_transport"}}
#[cfg(test)]mod model_status_tests{use super::*;#[test]fn only_model_identifiers_are_exposed(){assert_eq!(safe_model_name("models/gemini-2.5-flash"),Some("gemini-2.5-flash"));assert_eq!(safe_model_name("not a model"),None);assert_eq!(safe_model_name("gemini-test?secret=fixture"),None);}}

#[cfg(test)]mod openrouter_tests{use super::*;
 #[test]fn request_keeps_privacy_and_speaks_json_schema(){
    let b=json!({"systemInstruction":{"parts":[{"text":"Rules"}]},"contents":[{"parts":[{"text":"Ciao"}]}],"generationConfig":{"maxOutputTokens":650,"responseMimeType":"application/json","responseSchema":{"type":"OBJECT","propertyOrdering":["a"],"required":["a"],"properties":{"a":{"type":"ARRAY","items":{"type":"STRING"}}}}}});
    let r=openrouter_body(TEXT_MODEL,&b).unwrap();
    assert_eq!(r["provider"]["zdr"],true);assert_eq!(r["provider"]["data_collection"],"deny");assert_eq!(r["max_tokens"],4096);
    let s=&r["response_format"]["json_schema"]["schema"];assert_eq!(s["type"],"object");assert_eq!(s["properties"]["a"]["items"]["type"],"string");assert_eq!(s["additionalProperties"],false);assert!(s.get("propertyOrdering").is_none());
    assert!(r["messages"][0]["content"].as_str().unwrap().starts_with("Rules"));assert_eq!(r["messages"][1]["content"][0]["text"],"Ciao");
    assert!(r.get("tools").is_none());
    let r=openrouter_body(VISION_MODEL,&json!({"contents":[{"parts":[{"text":"Describe"},{"inlineData":{"mimeType":"image/png","data":"AA=="}},{"inlineData":{"mimeType":"video/mp4","data":"AA=="}}]}]})).unwrap();
    let c=&r["messages"][0]["content"];assert_eq!(c[1]["image_url"]["url"],"data:image/png;base64,AA==");assert_eq!(c[2]["video_url"]["url"],"data:video/mp4;base64,AA==");assert!(r["provider"].get("quantizations").is_none());assert_eq!(r["provider"]["zdr"],true);
    let r=openrouter_body(TEXT_MODEL,&json!({"webSearch":true,"contents":[{"parts":[{"text":"x"}]}]})).unwrap();assert_eq!(r["tools"][0]["type"],"openrouter:web_search");
    // Voice notes have their own endpoint.
    assert!(openrouter_body(VISION_MODEL,&json!({"contents":[{"parts":[{"inlineData":{"mimeType":"audio/ogg","data":"AA=="}}]}]})).is_err());
    assert!(openrouter_body(TEXT_MODEL,&json!({"contents":[{"parts":[{"text":"x"}]},{"parts":[{"text":"y"}]}]})).is_err());
 }
 #[test]fn answer_reads_like_google_and_errors_reach_the_fallback(){
    let v=json!({"choices":[{"finish_reason":"stop","message":{"content":"Ciao"}}],"usage":{"prompt_tokens":100,"completion_tokens":30,"completion_tokens_details":{"reasoning_tokens":20},"cost":0.0000081}});
    let a=openrouter_answer(&v).unwrap();assert_eq!(candidate_text(&a).unwrap(),"Ciao");assert_eq!(a["usageMetadata"]["thoughtsTokenCount"],20);assert_eq!(a["usageMetadata"]["candidatesTokenCount"],10);assert_eq!(reported_cost(&v),Some(9));
    assert_eq!(candidate_text(&openrouter_answer(&json!({"choices":[{"finish_reason":"length","message":{"content":"C"}}]})).unwrap()).unwrap_err().to_string(),"provider_output_limit");
    let v=json!({"choices":[{"finish_reason":"stop","message":{"content":"Sì","annotations":[{"type":"url_citation","url_citation":{"title":"ESA","url":"https://www.esa.int"}}]}}]});
    assert_eq!(openrouter_answer(&v).unwrap()["candidates"][0]["groundingMetadata"]["groundingChunks"][0]["web"]["title"],"ESA");
    for code in [402,403,404,429,503]{assert!(text_retryable(openrouter_reason(code)),"{code}");}
    // The spare model uses the same key.
    assert!(!text_retryable(openrouter_reason(401)));
 }
}
