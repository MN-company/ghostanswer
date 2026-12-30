// What a plugin is given, here and in plugins/plugin.mjs. Everything else in the engine is plain JavaScript.
(()=>{
const line=globalThis.__ghost;delete globalThis.__ghost;
const ask=(op,more)=>{const r=JSON.parse(line(JSON.stringify({op,...more})));if(r.error!==undefined)throw new Error(r.error);return r.value};
const text=v=>typeof v==="string"?v:String(v??"");
const log=(...a)=>{ask("log",{text:a.map(v=>typeof v==="string"?v:JSON.stringify(v)).join(" ")})};
globalThis.console={log,info:log,warn:log,error:log,debug:log};
return async(plugin,raw)=>{
  const job=JSON.parse(raw);
  const ghost=Object.freeze({
    settings:Object.freeze(job.settings),now:job.now,timezone:job.timezone,
    fetch:async(url,o={})=>{
      const headers={...(o.headers||{})};let body=o.body;
      if(body!==undefined&&typeof body!=="string"){body=JSON.stringify(body);if(!Object.keys(headers).some(h=>h.toLowerCase()==="content-type"))headers["content-type"]="application/json"}
      const r=ask("fetch",{url:text(url),method:text(o.method||"GET"),query:o.query,headers,body});
      return{status:r.status,ok:r.status>=200&&r.status<300,headers:r.headers,text:async()=>r.body,json:async()=>JSON.parse(r.body)};
    },
    tell:async t=>ask("tell",{text:text(t)}),
    draft:async(chat,t,why)=>ask("draft",{chat:text(chat?.id??chat),text:text(t),why:text(why)}),
    store:Object.freeze({
      get:async key=>ask("get",{key:text(key)}),set:async(key,value)=>ask("set",{key:text(key),value:value??null}),
      delete:async key=>ask("set",{key:text(key),value:null}),keys:async()=>ask("keys",{})}),
  });
  const own=(o,k)=>o&&Object.prototype.hasOwnProperty.call(o,k)&&typeof o[k]==="function"?o[k]:null;
  let out;
  if(job.kind==="action"){const f=own(plugin?.actions,job.action);if(!f)throw new Error("actions."+job.action+" is not a function");out=await f.call(plugin.actions,job.input,ghost)}
  else if(job.kind==="schedule"){const f=own(plugin,"schedule");if(!f)throw new Error("schedule is not a function");out=await f.call(plugin,ghost)}
  else{const f=own(plugin?.on,job.event.type);if(!f)throw new Error("on."+job.event.type+" is not a function");out=await f.call(plugin.on,job.event,ghost)}
  return JSON.stringify(out??null)??"null";
}})()
