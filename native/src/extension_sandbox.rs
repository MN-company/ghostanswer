//! Where a plugin's own code runs: a process of its own, started for one job and gone after
//! it. The JavaScript engine sits behind the document sandbox (no files, no network, no other
//! process) and can only ask Ghost, one JSON line at a time. What it asks is decided in
//! extensions.rs, which trusts nothing that comes from here.
use anyhow::{Context, Result, bail, ensure};
use rquickjs::{CatchResultExt, Context as Engine, Function, Module, Promise, Runtime, Value as Js};
use serde_json::{Value, json};
use std::{cell::RefCell, io::{BufRead, BufReader, Read, Write}, rc::Rc};

/// One line in either direction.
const LINE: u64 = 4 << 20;
const MEMORY: usize = 64 << 20;
const STACK: usize = 512 << 10;
const WALL: &str = "45s";
/// The whole of what a plugin is given. Everything else in the engine is plain JavaScript.
const GHOST: &str = include_str!("extension_ghost.js");

// ---- inside the process ----

pub(crate) fn worker() -> Result<()> {
    crate::document_sandbox::enter()?;
    engine(BufReader::new(std::io::stdin()), std::io::stdout())
}
type Wire = Rc<RefCell<(Box<dyn BufRead>, Box<dyn Write>)>>;
fn engine(input: impl BufRead + 'static, output: impl Write + 'static) -> Result<()> {
    let wire: Wire = Rc::new(RefCell::new((Box::new(input), Box::new(output))));
    let job: Value = serde_json::from_str(&read(&mut wire.borrow_mut().0)?.context("no job")?)?;
    let last = match execute(&wire, &job) { Ok(v) => json!({"done":v}), Err(e) => json!({"failed":e.to_string()}) };
    write(&mut wire.borrow_mut().1, &last)
}
fn execute(wire: &Wire, job: &Value) -> Result<Value> {
    let rt = Runtime::new()?;
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(STACK);
    let context = Engine::full(&rt)?;
    context.with(|ctx| -> Result<Value> {
        let wire = wire.clone();
        // Nobody answering means Ghost has gone away: nothing here can be told any more.
        let line = Function::new(ctx.clone(), move |ask: String| -> String {
            let mut w = wire.borrow_mut();
            let answer = write_raw(&mut w.1, &ask).and_then(|()| read(&mut w.0));
            answer.ok().flatten().unwrap_or_else(|| std::process::exit(3))
        })?;
        ctx.globals().set("__ghost", line)?;
        let wrong = |e: rquickjs::CaughtError<'_>| anyhow::anyhow!("{}", said(&e));
        let run: Function = ctx.eval(GHOST).catch(&ctx).map_err(wrong)?;
        let code = job["code"].as_str().context("no code")?;
        let (module, loaded) = Module::declare(ctx.clone(), "plugin", code).and_then(|m| m.eval()).catch(&ctx).map_err(wrong)?;
        loaded.finish::<()>().catch(&ctx).map_err(wrong)?;
        let plugin: Js = module.get("default").catch(&ctx).map_err(wrong)?;
        let mut what = job.clone();
        if let Some(o) = what.as_object_mut() { o.remove("code"); }
        let done: Promise = run.call((plugin, what.to_string())).catch(&ctx).map_err(wrong)?;
        let out: String = done.finish().catch(&ctx).map_err(wrong)?;
        Ok(serde_json::from_str(&out)?)
    })
}
/// The error as its author would look for it: the message and where it happened.
fn said(e: &rquickjs::CaughtError<'_>) -> String {
    let text = match e {
        rquickjs::CaughtError::Exception(x) => {
            let at = x.stack().and_then(|s| s.lines().map(str::trim).find(|l| l.contains("plugin:")).map(str::to_owned)).unwrap_or_default();
            format!("{} {at}", x.message().unwrap_or_default())
        }
        rquickjs::CaughtError::Error(rquickjs::Error::WouldBlock) => "it waits for something that never happens".into(),
        other => other.to_string(),
    };
    text.trim().chars().take(400).collect()
}
fn read(r: &mut impl BufRead) -> Result<Option<String>> {
    let mut line = Vec::new();
    r.by_ref().take(LINE).read_until(b'\n', &mut line)?;
    if line.is_empty() { return Ok(None) }
    ensure!(line.pop() == Some(b'\n'), "line too long");
    Ok(Some(String::from_utf8(line)?))
}
fn write_raw(w: &mut impl Write, line: &str) -> Result<()> { w.write_all(line.as_bytes())?; w.write_all(b"\n")?; Ok(w.flush()?) }
fn write(w: &mut impl Write, v: &Value) -> Result<()> { write_raw(w, &v.to_string()) }

// ---- outside it ----

/// Runs one job and answers what the plugin asks meanwhile. Blocking: up to `WALL`.
pub(crate) fn run(job: &Value, host: impl FnMut(&Value) -> Result<Value>) -> Result<Value> {
    use std::{os::unix::process::CommandExt, process::{Command, Stdio}};
    let mut cmd = Command::new("/usr/bin/timeout");
    cmd.arg("--signal=KILL").arg(WALL).arg(std::env::current_exe()?).arg("plugin-worker")
        .process_group(0).env_clear().current_dir("/").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe { cmd.pre_exec(|| {
        let cpu = libc::rlimit { rlim_cur: 5, rlim_max: 6 };
        let memory = libc::rlimit { rlim_cur: 256 << 20, rlim_max: 256 << 20 };
        if libc::setrlimit(libc::RLIMIT_CPU, &cpu) != 0 || libc::setrlimit(libc::RLIMIT_AS, &memory) != 0 { return Err(std::io::Error::last_os_error()) }
        Ok(())
    }); }
    let mut child = cmd.spawn()?;
    let (input, output) = (child.stdin.take().context("plugin input")?, child.stdout.take().context("plugin output")?);
    let out = converse(job, BufReader::new(output), input, host);
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
    let _ = child.kill();
    let _ = child.wait();
    out
}
fn converse(job: &Value, mut from: impl BufRead, mut to: impl Write, mut host: impl FnMut(&Value) -> Result<Value>) -> Result<Value> {
    const STOPPED: &str = "stopped: too slow, or too much memory";
    write(&mut to, job).context(STOPPED)?;
    loop {
        let Ok(Some(line)) = read(&mut from) else { bail!(STOPPED) };
        let v: Value = serde_json::from_str(&line).context(STOPPED)?;
        if let Some(e) = v["failed"].as_str() { bail!("{}", e.chars().take(400).collect::<String>()) }
        if let Some(done) = v.get("done") { return Ok(done.clone()) }
        let answer = match host(&v) { Ok(value) => json!({"value":value}), Err(e) => json!({"error":e.to_string()}) };
        write(&mut to, &answer).context(STOPPED)?;
    }
}
/// The real process, as in the image: it answers, and cannot open anything.
pub(crate) fn qualification_test() -> Result<()> {
    let job = |code: &str| json!({"kind":"action","action":"a","input":{"n":20},"settings":{},"now":"","timezone":"","code":code});
    let out = run(&job("export default{actions:{a:async(i,g)=>i.n+await g.store.get('x')}}"), |q| { ensure!(q["op"] == "get", "unexpected"); Ok(json!(22)) })?;
    ensure!(out == 42, "plugin worker gave {out}");
    let started = std::time::Instant::now();
    for bad in ["export default{actions:{a(){for(;;);}}}", "export default{actions:{a(){let s=[];for(;;)s.push(new Array(1e5).fill(1))}}}"] { ensure!(run(&job(bad), |_| Ok(Value::Null)).is_err(), "a runaway plugin was not stopped") }
    ensure!(started.elapsed().as_secs() < 20, "a runaway plugin lived too long");
    println!("plugin-qualification: a plugin runs in its own process, and a runaway one is stopped");
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// The same engine and the same lines, in a thread instead of a sandboxed process.
    pub(crate) fn run_here(job: &Value, host: impl FnMut(&Value) -> Result<Value>) -> Result<Value> {
        let ((a, b), (c, d)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
        let t = std::thread::Builder::new().stack_size(4 << 20).spawn(move || { let _ = engine(BufReader::new(a), d); }).unwrap();
        let out = converse(job, BufReader::new(c), b, host);
        t.join().unwrap();
        out
    }
    fn act(code: &str, host: impl FnMut(&Value) -> Result<Value>) -> Result<Value> {
        run_here(&json!({"kind":"action","action":"a","input":{"n":2},"settings":{"city":"Roma"},"now":"2026-12-30T10:00:00+01:00","timezone":"Europe/Rome","code":code}), host)
    }
    #[test]
    fn a_plugin_answers_and_asks_only_through_ghost() {
        let mut asked = vec![];
        let out = act("const twice=n=>n*2;export default{actions:{async a(input,ghost){const r=await ghost.fetch('https://x.test/a',{method:'POST',body:{q:1},query:{z:2}});const v=await r.json();await ghost.store.set('k',[1]);await ghost.tell('ciao');return{n:twice(input.n),city:ghost.settings.city,v,ok:r.ok}}}}",
            |q| { asked.push(q.clone()); Ok(match q["op"].as_str().unwrap() { "fetch" => json!({"status":201,"headers":{},"body":"{\"a\":1}"}), _ => json!(true) }) }).unwrap();
        assert_eq!(out, json!({"n":4,"city":"Roma","v":{"a":1},"ok":true}));
        assert_eq!(asked[0], json!({"op":"fetch","url":"https://x.test/a","method":"POST","query":{"z":2},"headers":{"content-type":"application/json"},"body":"{\"q\":1}"}));
        assert_eq!((&asked[1], &asked[2]), (&json!({"op":"set","key":"k","value":[1]}), &json!({"op":"tell","text":"ciao"})));
    }
    #[test]
    fn nothing_of_the_system_is_within_reach() {
        let out = act("export default{actions:{a:()=>['process','require','fetch','XMLHttpRequest','Deno','std','os','__ghost','Worker'].filter(k=>k in globalThis)}}", |_| bail!("no")).unwrap();
        assert_eq!(out, json!([]));
        for code in ["import * as os from 'os';export default{actions:{a:()=>1}}", "export default{actions:{a:async()=>{await import('./x.js')}}}"] { assert!(act(code, |_| bail!("no")).is_err(), "{code}") }
    }
    #[test]
    fn mistakes_come_back_as_words() {
        let no = |_: &Value| -> Result<Value> { bail!("host not allowed: x.test") };
        for (code, want) in [("export default{actions:{a(){throw new Error('manca la città')}}}", "manca la città"), ("export default{", "plugin"), ("export default{actions:{}}", "actions.a is not a function"), ("export default 1", "actions.a is not a function"),
            ("export const x=1", ""), ("export default{actions:{a:()=>new Promise(()=>{})}}", "never happens"), ("export default{actions:{a:async(i,g)=>g.fetch('https://x.test')}}", "host not allowed: x.test"),
            ("export default{actions:{a(){let s=[];for(;;)s.push(new Array(1e5).fill(1))}}}", ""), ("export default{actions:{a(){const f=()=>f()+1;return f()}}}", "")] {
            let e = act(code, no).unwrap_err().to_string(); assert!(e.contains(want), "{code}: {e}");
        }
        assert_eq!(act("export default{actions:{a(){}}}", no).unwrap(), Value::Null);
    }
}
