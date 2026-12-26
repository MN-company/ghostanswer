//! Bounded personal semantic memory, entirely on the existing SQLite volume.
use crate::{App,store::Store};
use anyhow::{Result,Context,ensure};
use serde_json::{Value,json};
use diesel::{RunQueryDsl,sql_query,QueryableByName};
use diesel::sql_types::{Text,Binary,BigInt};
use sha2::{Sha256,Digest};
use std::time::Duration;
pub(crate) const MODEL:&str="cohere/embed-5-fast";
fn plausible(n:usize)->bool{(64..=4096).contains(&n)}
static QUERY_CACHE:std::sync::LazyLock<tokio::sync::Mutex<std::collections::VecDeque<(String,std::time::Instant,Vec<f32>)>>>=std::sync::LazyLock::new(||tokio::sync::Mutex::new(std::collections::VecDeque::new()));
#[derive(QueryableByName)]struct VecRow{#[diesel(sql_type=Binary)]vector:Vec<u8>}
fn fingerprint(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
pub(crate) fn normalize(v:Vec<f32>)->Result<Vec<f32>>{ensure!(plausible(v.len())&&v.iter().all(|x|x.is_finite()),"invalid embedding");let norm=v.iter().map(|x|(*x as f64).powi(2)).sum::<f64>().sqrt();ensure!(norm>0.0&&norm.is_finite(),"zero vector");Ok(v.into_iter().map(|x|(x as f64/norm)as f32).collect())}
pub(crate) fn pack(v:&[f32])->Vec<u8>{v.iter().flat_map(|x|x.to_le_bytes()).collect()}
pub(crate) fn unpack(v:&[u8])->Result<Vec<f32>>{ensure!(v.len()%4==0,"vector length");normalize(v.chunks_exact(4).map(|p|f32::from_le_bytes(p.try_into().unwrap())).collect())}
/// Vectors of different length come from different models: no resemblance.
pub(crate) fn similarity(a:&[f32],b:&[f32])->f32{if a.len()!=b.len(){return 0.0}a.iter().zip(b).map(|(x,y)|x*y).sum()}
impl Store{
    fn vector(&self,k:&str,id:&str,hash:&str)->Result<Option<Vec<f32>>>{
        let mut c=self.read()?;
        let row=sql_query("SELECT vector FROM memory_vectors WHERE kind=? AND id=? AND model=? AND hash=?").bind::<Text,_>(k).bind::<Text,_>(id).bind::<Text,_>(MODEL).bind::<Text,_>(hash).load::<VecRow>(&mut *c)?.pop();
        drop(c);
        // A corrupt cache entry is a miss, not a fatal memory retrieval error.
        // The authorized index worker can regenerate it; never modify its source.
        Ok(row.and_then(|r|unpack(&r.vector).ok()))
    }
    fn save_vector(&self,k:&str,id:&str,hash:&str,updated:i64,v:&[f32])->Result<()>{
        let mut c=self.0.lock().map_err(|_|anyhow::anyhow!("store unavailable"))?;
        // Never reinsert a vector for a record deleted or revised during the provider request.
        sql_query("INSERT INTO memory_vectors(kind,id,model,hash,vector) SELECT ?,?,?,?,? WHERE EXISTS (SELECT 1 FROM records WHERE kind=? AND id=? AND updated_ms=?) ON CONFLICT(kind,id) DO UPDATE SET model=excluded.model,hash=excluded.hash,vector=excluded.vector").bind::<Text,_>(k).bind::<Text,_>(id).bind::<Text,_>(MODEL).bind::<Text,_>(hash).bind::<Binary,_>(pack(v)).bind::<Text,_>(k).bind::<Text,_>(id).bind::<BigInt,_>(updated).execute(&mut *c)?;Ok(())
    }

}
/// `parts` is text, and for a sticker its picture too.
fn request(parts:&Value,query:bool)->Result<Value>{
    ensure!(!parts.as_array().into_iter().flatten().filter_map(|p|p["text"].as_str()).any(crate::memory_backfill::credential_hint),"credential_like_embedding_input");
    Ok(json!({"model":MODEL,"input":[{"content":parts}],"input_type":if query{"search_query"}else{"search_document"},"encoding_format":"float","provider":super::provider_http::private_hosts()}))
}
fn vector(v:&Value)->Result<Vec<f32>>{
    normalize(v.pointer("/data/0/embedding").and_then(Value::as_array).context("provider_invalid_json")?.iter().map(|x|x.as_f64().map(|v|v as f32).context("provider_invalid_json")).collect::<Result<Vec<_>>>()?).map_err(|_|anyhow::anyhow!("provider_invalid_json"))
}
pub(crate) async fn embed(store:&Store,parts:Value,query:bool,budget_kind:&str)->Result<Vec<f32>>{
    vector(&super::provider_http::embedding(store,budget_kind,&request(&parts,query)?,Duration::from_secs(8)).await?)
}
fn words(text:&str)->Value{json!([{"type":"text","text":text}])}
// Synthetic embedding recovery is independent of private message or memory data.
pub(crate) async fn guardian_probe(st:&Store)->Result<Value>{
    use crate::provider_circuit::{Permit,Outcome};
    let permit=Permit::acquire_recovery(MODEL)?;
    let result:Result<Value>=async{
        let body=request(&words("synthetic health probe: a blue square"),false)?;
        self::vector(&crate::provider_http::counted(st,MODEL,"guardian_provider_probe",crate::provider_http::post("embeddings",&body,Duration::from_secs(8))).await?)?;
        Ok(json!({"ok":true,"model":MODEL,"synthetic":true}))
    }.await;
    permit.finish(match &result{Ok(_)=>Outcome::Success,Err(e)=>crate::provider_circuit::classify(&e.to_string())});
    result
}
// Both memory and sticker search use the identical query prompt and bounded cache.
static INFLIGHT:std::sync::LazyLock<tokio::sync::Mutex<std::collections::HashMap<String,std::sync::Weak<tokio::sync::Mutex<()>>>>>=std::sync::LazyLock::new(||tokio::sync::Mutex::new(std::collections::HashMap::new()));
async fn cached(k:&str)->Option<Vec<f32>>{let mut c=QUERY_CACHE.lock().await;c.retain(|(_,t,_)|t.elapsed()<Duration::from_secs(3600));c.iter().find(|(key,_,_)|key==k).map(|(_,_,v)|v.clone())}
pub(crate) async fn query_cached(store:&Store,q:&str,budget_kind:&str)->Result<(Vec<f32>,bool)>{
    ensure!(!crate::memory_backfill::credential_hint(q),"credential_like_embedding_input");
    let cache_key=fingerprint(&format!("{MODEL}\0{q}"));
    if let Some(v)=cached(&cache_key).await{return Ok((v,true))}
    let gate={let mut map=INFLIGHT.lock().await;map.retain(|_,v|v.strong_count()>0);
        if let Some(g)=map.get(&cache_key).and_then(|w|w.upgrade()){g}else{ensure!(map.len()<64,"embedding concurrency limit");let g=std::sync::Arc::new(tokio::sync::Mutex::new(()));map.insert(cache_key.clone(),std::sync::Arc::downgrade(&g));g}
    };
    let _guard=gate.lock().await;
    if let Some(v)=cached(&cache_key).await{return Ok((v,true))}
    let v=embed(store,words(q),true,budget_kind).await?;
    {let mut cache=QUERY_CACHE.lock().await;if cache.len()>=128{cache.pop_front();}cache.push_back((cache_key,std::time::Instant::now(),v.clone()));}
    Ok((v,false))
}
// BM25 is lexical, independent of the embedding model. This bounded index
// is built only over authorized, current records; no vector conversion or reindex.
fn terms(s:&str)->Vec<String>{s.to_lowercase().split(|c:char|!c.is_alphanumeric()).filter(|w|w.chars().count()>1).map(str::to_owned).collect()}
pub(crate) fn lexical_rank(q:&str,rows:Vec<Value>,limit:usize)->Vec<Value>{
 use std::collections::{HashMap,HashSet};
 let query=terms(q).into_iter().collect::<HashSet<_>>();
 if rows.is_empty()||query.is_empty(){return Vec::new()}
 let docs=rows.iter().map(|r|terms(r["data"]["text"].as_str().unwrap_or(""))).collect::<Vec<_>>();
 let avg=(docs.iter().map(Vec::len).sum::<usize>() as f64/docs.len() as f64).max(1.0);
 let mut df=HashMap::<String,usize>::new();for d in &docs{for t in d.iter().collect::<HashSet<_>>(){if query.contains(t){*df.entry(t.clone()).or_default()+=1;}}}
 let n=docs.len()as f64;let mut scored=Vec::new();
 for (mut r,d) in rows.into_iter().zip(docs){
  let mut count=HashMap::<String,usize>::new();for t in &d{if query.contains(t){*count.entry(t.clone()).or_default()+=1;}}
  let mut score=0.0;for(t,tf)in count{let f=tf as f64;let df=*df.get(&t).unwrap_or(&0)as f64;let idf=(1.0+(n-df+0.5)/(df+0.5)).ln();score+=idf*f*2.2/(f+1.2*(0.25+0.75*d.len()as f64/avg));}
  if score>0.0{r["lexical_score"]=json!(score);scored.push((score,r));}
 }
 scored.sort_by(|a,b|b.0.total_cmp(&a.0).then_with(||b.1["updated_ms"].as_i64().cmp(&a.1["updated_ms"].as_i64())));
 scored.into_iter().take(limit).map(|(_,r)|r).collect()
}
fn fuse(lexical:&[Value],semantic:Vec<(f32,Value)>,limit:usize)->Vec<Value>{
 use std::collections::HashMap;
 fn key(r:&Value)->String{format!("{}\0{}",r["kind"].as_str().unwrap_or(""),r["record_id"].as_str().unwrap_or(""))}
 let mut map=HashMap::<String,(f64,Value)>::new();
 for(i,r)in lexical.iter().enumerate(){map.insert(key(r),(1.0/(60.0+i as f64+1.0),r.clone()));}
 for(i,(score,mut r))in semantic.into_iter().enumerate(){
  r["semantic_score"]=json!(score);let e=map.entry(key(&r)).or_insert((0.0,r));e.0+=1.0/(60.0+i as f64+1.0);e.1["semantic_score"]=json!(score);
 }
 let mut ranked=map.into_values().collect::<Vec<_>>();ranked.sort_by(|a,b|b.0.total_cmp(&a.0).then_with(||key(&a.1).cmp(&key(&b.1))));
 let mut out:Vec<Value>=Vec::new();
 for(score,mut r)in ranked{
  // Suppress only identical evidence with identical disclosure/validity metadata.
  // Never delete records, merge identities or deduplicate merely similar facts.
  let same=out.iter_mut().find(|x|x["kind"]==r["kind"]&&x["chat_jid"]==r["chat_jid"]&&x["data"]==r["data"]);
  if let Some(existing)=same{let mut ids=existing["duplicate_record_ids"].as_array().cloned().unwrap_or_default();ids.push(r["record_id"].clone());existing["duplicate_record_ids"]=json!(ids);continue}
  r["retrieval_score"]=json!(score);out.push(r);
 }
 out.truncate(limit);out
}
// Both lexical and semantic paths must re-check the authoritative record at
// return time. A cached candidate is evidence, never authority.
/// Owner-side search results. Contacts only ever go through `context_engine`.
fn current_results(st:&Store,rows:Vec<Value>,chat:Option<&str>)->Vec<Value>{
    rows.into_iter().filter(|r|{
        let (Some(k),Some(id))=(r["kind"].as_str(),r["record_id"].as_str())else{return false};
        st.record(k,id).is_ok_and(|latest|crate::workspace::usable(&latest)&&latest["data"]==r["data"]&&latest["updated_ms"]==r["updated_ms"]&&latest["chat_jid"]==r["chat_jid"]&&chat.is_none_or(|j|latest["chat_jid"].as_str()==Some(j)))
    }).collect()
}
fn cached_vector(st:&Store,r:&Value)->Option<Vec<f32>>{
    let (k,id,t)=(r["kind"].as_str()?,r["record_id"].as_str()?,r["data"]["text"].as_str()?);
    st.vector(k,id,&fingerprint(t)).ok().flatten()
}
fn retain_best(ranked:&mut Vec<(f32,Value)>,score:f32,row:Value,capacity:usize){
    if capacity==0||!score.is_finite(){return}
    let pos=ranked.partition_point(|(s,r)|s.total_cmp(&score).is_gt()||
        (*s==score&&r["record_id"].as_str()<=row["record_id"].as_str()));
    if pos>=capacity{return}
    if ranked.len()>=capacity{ranked.pop();}
    ranked.insert(pos,(score,row));
}
/// Bounded reply/draft hot path: only pre-approved candidate records, only
/// precomputed document vectors, and one shared cached query. No background
/// embedding work is performed in the response path.
pub(crate) async fn rank_cached_subset(s:&App,q:&str,rows:Vec<Value>,limit:usize,prefer_local:bool)->Vec<Value>{
        let lexical=lexical_rank(q,rows.clone(),limit.saturating_mul(3).min(120));
    if !crate::config::ai("V12_ENABLE_SEMANTIC"){return fuse(&lexical,vec![],limit)}
    if prefer_local&&crate::config::on("V17_SELECTIVE_LEXICAL")&&crate::gemini_decisions::enabled()&&lexical.len()>=limit&&lexical[0]["lexical_score"].as_f64().unwrap_or(0.0)>=2.0{return fuse(&lexical,vec![],limit)}
    // A cold index must not spend an embedding request. Check for a usable
    // vector without retaining the entire index in process memory.
    let st=s.store.clone();
    let scanned=tokio::task::spawn_blocking(move||{
        let rows=rows.into_iter().collect::<Vec<_>>();
        let has_vector=rows.iter().any(|r|cached_vector(&st,r).is_some());
        (rows,has_vector)
    }).await;
    let Ok((rows,true))=scanned else{return fuse(&lexical,vec![],limit)};
    let Ok(Ok((query,_)))=tokio::time::timeout(Duration::from_secs(2),query_cached(&s.store,q,"embedding_query")).await else{return fuse(&lexical,vec![],limit)};
    let st=s.store.clone();
    let ranked=tokio::task::spawn_blocking(move||{
        let mut ranked=Vec::new();
        let capacity=limit.saturating_mul(3).clamp(1,120);
        for r in rows{
            if let Some(v)=cached_vector(&st,&r){
                let score=similarity(&query,&v);
                if score>=0.35{retain_best(&mut ranked,score,r,capacity);}
            }
        }
        ranked
    }).await.unwrap_or_default();
    fuse(&lexical,ranked,limit)
}
pub async fn retrieve(s:&App,q:&str,chat:Option<&str>,limit:usize,lexical:Vec<Value>)->(Vec<Value>,Value){
    let fallback=|| (current_results(&s.store,fuse(&lexical,Vec::new(),limit),chat),json!({"mode":"lexical","lexical_ranker":"bm25","semantic_verified":false}));
    if !crate::config::ai("V12_ENABLE_SEMANTIC"){return fallback()}
    let result=tokio::time::timeout(Duration::from_secs(22),async{
        let candidates=s.store.owner_memory_candidates(chat)?;
        if candidates.is_empty(){return Ok::<_,anyhow::Error>((Vec::new(),0usize,None))}
        let (query,cache_hit)=query_cached(&s.store,q,"embedding_query").await?;
        let mut ranked=Vec::new();let mut created=0;
        for r in candidates{
            let k=r["kind"].as_str().context("kind")?;let id=r["record_id"].as_str().context("record id")?;
            let text=r["data"]["text"].as_str().context("memory text")?;if crate::memory_backfill::credential_hint(text){continue}let hash=fingerprint(text);
            let vector=if let Some(v)=s.store.vector(k,id,&hash)?{v}else{
                if created>=3{continue}
                let v=embed(&s.store,words(&text.chars().take(1800).collect::<String>()),false,"embedding_document").await?;
                s.store.save_vector(k,id,&hash,r["updated_ms"].as_i64().unwrap_or(0),&v)?;created+=1;v
            };
            // Source must still be active and unchanged; vectors are never authorization.
            let latest=s.store.record(k,id).ok().filter(crate::workspace::usable);
            if latest.as_ref().is_none_or(|x|x["updated_ms"]!=r["updated_ms"]||x["data"]!=r["data"]){continue}
            let score=similarity(&query,&vector);if score>=0.35{ranked.push((score,r));}
        }
        ranked.sort_by(|a,b|b.0.total_cmp(&a.0));
        let n=ranked.len();let merged=fuse(&lexical,ranked,limit);Ok((merged,n,Some(cache_hit)))
    }).await;
    match result{Ok(Ok((rows,n,Some(hit))))=>(current_results(&s.store,rows,chat),json!({"mode":"hybrid","lexical_ranker":"bm25","fusion":"reciprocal_rank","semantic_verified":true,"matches":n,"bounded_lazy_index":true,"model":MODEL,"query_cache_hit":hit})),Ok(Ok((_rows,_,None)))=>(current_results(&s.store,fuse(&lexical,Vec::new(),limit),chat),json!({"mode":"lexical","semantic_verified":false,"reason":"no_candidates","model":MODEL})),_=>fallback()}
}
#[cfg(test)]mod tests{use super::*;const DIM:usize=768;#[test]fn compact_cosine(){let mut a=vec![0.0;DIM];a[0]=1.0;let a=normalize(a).unwrap();assert_eq!(pack(&a).len(),3072);assert!((similarity(&a,&unpack(&pack(&a)).unwrap())-1.0).abs()<0.0001);assert!(normalize(vec![0.0;DIM]).is_err());assert_eq!(similarity(&a,&vec![1.0;256]),0.0);}#[test]fn requests_stay_private_and_answers_are_checked(){let r=request(&words("Ciao"),true).unwrap();assert_eq!(r["provider"]["zdr"],true);assert_eq!(r["input_type"],"search_query");assert_eq!(r["input"][0]["content"][0]["text"],"Ciao");assert_eq!(vector(&json!({"data":[{"embedding":vec![1.0;256]}]})).unwrap().len(),256);assert!(vector(&json!({"data":[]})).is_err());}#[test]fn budget_and_usage(){let s=Store::open(std::path::Path::new(":memory:")).unwrap();s.provider_reserve("test",1).unwrap();assert_eq!(s.provider_usage().unwrap()["reserved_provider_requests"],1);}}

#[cfg(test)]mod shared_query_cache_tests{use super::*;
#[tokio::test]async fn cache_hit_does_not_spend_provider_budget(){
    let store=Store::open(std::path::Path::new(":memory:")).unwrap();
    let q="wa-copilot-cache-test-fixture";let cache_key=fingerprint(&format!("{MODEL}\0{q}"));
    let mut v=vec![0.0;768];v[0]=1.0;
    {let mut c=QUERY_CACHE.lock().await;c.push_back((cache_key,std::time::Instant::now(),v.clone()));}
    let (a,hit)=query_cached(&store,q,"sticker_query").await.unwrap();
    assert!(hit);assert_eq!(a,v);assert_eq!(store.provider_usage().unwrap()["reserved_provider_requests"],0);
}}

#[cfg(test)]mod v13_hybrid_tests{use super::*;
fn row(id:&str,text:&str,chat:&str)->Value{json!({"kind":"memory","record_id":id,"chat_jid":chat,"data":{"text":text,"confirmed_by_user":true,"status":"active"},"updated_ms":1})}
#[test]fn bm25_multiple_words_and_semantic_fusion(){
 let a=row("a","pranzo domani a Venezia","1@s.whatsapp.net");let b=row("b","riunione università Venezia","1@s.whatsapp.net");let c=row("c","domani piove","1@s.whatsapp.net");
 let l=lexical_rank("pranzo Venezia",vec![a.clone(),b,c.clone()],8);assert_eq!(l[0]["record_id"],"a");
 let out=fuse(&l,vec![(0.9,c),(0.7,a)],3);assert_eq!(out[0]["record_id"],"a");
}
#[test]fn exact_duplicate_only_no_cross_scope_merge(){
 let a=row("a","test","1@s.whatsapp.net");let b=row("b","test","1@s.whatsapp.net");let c=row("c","test","2@s.whatsapp.net");
 let out=fuse(&[a,b,c],vec![],10);assert_eq!(out.len(),2);assert_eq!(out[0]["duplicate_record_ids"][0],"b");
}
}

/// Incremental index: only explicitly confirmed, current records; no automatic facts or sharing.
/// The existing semantic opt-in and provider budget remain authoritative.
async fn index_cycle(s:&App)->Result<crate::guardian::Outcome>{
    use crate::guardian::Outcome;
    if !s.guardian.maintenance_allowed()||!crate::config::ai("V12_ENABLE_SEMANTIC")||s.store.pause()?{return Ok(Outcome::Skipped)}
    // One sticker that cannot be read must not stop the memories.
    let mut made=crate::stickers::refresh(s,1).await.unwrap_or(0);
    let rows=s.store.owner_memory_candidates(None)?;
    if rows.is_empty(){return Ok(if made>0{Outcome::Healthy}else{Outcome::Skipped})}
    for r in rows{
        if made>=12{break}
        if s.store.pause()?{return Ok(Outcome::Skipped)}
        let(Some(k),Some(id),Some(text))=(r["kind"].as_str(),r["record_id"].as_str(),r["data"]["text"].as_str())else{continue};
        if crate::memory_backfill::credential_hint(text){continue}
        let hash=fingerprint(text);
        if s.store.vector(k,id,&hash)?.is_some(){continue}
        let latest=s.store.record(k,id)?;
        if !crate::workspace::usable(&latest)||latest["updated_ms"]!=r["updated_ms"]||latest["data"]!=r["data"]{continue}
        let v=embed(&s.store,words(&text.chars().take(1800).collect::<String>()),false,"embedding_index").await?;
        s.store.save_vector(k,id,&hash,r["updated_ms"].as_i64().unwrap_or(0),&v)?;
        made+=1;
    }
    Ok(Outcome::Healthy)
}
pub async fn index_worker(s:std::sync::Arc<App>){
    use crate::guardian::Outcome;
    loop{
        s.guardian.begin("semantic_index");
        let outcome=index_cycle(&s).await.unwrap_or(Outcome::Failed);
        let delay=s.guardian.finish("semantic_index",outcome);
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]mod retrieval_validity_tests{
    use super::*;
    #[test]fn revoked_and_revised_records_are_not_returned_from_cached_candidates(){
        let st=Store::open(std::path::Path::new(":memory:")).unwrap();
        let j="123@lid";
        let a=st.save_record("memory",None,json!({"chat_jid":j,"text":"fixture fact","confirmed_by_user":true,"status":"active"})).unwrap();
        assert_eq!(current_results(&st,vec![a.clone()],Some(j)).len(),1);
        assert!(current_results(&st,vec![a.clone()],Some("456@lid")).is_empty());
        st.save_record("memory",a["record_id"].as_str(),json!({"status":"retracted"})).unwrap();
        assert!(current_results(&st,vec![a],Some(j)).is_empty());
    }
}

#[cfg(test)]mod corrupt_cache_tests{
    use super::*;
    #[test]fn invalid_cached_blob_is_a_miss_and_source_stays_intact(){
        let st=Store::open(std::path::Path::new(":memory:")).unwrap();
        let r=st.save_record("memory",None,json!({"chat_jid":"123@lid","text":"fixture fact","status":"active","confirmed_by_user":true})).unwrap();
        let id=r["record_id"].as_str().unwrap();
        let hash=fingerprint("fixture fact");
        {
            let mut c=st.0.lock().unwrap();
            sql_query("INSERT INTO memory_vectors(kind,id,model,hash,vector) VALUES('memory',?,?,?,?)")
                .bind::<Text,_>(id).bind::<Text,_>(MODEL).bind::<Text,_>(&hash).bind::<Binary,_>(vec![0u8;3]).execute(&mut *c).unwrap();
        }
        assert!(st.vector("memory",id,&hash).unwrap().is_none());
        assert_eq!(st.record("memory",id).unwrap()["data"]["text"],"fixture fact");
        let mut v=vec![0.0;768];v[0]=1.0;
        st.save_vector("memory",id,&hash,r["updated_ms"].as_i64().unwrap(),&v).unwrap();
        assert!(st.vector("memory",id,&hash).unwrap().is_some());
    }
}

#[cfg(test)]mod bounded_rank_tests{use super::*;
#[test]fn retains_top_results_with_deterministic_ties_and_constant_bound(){let mut ranked=Vec::new();for i in (0..1000).rev(){retain_best(&mut ranked,(i%7)as f32,json!({"record_id":format!("{i:04}")}),4);assert!(ranked.len()<=4);}assert_eq!(ranked.iter().map(|(score,_)|*score).collect::<Vec<_>>(),vec![6.0;4]);assert_eq!(ranked.iter().map(|(_,r)|r["record_id"].as_str().unwrap()).collect::<Vec<_>>(),vec!["0006","0013","0020","0027"]);}}


#[cfg(test)]mod credential_embedding_tests{
 use super::*;
 #[tokio::test]async fn blocked_credential_does_not_consume_quota(){
  let st=Store::open(std::path::Path::new(":memory:")).unwrap();
  assert_eq!(embed(&st,words("password fixture"),true,"embedding_query").await.unwrap_err().to_string(),"credential_like_embedding_input");
  assert!(query_cached(&st,"password fixture","embedding_query").await.is_err());
  assert_eq!(st.provider_usage().unwrap()["reserved_provider_requests"],0);
 }
}
