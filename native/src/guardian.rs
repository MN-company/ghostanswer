//! Guardian: notices when Ghost stops working, repairs what a restart can repair, and
//! tells the owner only when it matters. It never sends, calls, edits a calendar,
//! changes credentials or restores a database.
//! Three layers: background jobs retry on their own; `monitor` watches the live
//! service and restarts Ghost; `watchdog` replaces a process that no longer
//! answers. If the host itself is down, the
//! dashboard's own schedule notices from outside (`dashboard/api/watch.js`).
pub(crate) mod claude;
pub(crate) mod outside;
pub(crate) mod problems;
use serde_json::{json, Value};
use diesel::{RunQueryDsl,sql_query,QueryableByName,sql_types::{Text,BigInt}};
use std::{collections::BTreeMap, sync::{Arc, Mutex, atomic::{AtomicBool,AtomicI64,AtomicU64,Ordering}}, time::{Duration, Instant}};

const FAST_RETRY: [u64; 3] = [30, 60, 120];
// Backoff limits request frequency, never the number of recovery attempts.
fn recovery_delay(attempt:u32,normal:u64)->u64{FAST_RETRY.get(attempt as usize).copied().unwrap_or(300).min(normal.max(1))}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome { Healthy, Failed, Skipped }

#[derive(Clone, Copy)]
struct Spec {
    normal_secs: u64,
    max_run_secs: u64,
    local_retry: bool,
}
struct Worker {
    spec: Spec,
    registered: Instant,
    started: Option<Instant>,
    finished: Option<Instant>,
    last_success: Option<Instant>,
    outcome: Option<Outcome>,
    failures: u32,
    attempts: u64,
    recovery_attempts: u64,
    supervisor_restarts: u64,
    next_secs: u64,
}
impl Worker {
    fn new(spec: Spec, now: Instant) -> Self {
        Self { spec, registered: now, started: None, finished: None, last_success: None,
            outcome: None, failures: 0, attempts: 0, recovery_attempts: 0, supervisor_restarts:0,
            next_secs: spec.normal_secs }
    }
    fn begin(&mut self, now: Instant) {
        self.started = Some(now);
        self.attempts = self.attempts.saturating_add(1);
    }
    fn finish(&mut self, now: Instant, outcome: Outcome, enabled: bool) -> (u64, bool) {
        self.started = None;
        self.finished = Some(now);
        self.outcome = Some(outcome);
        match outcome {
            Outcome::Healthy => { self.failures = 0; self.last_success = Some(now); }
            Outcome::Skipped => { /* An idle cycle is not evidence that a previous fault healed. */ }
            Outcome::Failed => { self.failures = self.failures.saturating_add(1); }
        }
        let candidate = if outcome == Outcome::Failed && self.spec.local_retry {
            Some(recovery_delay(self.failures.saturating_sub(1),self.spec.normal_secs))
        } else { None };
        let scheduled = enabled && candidate.is_some();
        if scheduled { self.recovery_attempts = self.recovery_attempts.saturating_add(1); }
        self.next_secs = if scheduled { candidate.unwrap_or(self.spec.normal_secs) } else { self.spec.normal_secs };
        (self.next_secs, candidate.is_some())
    }
    fn state(&self, now: Instant) -> &'static str {
        if let Some(started) = self.started {
            return if now.saturating_duration_since(started).as_secs() > self.spec.max_run_secs {
                "stalled"
            } else { "running" };
        }
        let last = self.finished.unwrap_or(self.registered);
        if now.saturating_duration_since(last).as_secs() > self.next_secs.saturating_add(120) {
            return "heartbeat_overdue";
        }
        match self.outcome {
            None => "waiting_first_check",
            Some(Outcome::Healthy) => "healthy",
            Some(Outcome::Skipped) if self.failures > 0 => "degraded",
            Some(Outcome::Skipped) => "skipped",
            Some(Outcome::Failed) if self.failures > FAST_RETRY.len() as u32 && self.spec.local_retry => "recovering",
            Some(Outcome::Failed) => "degraded",
        }
    }
    fn snapshot(&self, now: Instant) -> Value {
        let age = |t: Option<Instant>| t.map(|v| now.saturating_duration_since(v).as_secs());
        json!({
            "state": self.state(now),
            "attempts": self.attempts,
            "consecutive_failures": self.failures,
            "recovery_attempts_scheduled": self.recovery_attempts,
            "supervisor_restarts":self.supervisor_restarts,
            "last_finished_age_secs": age(self.finished),
            "last_success_age_secs": age(self.last_success),
            "current_run_age_secs": age(self.started),
            "next_delay_secs": self.next_secs,
            "fast_retry_allowed": self.spec.local_retry,
            "max_run_secs": self.spec.max_run_secs
        })
    }
}

pub(crate) struct Guardian {
    recovery_enabled: bool,
    resource_pressure: std::sync::atomic::AtomicU8,
    workers: Mutex<BTreeMap<&'static str, Worker>>,
    runtime: Mutex<Value>,
    /// A part Ghost cannot work without has ended.
    stopped: AtomicBool,
    restart: tokio::sync::Notify,
}
impl Guardian {
    pub(crate) fn new(recovery_enabled: bool) -> Self {
        let now = Instant::now();
        let workers = [
            ("runtime", Spec { normal_secs: 30, max_run_secs: 90, local_retry: false }),
            ("queue_repair", Spec { normal_secs: 30, max_run_secs: 30, local_retry: true }),
            ("operational_log", Spec { normal_secs: 30, max_run_secs: 30, local_retry: true }),
            ("calendar_adapter_health", Spec { normal_secs: 30, max_run_secs: 10, local_retry: true }),
            ("external_recovery_point", Spec { normal_secs: 30, max_run_secs: 10, local_retry: true }),
            ("proactive_shadow", Spec { normal_secs: 60, max_run_secs: 360, local_retry: true }),
            ("adaptive_feedback", Spec { normal_secs: 300, max_run_secs: 180, local_retry: true }),
            ("memory_consolidation", Spec { normal_secs: 1800, max_run_secs: 120, local_retry: true }),
            ("memory_backfill", Spec { normal_secs: 900, max_run_secs: 120, local_retry: true }),
            ("learning_queue", Spec { normal_secs: 15, max_run_secs: 90, local_retry: true }),
            ("group_directory", Spec { normal_secs: 900, max_run_secs: 40, local_retry: true }),
            ("style_training", Spec { normal_secs: 1800, max_run_secs: 300, local_retry: true }),
            ("semantic_index", Spec { normal_secs: 300, max_run_secs: 120, local_retry: false }),
            ("calendar_availability", Spec { normal_secs: 900, max_run_secs: 60, local_retry: true }),
            ("icloud_contacts", Spec { normal_secs: 86400, max_run_secs: 120, local_retry: true }),
            ("backup_local", Spec { normal_secs: 3600, max_run_secs: 600, local_retry: true }),
            // External backup reconciles the alternate slot before any subsequent PUT.
            ("backup_external", Spec { normal_secs: 21600, max_run_secs: 600, local_retry: true }),
        ].into_iter().map(|(name, spec)| (name, Worker::new(spec, now))).collect();
        Self { recovery_enabled, resource_pressure:std::sync::atomic::AtomicU8::new(0), workers: Mutex::new(workers), runtime: Mutex::new(Value::Null), stopped: AtomicBool::new(false), restart: tokio::sync::Notify::new() }
    }
    /// Resolves when Ghost has to start again with the same session.
    pub(crate) async fn restart_requested(&self){self.restart.notified().await}
    pub(crate) fn maintenance_allowed(&self)->bool{
        !self.recovery_enabled||self.resource_pressure.load(Ordering::Acquire)==0
    }
    pub(crate) fn begin(&self, name: &'static str) {
        if let Ok(mut workers) = self.workers.lock() {
            if let Some(worker) = workers.get_mut(name) { worker.begin(Instant::now()); }
        }
    }
    pub(crate) fn finish(&self, name: &'static str, outcome: Outcome) -> Duration {
        self.finish_with_delay(name,outcome,None)
    }
    pub(crate) fn finish_with_delay(&self, name: &'static str, outcome: Outcome, healthy_delay: Option<u64>) -> Duration {
        let mut next = 3600;
        if let Ok(mut workers) = self.workers.lock() {
            if let Some(worker) = workers.get_mut(name) {
                let was_failed=worker.failures>0;
                let elapsed=worker.started.map(|t|t.elapsed().as_millis() as u64).unwrap_or(0);
                let (_delay, _candidate) = worker.finish(Instant::now(), outcome, self.recovery_enabled);
                if outcome==Outcome::Healthy{if let Some(seconds)=healthy_delay{worker.next_secs=seconds.clamp(if name=="memory_backfill"{1}else{15},worker.spec.normal_secs);}}
                next = worker.next_secs;
                if outcome == Outcome::Healthy && was_failed {crate::ops_log::emit("guardian",name,"recovered",1,elapsed);}
                if outcome == Outcome::Failed && (worker.failures==1 || worker.failures.is_power_of_two()) {
                    crate::ops_log::emit("guardian",name,"failed",worker.failures as u64,elapsed);
                }
            }
        }
        Duration::from_secs(next)
    }
    pub(crate) fn status(&self) -> Value {
        let Ok(workers) = self.workers.lock() else {
            return json!({"state":"unavailable","scope":"current_process"});
        };
        let now = Instant::now();
        let mut entries = serde_json::Map::new();
        for (name, worker) in workers.iter() { entries.insert((*name).to_owned(), worker.snapshot(now)); }
        let runtime = self.runtime.lock().map(|r|r.clone()).unwrap_or(Value::Null);
        let summary = runtime["summary"].clone();
        let level = summary["level"].as_str().unwrap_or("checking");
        json!({
            "mode": if self.recovery_enabled {"continuous_local_recovery"} else {"observe_only"},
            "scope": "current_process",
            "state": match level {"ok"=>"no_observed_fault","checking"=>"checking",_=>"needs_attention"},
            "summary": summary,
            "runtime": runtime,
            "workers": entries,
            "uncertain_external_replay": false,
            "recovery_attempt_limit":null,
            "supervised_worker_panic_recovery":self.recovery_enabled,
            "runtime_restart": self.recovery_enabled
        })
    }
}

/// The live service as problem keys. A paused or disabled autopilot is not a fault.
fn live_problems(connected:bool,pairing:bool,expected:bool,worker_running:bool,live_ready:bool,stopped:bool,queue_ok:bool)->Vec<&'static str>{
    let mut out=Vec::new();
    if pairing{out.push("whatsapp_logged_out");}
    else if !connected{out.push("whatsapp_disconnected");}
    else if expected&&worker_running&&!live_ready{out.push("live_gate_not_ready");}
    if stopped||expected&&!worker_running{out.push("worker_stopped");}
    if !queue_ok{out.push("archive_unreadable");}
    out
}
// Persistent, bounded incident transitions. The journal stores only fixed
// component names and aggregate state; no messages, recipient IDs or credentials.
pub(crate) fn init(c:&mut diesel::SqliteConnection)->anyhow::Result<()>{
    sql_query("CREATE TABLE IF NOT EXISTS guardian_incident_state(component TEXT PRIMARY KEY,state TEXT NOT NULL)").execute(c)?;
    sql_query("CREATE TABLE IF NOT EXISTS guardian_incidents(seq INTEGER PRIMARY KEY AUTOINCREMENT,component TEXT NOT NULL,state TEXT NOT NULL,at_ms INTEGER NOT NULL)").execute(c)?;
    sql_query("CREATE TABLE IF NOT EXISTS guardian_repairs(seq INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL,affected INTEGER NOT NULL,details TEXT NOT NULL,at_ms INTEGER NOT NULL)").execute(c)?;
    Ok(())
}
#[derive(QueryableByName)]
struct Incident{
    #[diesel(sql_type=Text)]component:String,
    #[diesel(sql_type=Text)]state:String,
    #[diesel(sql_type=BigInt)]at_ms:i64,
}
/// Background jobs that keep failing or never come back. The calendar has its own name.
fn failing_jobs(workers:&Value)->Vec<String>{
    workers.as_object().into_iter().flatten().filter(|(name,row)|!matches!(name.as_str(),"runtime"|"calendar_availability"|"calendar_adapter_health"|"external_recovery_point"|"backup_external")
        &&(row["consecutive_failures"].as_u64().unwrap_or(0)>0||matches!(row["state"].as_str(),Some("stalled"|"heartbeat_overdue")))).map(|(name,_)|name.clone()).collect()
}
const FUNCTIONAL_FAULTS:[&str;3]=["reply_errors","messages_dropped","reply_expired"];
fn restore_functional(open:&[(String,i64)])->FunctionalHealth{
    FunctionalHealth{faults:FUNCTIONAL_FAULTS.into_iter().filter(|f|open.iter().any(|(k,_)|k==f)).collect(),..Default::default()}
}
// Local action receipts are persisted atomically with the repair, without identifiers or payloads.
pub(crate) fn record_repair(c:&mut diesel::SqliteConnection,kind:&str,count:usize,details:&Value,at:i64)->anyhow::Result<()>{
    anyhow::ensure!(matches!(kind,"live_queue_cleanup"|"runtime_restart"|"claude_call"),"unknown repair kind");
    if count==0{return Ok(())}
    crate::ops_log::emit("guardian","local_repair","transaction_pending",count as u64,0);
    sql_query("INSERT INTO guardian_repairs(kind,affected,details,at_ms) VALUES(?,?,?,?)").bind::<Text,_>(kind).bind::<BigInt,_>(i64::try_from(count)?).bind::<Text,_>(details.to_string()).bind::<BigInt,_>(at).execute(c)?;
    sql_query("DELETE FROM guardian_repairs WHERE seq NOT IN (SELECT seq FROM guardian_repairs ORDER BY seq DESC LIMIT 512)").execute(c)?;
    Ok(())
}
#[derive(QueryableByName)]struct RepairReceipt{
    #[diesel(sql_type=Text)]kind:String,
    #[diesel(sql_type=BigInt)]affected:i64,
    #[diesel(sql_type=Text)]details:String,
    #[diesel(sql_type=BigInt)]at_ms:i64,
}
pub(crate) fn journal_status(st:&crate::store::Store)->anyhow::Result<Value>{
    let mut c=st.read()?;
    let rows=sql_query("SELECT component,state,at_ms FROM guardian_incidents ORDER BY seq DESC LIMIT 20").load::<Incident>(&mut *c)?;
    let repairs=sql_query("SELECT kind,affected,details,at_ms FROM guardian_repairs ORDER BY seq DESC LIMIT 20").load::<RepairReceipt>(&mut *c)?;
    Ok(json!({"persistent":true,"retention_max_entries":512,"recent":rows.into_iter().map(|r|json!({"component":r.component,"state":r.state,"at_ms":r.at_ms})).collect::<Vec<_>>(),"recent_repairs":repairs.into_iter().map(|r|json!({"kind":r.kind,"affected":r.affected,"details":serde_json::from_str::<Value>(&r.details).unwrap_or(Value::Null),"at_ms":r.at_ms})).collect::<Vec<_>>()}))
}
// Supervisor for explicitly selected repeatable workers. Goal dispatch is safe to
// restart only after return because its persistent exact-operation claims never replay.
// Never abort a running blocking operation. Release panic=abort is Railway's concern.
fn restart_delay(enabled:bool,attempt:u32)->Option<Duration>{
    if !enabled{return None}
    Some(Duration::from_secs(recovery_delay(attempt,300)))
}
pub(crate) async fn supervise_local<F,Fut>(s:Arc<crate::App>,name:&'static str,mut factory:F)
where F:FnMut(Arc<crate::App>)->Fut,Fut:std::future::Future<Output=()>{
    let mut consecutive=0u32;
    loop{
        let started=Instant::now();
        // Catch panics in repeatable maintenance tasks; never abort or replay dispatch.
        use futures_util::FutureExt;
        let _=std::panic::AssertUnwindSafe(factory(s.clone())).catch_unwind().await;
        if !s.client_running.load(Ordering::Acquire){return}
        let _=s.guardian.finish(name,Outcome::Failed);
        if started.elapsed()>=Duration::from_secs(3600){consecutive=0;}
        let Some(delay)=restart_delay(s.guardian.recovery_enabled,consecutive)else{return};
        tokio::time::sleep(delay).await;
        if !s.client_running.load(Ordering::Acquire){return}
        consecutive=consecutive.saturating_add(1);
        if let Ok(mut workers)=s.guardian.workers.lock(){
            if let Some(w)=workers.get_mut(name){w.supervisor_restarts=w.supervisor_restarts.saturating_add(1);}
        }
        crate::ops_log::emit("guardian",name,"supervisor_restart",consecutive as u64,delay.as_millis() as u64);
    }
}
// Optional maintenance yields to foreground work when observed memory or disk
// pressure crosses a threshold. Unknown measurements are not invented.
fn read_number(path:&str)->Option<u64>{std::fs::read_to_string(path).ok()?.trim().parse().ok()}
// Cgroup counters are aggregate container memory, not Rust heap allocations.
fn memory_stat(text:&str)->Value{
    let field=|key:&str|->Option<u64>{
        text.lines().find_map(|line|{
            let (name,value)=line.split_once(' ')?;
            if name==key{value.trim().parse().ok()}else{None}
        })
    };
    json!({"anon_bytes":field("anon"),"file_bytes":field("file"),
        "kernel_bytes":field("kernel"),"shmem_bytes":field("shmem"),
        "sock_bytes":field("sock"),"slab_bytes":field("slab"),
        "inactive_file_bytes":field("inactive_file")})
}
#[cfg(test)]
#[test]
fn memory_stat_uses_exact_keys_and_preserves_unknowns(){
    let v=memory_stat("anon 1024\nfile_mapped 12\nfile 2048\nsock broken\n");
    assert_eq!(v["anon_bytes"],1024);
    assert_eq!(v["file_bytes"],2048);
    assert!(v["kernel_bytes"].is_null());
    assert!(v["sock_bytes"].is_null());
    assert!(memory_stat("")["anon_bytes"].is_null());
}
fn resource_sample(root:&std::path::Path,previous:u8)->(Value,u8){
    let current=read_number("/sys/fs/cgroup/memory.current");
    let limit=read_number("/sys/fs/cgroup/memory.max").filter(|n|*n>0);
    let used_pct=current.zip(limit).map(|(n,max)|100.0*n as f64/max as f64);
    let disk=fs2::available_space(root).ok();
    let memory_high=used_pct.is_some_and(|p|p>=90.0);
    let disk_low=disk.is_some_and(|n|n<128*1024*1024);
    let pressure=pressure_state(previous,used_pct,disk);
    (json!({"cgroup_memory_current_bytes":current,"cgroup_memory_limit_bytes":limit,"cgroup_memory_used_pct":used_pct,
        "cgroup_memory_breakdown":std::fs::read_to_string("/sys/fs/cgroup/memory.stat").ok().map(|text|memory_stat(&text)),
        "volume_available_bytes":disk,"memory_high":memory_high,"disk_low":disk_low,"pressure":pressure!=0,
        "complete":used_pct.is_some()&&disk.is_some(),"cpu_pressure_measured":false}),pressure)
}
fn pressure_state(previous:u8,memory_pct:Option<f64>,disk:Option<u64>)->u8{
    // Independent latches: an unsupported cgroup metric must not prevent
    // recovery from a measured disk-pressure incident (and vice versa).
    let memory=match memory_pct{Some(p) if p>=90.0=>true,Some(p) if p<80.0=>false,_=>previous&1!=0};
    let disk=match disk{Some(n) if n<128*1024*1024=>true,Some(n) if n>=256*1024*1024=>false,_=>previous&2!=0};
    u8::from(memory)|u8::from(disk)<<1
}
// Detect fresh operational failures, not historical cumulative counters.
// Require three clean samples before clearing an incident.
#[derive(Default)]
struct FunctionalHealth { previous:Option<(u64,u64,u64,u64)>, faults:Vec<&'static str>, clean:u8, success_seen:bool }
impl FunctionalHealth {
    fn sample(&mut self,errors:u64,dropped:u64,expired:u64,success:u64)->Vec<&'static str>{
        let current=(errors,dropped,expired,success);
        let mut fresh=Vec::new();
        let mut progress=false;
        if let Some((e,d,x,ok))=self.previous {
            if errors>e{fresh.push("reply_errors");}
            if dropped>d{fresh.push("messages_dropped");}
            if expired>x{fresh.push("reply_expired");}
            progress=success>ok;
        }
        self.previous=Some(current);
        if !fresh.is_empty(){
            self.clean=0;self.success_seen=false;
            for fault in fresh{if !self.faults.contains(&fault){self.faults.push(fault);}}
        }else if !self.faults.is_empty(){
            self.success_seen|=progress;
            self.clean=self.clean.saturating_add(1);
            // Quiet is not recovery: require a subsequent accepted reply or ready draft.
            if self.clean>=3&&self.success_seen{self.faults.clear();self.success_seen=false;}
        }
        self.faults.clone()
    }
}
/// Local observer only: connection loss may mean logout, so no relink or write replay.
// An active recovery attempt is not a user action. Persist the throttle before any
// provider request so process restarts cannot repeatedly spend the probe budget.
const PROBE_INTERVAL_SECS:i64=60;
fn probe_reservation(previous:&Value,at:i64)->Option<Value>{
    let day=at.div_euclid(86400);
    let count=if previous.is_null(){0}else{
        let last=previous["last_attempt"].as_i64()?;
        let old_day=previous["day"].as_i64()?;
        let old_count=previous["count"].as_u64()?;
        if at.checked_sub(last)?<PROBE_INTERVAL_SECS||old_day>day{return None}
        if old_day==day{old_count}else{0}
    };
    Some(json!({"last_attempt":at,"day":day,"count":count.saturating_add(1),"outcome":"reserved"}))
}
async fn active_provider_recovery(s:&crate::App,queue:Option<&Value>,pressure:u8,starting:bool)->Value{
    let enabled=s.guardian.recovery_enabled&&(crate::config::ai()||crate::config::google());
    if !enabled{return json!({"enabled":false,"attempted":false,"verified":false})}
    let unavailable=||json!({"enabled":true,"attempted":false,"verified":false,"reason":"deferred"});
    if starting||pressure!=0||!s.connected.load(Ordering::Acquire)||s.store.pause().unwrap_or(true){return unavailable()}
    let Some(q)=queue else{return unavailable()};
    if q["pending"].as_u64().is_none()||q["claimed"].as_u64().is_none(){return unavailable()}
    let Ok(mut models)=crate::provider_http::guardian_probe_models(&s.store)else{return unavailable()};
    if crate::config::ai(){models.push(crate::semantic::MODEL.to_owned());}
    if crate::gemini_decisions::configured(){models.push(crate::gemini_decisions::MODEL.to_owned());}
    let circuits=crate::provider_circuit::status();
    let Some(model)=models.iter().find(|m|circuits["models"].as_array().is_some_and(|rows|rows.iter().any(|r|r["model"].as_str()==Some(m.as_str())&&r["state"]=="awaiting_probe")))else{
        return json!({"enabled":true,"attempted":false,"verified":false,"reason":"no_due_circuit"})
    };
    let Ok(previous)=s.store.dash_setting("guardian_provider_probe")else{return unavailable()};
    let Some(mut next)=probe_reservation(&previous,chrono::Utc::now().timestamp())else{
        return json!({"enabled":true,"attempted":false,"verified":false,"reason":"probe_cooldown_or_invalid_clock","last":previous})
    };
    if s.store.dash_save("guardian_provider_probe",&next).is_err(){return unavailable()}
    let result=tokio::time::timeout(Duration::from_secs(14),crate::provider_http::guardian_probe(&s.store,model)).await;
    let verified=matches!(&result,Ok(Ok(v)) if v["ok"]==true);
    let reason=match result{
        Ok(Ok(_))=>"synthetic_decision_verified",
        Ok(Err(e))=>match e.to_string().as_str(){
            "provider_auth"=>"provider_auth","provider_configuration"=>"provider_configuration","provider_budget"=>"provider_budget",
            "provider_recovery_not_due"=>"provider_recovery_not_due","provider_rate_limit"=>"provider_rate_limit",
            "provider_timeout"=>"provider_timeout","provider_unavailable"=>"provider_unavailable",_=>"probe_failed"},
        Err(_)=>"probe_timeout"
    };
    next["outcome"]=json!(reason);next["verified"]=json!(verified);
    let persisted=s.store.dash_save("guardian_provider_probe",&next).is_ok();
    json!({"enabled":true,"attempted":true,"verified":verified,"reason":reason,"result_persisted":persisted,"daily_limit":Value::Null,"min_interval_secs":PROBE_INTERVAL_SECS,"personal_data_sent":false,"dispatch_replay":false})
}
fn runtime_fault_transitions(previous:&[&'static str],current:&[&'static str])->(Vec<&'static str>,Vec<&'static str>){
    (current.iter().copied().filter(|f|!previous.contains(f)).collect(),
     previous.iter().copied().filter(|f|!current.contains(f)).collect())
}
/// Run a part Ghost cannot work without. A panic, or a return when it had to stay
/// up, is noticed at once: the monitor restarts Ghost.
pub(crate) async fn critical<Fut:std::future::Future<Output=()>>(s:Arc<crate::App>,name:&'static str,must_run:bool,work:Fut){
    use futures_util::FutureExt;
    let panicked=std::panic::AssertUnwindSafe(work).catch_unwind().await.is_err();
    if !s.client_running.load(Ordering::Acquire)||!(panicked||must_run){return}
    crate::ops_log::emit("guardian",name,"stopped",1,0);
    s.guardian.stopped.store(true,Ordering::Release);
}

/// Replace this process with a fresh copy of itself: nothing stale survives, the
/// session stays on the volume and the host does not count a crash.
pub(crate) fn start_again()->anyhow::Error{
    use std::os::unix::process::CommandExt;
    match std::env::current_exe(){
        Ok(exe)=>anyhow::Error::from(std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec()).context("restart failed"),
        Err(e)=>e.into()
    }
}
// Last completed check and the last problem that keeps Ghost from working, for the outside.
static BEAT:AtomicI64=AtomicI64::new(0);
static BLOCKED_SINCE:AtomicI64=AtomicI64::new(0);
static BLOCKED_BY:Mutex<&'static str>=Mutex::new("");
static STARTED:AtomicU64=AtomicU64::new(0);
const HUNG_SECS:i64=600;
const OUTSIDE_SECS:i64=1800;
// Monotonic, so a corrected clock is never taken for a hang.
fn uptime()->i64{static ZERO:std::sync::LazyLock<Instant>=std::sync::LazyLock::new(Instant::now);ZERO.elapsed().as_secs() as i64}
fn beat(){BEAT.store(uptime(),Ordering::Release);}
/// A plain thread: it still runs when every async worker is stuck, and a fresh
/// process is the only cure for a deadlock.
/// Messages in flight are marked unknown at the next start, never sent twice.
pub(crate) fn watchdog(){
    if STARTED.swap(1,Ordering::AcqRel)!=0{return}
    beat();
    std::thread::spawn(||watch(Duration::from_secs(30),HUNG_SECS,||uptime()-BEAT.load(Ordering::Acquire),||{
        eprintln!("guardian: no check completed for ten minutes, starting again");
        eprintln!("{:#}",start_again());
        std::process::exit(70)
    }));
}
fn watch(every:Duration,limit:i64,age:impl Fn()->i64,hung:impl FnOnce()){
    while age()<limit{std::thread::sleep(every);}
    hung()
}
/// What anyone may know from outside: is Ghost working, and if not which kind of
/// problem. A problem counts only after half an hour: before that Ghost is on it.
fn outside(age:i64,blocked_by:&str,blocked_for:i64)->(bool,&str){
    if age>=HUNG_SECS/2{(false,"stalled")}else if !blocked_by.is_empty()&&blocked_for>=OUTSIDE_SECS{(false,blocked_by)}else{(true,"")}
}
pub(crate) async fn public_health()->axum::response::Response{
    use axum::response::IntoResponse;
    let by=BLOCKED_BY.lock().map(|b|*b).unwrap_or("");
    let (ok,problem)=outside(uptime()-BEAT.load(Ordering::Acquire),by,chrono::Utc::now().timestamp()-BLOCKED_SINCE.load(Ordering::Acquire));
    (if ok{axum::http::StatusCode::OK}else{axum::http::StatusCode::SERVICE_UNAVAILABLE},[(axum::http::header::CACHE_CONTROL,"no-store")],axum::Json(json!({"ok":ok,"problem":problem}))).into_response()
}
pub(crate) async fn monitor(s:Arc<crate::App>){
    let startup=Instant::now();
    let mut tracker=problems::Tracker::default();
    let mut loaded=false;
    // Changes not written yet: an unreadable archive must not swallow them.
    let mut pending=Vec::<problems::Change>::new();
    let mut functional=FunctionalHealth::default();
    let mut last_log_output_errors=0u64;
    let mut last_faults=Vec::<&str>::new();
    let mut last_log_at:Option<Instant>=None;
    loop{
        s.guardian.begin("runtime");
        let now=chrono::Utc::now().timestamp();
        let starting=startup.elapsed()<Duration::from_secs(120);
        let st=s.store.clone();let first=!loaded;
        let (queue,prior,past,calls)=tokio::task::spawn_blocking(move||(st.queue_status().ok(),if first{problems::load(&st).ok()}else{None},problems::restarts(&st).unwrap_or_default(),claude::past(&st).ok())).await.unwrap_or_default();
        if let Some(open)=prior{functional=restore_functional(&open);tracker.adopt(&open,now);loaded=true;}
        let connected=s.connected.load(Ordering::Acquire);
        let pairing=s.qr.lock().is_ok_and(|q|q.is_some());
        let autopilot=crate::autopilot::status();
        let expected=crate::autopilot::enabled()||crate::learning::enabled();
        let mut faults=live_problems(connected,pairing,expected&&!starting,autopilot["worker_running"]==true,autopilot["live_event_gate_ready"]==true,s.guardian.stopped.load(Ordering::Acquire),queue.is_some());
        let mut functional_sample_complete=false;
        if loaded{if let Some((expired,success))=queue.as_ref().and_then(|q|q["expired_total"].as_u64().zip(q["successful_terminal_total"].as_u64())){
            functional_sample_complete=true;
            functional.sample(autopilot["job_errors"].as_u64().unwrap_or(0),autopilot["jobs_dropped"].as_u64().unwrap_or(0),expired,success);
        }}
        // Without a new measurement the faults already observed stay.
        faults.extend(functional.faults.iter().copied());
        let (resources,pressure)=resource_sample(&s.root,s.guardian.resource_pressure.load(Ordering::Acquire));
        s.guardian.resource_pressure.store(pressure,Ordering::Release);
        if pressure&1!=0{faults.push("memory_high");}
        if pressure&2!=0{faults.push("disk_low");}
        // The shared cleanup path performs expiry and supersession only. It never claims work.
        let queue_repair=if s.guardian.recovery_enabled&&pressure==0{
            s.guardian.begin("queue_repair");
            let st=s.store.clone();
            match tokio::task::spawn_blocking(move||st.guardian_reconcile_queue()).await{
                Ok(Ok(v))=>{let _=s.guardian.finish("queue_repair",Outcome::Healthy);v},
                _=>{let _=s.guardian.finish("queue_repair",Outcome::Failed);json!({"state":"failed"})}
            }
        }else{let _=s.guardian.finish("queue_repair",Outcome::Skipped);json!({"state":"deferred"})};
        let log_health=if pressure==0{
            s.guardian.begin("operational_log");let st=s.store.clone();
            let v=tokio::task::spawn_blocking(move||crate::ops_log::flush(&st)).await.ok().and_then(Result::ok).unwrap_or(json!({"state":"unavailable"}));
            let output_errors=v["output_errors"].as_u64().unwrap_or(last_log_output_errors);
            let bad=v["state"]=="unavailable"||v["new_missing"].as_i64().unwrap_or(0)>0||output_errors>last_log_output_errors;
            last_log_output_errors=output_errors;
            let _=s.guardian.finish("operational_log",if bad{Outcome::Failed}else{Outcome::Healthy});v
        }else{let _=s.guardian.finish("operational_log",Outcome::Skipped);json!({"state":"deferred"})};
        s.guardian.begin("calendar_adapter_health");
        let calendar_adapters=tokio::time::timeout(Duration::from_secs(2),crate::calendar::guardian_adapter_health(&s.calendar)).await.unwrap_or(json!({"state":"unavailable"}));
        let _=s.guardian.finish("calendar_adapter_health",adapter_outcome(&calendar_adapters));
        // Freshness is independently measured; successful last sync is not an unlimited guarantee.
        s.guardian.begin("external_recovery_point");
        let root=s.root.clone();let external_point=tokio::task::spawn_blocking(move||crate::backup::external_health(&root,chrono::Utc::now())).await.unwrap_or(json!({"state":"unavailable"}));
        let backup_outcome=match external_point["state"].as_str(){Some("fresh")=>Outcome::Healthy,Some("not_configured")=>Outcome::Skipped,_=>Outcome::Failed};
        let _=s.guardian.finish("external_recovery_point",backup_outcome);
        if backup_outcome==Outcome::Failed{faults.push("backup_stale");}
        let probe=active_provider_recovery(&s,queue.as_ref(),pressure,starting).await;
        let circuits=crate::provider_circuit::status();
        if circuits["models"].as_array().is_some_and(|rows|rows.iter().any(|r|matches!(r["state"].as_str(),Some("open"|"half_open"|"awaiting_probe")))){faults.push("ai_unreachable");}
        if crate::config::ai()&&s.store.budget_spent().unwrap_or(false){faults.push("ai_budget");}
        let workers=s.guardian.status()["workers"].take();
        if ["calendar_availability","calendar_adapter_health"].iter().any(|w|workers[*w]["consecutive_failures"].as_u64().unwrap_or(0)>0){faults.push("calendar_unreachable");}
        let failing=failing_jobs(&workers);
        if !failing.is_empty(){faults.push("background_work_failing");}

        pending.extend(tracker.observe(&faults,now));
        let open=tracker.open();
        let blocking=open.iter().find(|(k,_)|k.blocks);
        BLOCKED_SINCE.store(blocking.map(|(_,since)|*since).unwrap_or(0),Ordering::Release);
        if let Ok(mut b)=BLOCKED_BY.lock(){*b=blocking.map(|(k,_)|k.key).unwrap_or("");}
        // A live call is never cut: the restart waits for it to end.
        let free=s.call.try_lock().is_ok_and(|c|c.is_none());
        let restart=if s.guardian.recovery_enabled&&free{tracker.restart_due(&faults,&past,now)}else{None};
        if let Ok(mut snapshot)=s.guardian.runtime.lock(){
            *snapshot=json!({"summary":problems::summary(&open,starting,s.guardian.recovery_enabled,now),"checked_at":chrono::Utc::now().to_rfc3339(),"startup_grace":starting,"faults":faults,"failing_jobs":failing,
                "functional_sample_complete":functional_sample_complete,"connected":connected,"client_running":s.client_running.load(Ordering::Acquire),"autopilot_expected":expected,
                "autopilot_worker_running":autopilot["worker_running"],"live_gate_ready":autopilot["live_event_gate_ready"],
                "ingest_errors":s.ingest_errors.load(Ordering::Relaxed),"queue":queue,"queue_repair":queue_repair,"log_health":log_health,"calendar_adapters":calendar_adapters,"external_recovery_point":external_point,
                "provider_probe":probe,"provider_circuits":circuits,"resources":resources,"restarts":past,"claude":{"connected":claude::connected(),"last_call":calls.as_ref().and_then(|c|c.first()).map(|c|json!({"at":c.at,"reason":c.reason,"refused":c.refused}))},"maintenance_deferred":!s.guardian.maintenance_allowed()});
        }
        let (opened,recovered)=runtime_fault_transitions(&last_faults,&faults);
        for fault in opened{crate::ops_log::emit("guardian","fault_open",fault,1,0);}
        for fault in recovered{crate::ops_log::emit("guardian","fault_recovered",fault,1,0);}
        if last_log_at.is_none_or(|t|t.elapsed()>=Duration::from_secs(3600)){
            crate::ops_log::emit("guardian","runtime_check",if open.is_empty(){"healthy"}else{"attention"},open.len() as u64,0);last_log_at=Some(Instant::now());
        }
        last_faults=faults;
        let st=s.store.clone();
        let changes=std::mem::take(&mut pending);
        let (changes,saved)=tokio::task::spawn_blocking(move||{
            if let Some(reason)=restart{if let Ok(mut c)=st.0.lock(){let _=record_repair(&mut c,"runtime_restart",1,&json!({"reason":reason}),now*1000);}}
            let saved=problems::save(&st,&changes,now).is_ok();(changes,saved)
        }).await.unwrap_or_default();
        if saved{tell_owner(&s,&changes).await}else{pending=changes}
        // Without the record of earlier calls it stays silent: better no call than one per round.
        if let Some(reason)=calls.filter(|_|!starting&&restart.is_none()&&claude::connected()).and_then(|c|claude::due(&open,&past,&c,now)){
            let text=claude::report(reason,&open,&past,&failing,now);
            tokio::spawn(claude::call(s.clone(),reason,text,now));
        }
        // Only a completed round counts as a sign of life.
        beat();
        if let Some(reason)=restart{
            crate::ops_log::emit("guardian","runtime_restart",reason,1,0);
            s.guardian.restart.notify_one();
        }
        tokio::time::sleep(s.guardian.finish("runtime",Outcome::Healthy)).await;
    }
}
/// The phone notification goes out from the durable outbox. Without one, Ghost
/// writes in the owner's own chat, when WhatsApp works.
async fn tell_owner(s:&Arc<crate::App>,changes:&[problems::Change]){
    if crate::bark::enabled(&s.store){return}
    for ch in changes.iter().filter(|c|problems::kind(c.key).is_some_and(|k|k.tells(c.opened))){
        if let Ok(Some((title,text)))=problems::notice(&s.store,ch.key,if ch.opened{"attention"}else{"healthy"}){
            let _=crate::companion::tell(s,&format!("{title}. {text}")).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local(now: Instant) -> Worker {
        Worker::new(Spec { normal_secs: 1800, max_run_secs: 300, local_retry: true }, now)
    }
    #[test] fn bounded_backoff_and_reset_after_success() {
        let now = Instant::now();
        let mut w = local(now);
        for expected in [30, 60, 120, 300, 300] {
            w.begin(now);
            assert_eq!(w.finish(now, Outcome::Failed, true).0, expected);
        }
        assert_eq!(w.state(now), "recovering");
        assert_eq!(w.recovery_attempts, 5);
        assert_eq!(w.finish(now, Outcome::Healthy, true).0, 1800);
        assert_eq!(w.failures, 0);
        assert_eq!(w.finish(now, Outcome::Failed, true).0, 30);
    }
    #[test] fn dry_run_never_accelerates() {
        let now = Instant::now();
        let mut w = local(now);
        assert_eq!(w.finish(now, Outcome::Failed, false), (1800, true));
        assert_eq!(w.recovery_attempts, 0);
    }
    #[test] fn external_operations_not_accelerated() {
        let now = Instant::now();
        let mut w = Worker::new(Spec { normal_secs: 3600, max_run_secs: 600, local_retry: false }, now);
        assert_eq!(w.finish(now, Outcome::Failed, true), (3600, false));
        assert_eq!(w.recovery_attempts, 0);
    }
    #[test] fn stalled_and_missing_heartbeat_are_not_green() {
        let now = Instant::now();
        let mut w = local(now);
        w.begin(now);
        assert_eq!(w.state(now + Duration::from_secs(301)), "stalled");
        w.finish(now, Outcome::Healthy, true);
        assert_eq!(w.state(now + Duration::from_secs(1921)), "heartbeat_overdue");
    }
    #[test] fn a_disabled_autopilot_is_not_a_fault() {
        assert!(live_problems(true,false,false,false,false,false,true).is_empty());
        assert_eq!(live_problems(true,false,true,false,false,false,true),["worker_stopped"]);
        assert_eq!(live_problems(true,false,true,true,false,false,true),["live_gate_not_ready"]);
        assert_eq!(live_problems(false,false,true,true,false,false,false),["whatsapp_disconnected","archive_unreadable"]);
        // A session that needs the QR is not a network problem: only the owner can fix it.
        assert_eq!(live_problems(false,true,true,true,false,false,true),["whatsapp_logged_out"]);
        assert_eq!(live_problems(true,false,false,false,false,true,true),["worker_stopped"]);
    }
    #[test] fn idle_cycle_does_not_clear_a_persistence_fault() {
        let now=Instant::now();
        let mut w=local(now);
        w.finish(now,Outcome::Failed,true);
        w.finish(now,Outcome::Skipped,true);
        assert_eq!(w.failures,1);
        assert_eq!(w.state(now),"degraded");
        w.finish(now,Outcome::Healthy,true);
        assert_eq!(w.failures,0);
        assert_eq!(w.state(now),"healthy");
    }
    #[test] fn skipped_does_not_invent_success() {
        let now = Instant::now();
        let mut w = local(now);
        w.finish(now, Outcome::Skipped, true);
        assert_eq!(w.state(now), "skipped");
        assert!(w.last_success.is_none());
    }
}

#[cfg(test)]
mod outside_tests{
    use super::*;
    #[test]fn the_outside_sees_a_hang_and_a_lasting_block_only(){
        assert_eq!(outside(30,"",0),(true,""));
        assert_eq!(outside(30,"whatsapp_disconnected",600),(true,""));
        assert_eq!(outside(30,"whatsapp_disconnected",1800),(false,"whatsapp_disconnected"));
        assert_eq!(outside(300,"",0),(false,"stalled"));
    }
    #[test]fn the_watchdog_acts_only_when_checks_stop(){
        let left=AtomicI64::new(5);let age=||if left.fetch_sub(1,Ordering::AcqRel)>0{10}else{600};
        let mut ended=false;
        watch(Duration::from_millis(1),600,age,||ended=true);
        assert!(ended);assert_eq!(left.load(Ordering::Acquire),-1);
    }
    #[test]fn the_calendar_and_the_monitor_are_not_background_jobs(){
        let v=json!({"runtime":{"consecutive_failures":9},"calendar_availability":{"consecutive_failures":2},"style_training":{"state":"degraded","consecutive_failures":1},"memory_backfill":{"state":"stalled","consecutive_failures":0},"backup_local":{"state":"healthy","consecutive_failures":0}});
        assert_eq!(failing_jobs(&v),["memory_backfill","style_training"]);
    }
}

#[cfg(test)]
mod live_tests{
    use super::*;
    use whatsapp_rust::prelude::*;
    async fn app(recovery:bool)->(Arc<crate::App>,std::path::PathBuf){
        let root=std::env::temp_dir().join(format!("ghostanswer-guardian-{}",rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        // Never spawned: nothing here reaches WhatsApp.
        let bot=Bot::builder().with_backend(SqliteStore::open(root.join("wa.db").to_str().unwrap()).await.unwrap()).build().await.unwrap();
        let store=Arc::new(crate::store::Store::open(&root.join("test.db")).unwrap());
        (Arc::new(crate::App{root:root.clone(),guardian:Arc::new(Guardian::new(recovery)),calendar:crate::calendar::Calendar::new(root.clone(),store.clone()).unwrap(),token:"fixture".into(),mcp_token:"fixture".into(),client:bot.client(),connected:Arc::new(AtomicBool::new(true)),qr:Arc::new(Mutex::new(None)),store,offers:Arc::new(Mutex::new(std::collections::HashMap::new())),call:tokio::sync::Mutex::new(None),writes:false,ingest_errors:Arc::new(AtomicU64::new(0)),client_running:AtomicBool::new(true)}),root)
    }
    async fn asks_for_restart(s:&Arc<crate::App>)->bool{
        // One whole round: a request, if there is one, comes before the round ends.
        let ended=||s.guardian.workers.lock().unwrap()["runtime"].finished;
        let before=ended();
        let watch=tokio::spawn(monitor(s.clone()));
        tokio::time::timeout(Duration::from_secs(20),async{while ended()==before{tokio::time::sleep(Duration::from_millis(5)).await}}).await.expect("no round");
        watch.abort();
        tokio::time::timeout(Duration::from_millis(50),s.guardian.restart_requested()).await.is_ok()
    }
    #[tokio::test(flavor="multi_thread")]async fn a_crash_in_a_vital_part_restarts_ghost(){
        let (s,root)=app(true).await;
        // Healthy, and a part that is simply switched off: nothing to do.
        critical(s.clone(),"calls",false,async{}).await;
        assert!(!asks_for_restart(&s).await);
        assert_eq!(s.guardian.status()["state"],"checking");
        critical(s.clone(),"autopilot",true,async{panic!("fixture crash")}).await;
        assert!(asks_for_restart(&s).await);
        assert_eq!(problems::restarts(&s.store).unwrap().len(),1);
        // It just restarted: a second crash waits, so a broken part cannot spin.
        assert!(!asks_for_restart(&s).await);
        let _=std::fs::remove_dir_all(root);
    }
    #[tokio::test(flavor="multi_thread")]async fn observe_only_never_restarts(){
        let (s,root)=app(false).await;
        critical(s.clone(),"autopilot",true,async{}).await;
        assert!(!asks_for_restart(&s).await);
        assert_eq!(s.guardian.status()["runtime"]["faults"][0],"worker_stopped");
        let _=std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]mod supervisor_tests{
 use super::*;
 #[test]fn disabled_recovery_stops_but_enabled_never_exhausts(){
    assert_eq!(restart_delay(false,0),None);
    for (i,d) in [30,60,120].into_iter().enumerate(){assert_eq!(restart_delay(true,i as u32),Some(Duration::from_secs(d)));}
    assert_eq!(restart_delay(true,3),Some(Duration::from_secs(300)));assert_eq!(restart_delay(true,u32::MAX),Some(Duration::from_secs(300)));
 }
}

#[cfg(test)]mod pressure_tests{
 use super::*;
 #[test]fn resource_pressure_hysteresis_does_not_invent_recovery(){
   let free=Some(512*1024*1024);
   assert_eq!(pressure_state(0,Some(91.0),free),1);
   assert_eq!(pressure_state(1,Some(85.0),free),1);
   assert_eq!(pressure_state(1,None,free),1);
   assert_eq!(pressure_state(1,Some(70.0),free),0);
   assert_eq!(pressure_state(0,Some(20.0),Some(64*1024*1024)),2);
   assert_eq!(pressure_state(2,None,free),0);
   assert_eq!(pressure_state(0,None,None),0);
 }
}

#[cfg(test)]
mod functional_tests{
 use super::*;
 #[test]fn historical_counts_do_not_trigger_and_new_failures_latch(){
   let mut h=FunctionalHealth::default();
   assert!(h.sample(8,3,4,0).is_empty());
   assert_eq!(h.sample(9,3,5,0),vec!["reply_errors","reply_expired"]);
   assert_eq!(h.sample(9,3,5,0).len(),2);
   assert_eq!(h.sample(9,3,5,0).len(),2);
   assert_eq!(h.sample(9,3,5,0).len(),2);
   assert!(h.sample(9,3,5,1).is_empty());
 }
 #[test]fn counter_reset_is_not_a_new_failure(){
   let mut h=FunctionalHealth::default();
   h.sample(9,3,5,0);
   assert!(h.sample(0,0,0,0).is_empty());
   assert_eq!(h.sample(0,1,0,0),vec!["messages_dropped"]);
 }
}

#[cfg(test)]mod durable_functional_tests{
 use super::*;
 #[test]fn a_restored_fault_requires_positive_progress(){
  let mut h=restore_functional(&[("reply_expired".into(),1),("whatsapp_disconnected".into(),1)]);
  assert_eq!(h.sample(0,0,9,10),vec!["reply_expired"]);
  for _ in 0..5{assert_eq!(h.sample(0,0,9,10),vec!["reply_expired"]);}
  assert!(h.sample(0,0,9,11).is_empty());
 }
}

#[cfg(test)]mod active_probe_tests{
 use super::*;
 #[test]fn persisted_cooldown_survives_restart_and_clock_regression(){
    let now=86400;let a=probe_reservation(&Value::Null,now).unwrap();
    assert!(probe_reservation(&a,now+59).is_none());
    assert!(probe_reservation(&a,now-1).is_none());
    let b=probe_reservation(&a,now+60).unwrap();
    let c=probe_reservation(&b,now+120).unwrap();
    let d=probe_reservation(&c,now+180).unwrap();
    assert_eq!(probe_reservation(&d,now+240).unwrap()["count"],5);
    assert_eq!(probe_reservation(&d,now+86400).unwrap()["count"],1);
    assert!(probe_reservation(&json!({"bad":true}),now).is_none());
 }
}

#[cfg(test)]mod memory_backlog_tests{use super::*;
#[test]fn backlog_delay_is_recorded_but_never_overrides_failure_recovery(){let g=Guardian::new(true);g.begin("memory_backfill");assert_eq!(g.finish_with_delay("memory_backfill",Outcome::Healthy,Some(30)),Duration::from_secs(30));assert_eq!(g.workers.lock().unwrap()["memory_backfill"].next_secs,30);g.begin("memory_backfill");let d=g.finish_with_delay("memory_backfill",Outcome::Failed,Some(15));assert_eq!(d.as_secs(),FAST_RETRY[0]);g.begin("memory_backfill");assert_eq!(g.finish("memory_backfill",Outcome::Healthy),Duration::from_secs(900));}}

#[cfg(test)]mod v17_drain_schedule_tests{use super::*;
 #[test]fn successful_history_can_continue_immediately_but_errors_back_off(){
  let g=Guardian::new(true);g.begin("memory_backfill");
  assert_eq!(g.finish_with_delay("memory_backfill",Outcome::Healthy,Some(1)),Duration::from_secs(1));
  g.begin("memory_backfill");assert!(g.finish_with_delay("memory_backfill",Outcome::Failed,Some(1)).as_secs()>1);
 }
}

fn adapter_outcome(v:&Value)->Outcome{
    if v["state"]=="unavailable"{return Outcome::Failed}
    let apple=&v["icloud"];let google=&v["google"];
    let configured=apple["credentials_present"]==true||google["configured"]==true;
    if !configured{return Outcome::Skipped}
    if apple["credentials_present"]==true&&(apple["configured"]!=true||apple["verified"]!=true){return Outcome::Failed}
    if google["configured"]==true&&(google["connected"]!=true||google["selected_scope_valid"]!=true){return Outcome::Failed}
    // Google connection evidence is not a live availability test.
    if google["configured"]==true{return Outcome::Skipped}
    Outcome::Healthy
}
pub(crate) fn qualification_test()->anyhow::Result<()>{
    anyhow::ensure!(cfg!(panic="unwind"),"Guardian requires unwind-enabled shipping binary");
    // Pure fixture: no account, network or production state is initialized.
    let captured=std::panic::catch_unwind(||panic!("synthetic Guardian recovery fixture"));
    anyhow::ensure!(captured.is_err(),"panic recovery unavailable");
    let g=Guardian::new(true);g.begin("queue_repair");g.finish("queue_repair",Outcome::Failed);
    anyhow::ensure!(g.status()["workers"]["queue_repair"]["consecutive_failures"]==1,"failure not recorded");
    g.begin("queue_repair");g.finish("queue_repair",Outcome::Healthy);
    anyhow::ensure!(g.status()["workers"]["queue_repair"]["consecutive_failures"]==0,"recovery not recorded");
    println!("GHOSTANSWER_QUALIFICATION guardian_release_recovery=pass synthetic=true");Ok(())
}
#[cfg(test)]mod adapter_tests{use super::*;#[test]fn configured_but_unverified_is_not_healthy(){assert_eq!(adapter_outcome(&json!({"icloud":{"credentials_present":true,"configured":true,"verified":false}})),Outcome::Failed);assert_eq!(adapter_outcome(&json!({"google":{"configured":true,"connected":true,"selected_scope_valid":true}})),Outcome::Skipped);assert_eq!(adapter_outcome(&json!({"icloud":{"credentials_present":true,"configured":true,"verified":true}})),Outcome::Healthy);}}
