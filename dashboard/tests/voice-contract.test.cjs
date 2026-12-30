// Runs with node --test dashboard/tests/voice-contract.test.cjs.
// Real dashboard source, synthetic DOM and deterministic API fixture. No network.
const test=require("node:test");
const assert=require("node:assert/strict");
const fs=require("node:fs");
const path=require("node:path");
const js=fs.readFileSync(path.join(__dirname,"../dashboard.js"),"utf8");
const html=fs.readFileSync(path.join(__dirname,"../index.html"),"utf8");
class El {
  constructor(){this.children=[];this.parentElement={addEventListener(){}};this.hidden=false;this.textContent="";this.classList={toggle(){},add(){},remove(){}};this.scrollHeight=0;this.scrollTop=0;this.clientHeight=100;this.value="";}
  append(...e){this.children.push(...e)}
  replaceChildren(...e){this.children=e}
  setAttribute(){} removeAttribute(){} addEventListener(){}
  querySelector(){return new El()}
  querySelectorAll(){return []}
  focus(){} reset(){this.value="";}
}
function fixture(hash=""){
  const ids=new Map([...html.matchAll(/\bid="([^"]+)"/g)].map(x=>[x[1],new El()]));
  const document={getElementById:id=>{if(!ids.has(id))throw Error("missing "+id);return ids.get(id)},createElement:()=>new El(),addEventListener(){},hidden:false,documentElement:new El(),hasFocus(){return true}};
  const sampleCall={id:"call-fixture",recipient:"123@s.whatsapp.net",name:"Test",direction:"inbound",created:Date.now()/1000-5,active:true,state:"media_ready",media_verified:true};
  const requests=[],reply={};
  const models={text:"gemini-3.5-flash-lite",fallback:"gemini-3.8-flash",media:"gemini-3.5-flash-lite",learning:"gemini-3.5-flash-lite",reasoning:"gemini-3.8-flash",search:"gemini-3.5-flash-lite",live:"gemini-3.8-live"};
  const options=Object.fromEntries(Object.keys(models).map(r=>[r,r==="live"?[models[r]]:["gemini-3.5-flash-lite","gemini-3.6-flash","gemini-3.8-flash"]]));
  const modelSettings=()=>({selection:{...models},options,last_test:{}});
  const calls=[];let late;
  const mock=async(u,o)=>{
    const a=JSON.parse(o.body);requests.push(a.action);calls.push(a);let data={};
    switch(a.action){
      case "voice_incoming":data={offers:[{id:"offer-fixture",recipient:"456@lid",auto_in:12}]};break;
      case "voice_live":data={calls:[sampleCall]};break;
      case "voice_detail":data={live:{phase:"speaking"},transcript:[{speaker:"assistant",text:"Ciao",at_ms:1000},{speaker:"assistant",text:"test",at_ms:1100},{speaker:"recipient",text:"Pronto",at_ms:2000}],proposals:[],summary:null};break;
      case "gemini_model_settings":data=modelSettings();break;
      case "gemini_model_test":data={model:a.model,role:a.role,ok:true,latency_ms:321};break;
      case "gemini_model_save":Object.assign(models,a.changes);data={saved:true,settings:modelSettings(),tests:[{role:"text",model:models.text,ok:true,latency_ms:123}]};break;
      case "account_status":data={password_configured:true};break;
      case "today":data=reply.today||{};break;
      case "open_loops":data={loops:[]};break;
      case "favorites":data=[];break;
      case "person":data={jid:a.jid,name:"Fixture",group:a.jid.endsWith("@g.us"),level:"osserva",levels:a.jid.endsWith("@g.us")?["osserva","propone"]:["osserva","propone","risponde"],fixed_replies:false,instructions:"",revision:"rev-fixture",memories:[],work:[]};break;
      case "person_level":data={jid:a.jid,name:"Fixture",group:false,level:a.level,levels:["osserva","propone","risponde"],fixed_replies:false,instructions:"",revision:"rev-next",memories:[],work:[]};break;
      case "v18_cost_status":data={configured:false,revision:0,total:0,spent:0,remaining:null};break;
      case "v18_memory_schedule":data={scheduled:false,window:{start:"01:00",end:"06:00"}};break;
      case "memory_review_groups":data={groups:[]};break;
      case "memory_review_list":data={records:[]};break;
      case "security_fixture_late":return {status:200,ok:true,json:()=>new Promise(resolve=>{late=resolve})};
      case "voice_routing":data={default_delay:15,unknown_delay:20,rules:{"123@s.whatsapp.net":"manual"}};break;
      default:if(!reply[a.action])throw Error(a.action);data=reply[a.action];
    }
    return {status:200,ok:true,json:async()=>data};
  };
  const fn=new Function("document","navigator","window","fetch","setInterval","setTimeout","clearTimeout","AbortController","sessionStorage",js.replace("restoreSession().finally(updatePrivacyShield);","")+"\nreturn {start(){authenticated=true;showPage('voice')},refreshIncoming,refreshLive,renderRouting,loadRouting,resetVoice,openNotificationRoute,loadModelSettings,showStatus,closePanel,refreshToday,loadLessons,loadFeed,loadV18Connections,showSettingsArea,showPage,renderLoginMode,loadAccountSettings,clearSession,call,choose,contactButton};");
  const api=fn(document,{}, {location:{hash},addEventListener(){}},mock,()=>0,()=>0,()=>{},class{signal={};abort(){}},{getItem(){return null},removeItem(){}});
  return {api,ids,requests,calls,reply,finishLate(){late({private:"fixture"});}};
}
test("every literal DOM ID exists and IDs are unique",()=>{
  const ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(x=>x[1]);
  assert.equal(new Set(ids).size,ids.length);
  for(const x of js.matchAll(/\$\("([^"]+)"\)/g))assert.ok(ids.includes(x[1]),x[1]);
});
test("incoming calls, state and transcript render from API fixture",async()=>{
  const {api,ids,requests}=fixture();api.start();await api.refreshIncoming();await api.refreshLive();
  assert.equal(ids.get("voice-incoming").hidden,false);
  assert.equal(ids.get("voice-incoming-list").children.length,1);
  assert.equal(ids.get("voice-live-panel").hidden,false);
  assert.equal(ids.get("voice-live-phase").textContent,"Ghost sta parlando");
  assert.equal(ids.get("voice-live-transcript").children.length,2);
  assert.equal(ids.get("voice-live-transcript").children[0].children[1].textContent,"Ciao test");
  assert.deepEqual(requests,["voice_incoming","voice_live","voice_detail"]);
});
test("routing persistence display and private state cleared on logout",async()=>{
  const {api,ids}=fixture();api.start();await api.refreshIncoming();await api.refreshLive();await api.loadRouting();
  assert.equal(ids.get("voice-route-list").children.length,1);
  assert.equal(ids.get("voice-default-delay").value,15);
  api.resetVoice();
  assert.equal(ids.get("voice-live-transcript").children.length,0);
  assert.equal(ids.get("voice-incoming-list").children.length,0);
});

test("Bark deep link opens authenticated memory review",async()=>{const {api,ids,requests}=fixture("#memory");api.start();await api.openNotificationRoute();assert.equal(ids.get("memory-page").hidden,false);assert.equal(ids.get("voice-page").hidden,true);assert.deepEqual(requests,["memory_review_groups"])});

test("model selector tests and saves the chosen role, and clears it on logout",async()=>{
 const {api,ids,calls}=fixture();api.start();await api.loadModelSettings();
 assert.equal(ids.get("gemini-text").value,"gemini-3.5-flash-lite");
 ids.get("gemini-text").value="gemini-3.6-flash";await ids.get("gemini-test-text").onclick();
 assert.equal(calls.at(-1).model,"gemini-3.6-flash");
 await ids.get("gemini-model-form").onsubmit({preventDefault(){},submitter:new El()});
 assert.deepEqual(calls.at(-1).changes,{text:"gemini-3.6-flash"});
 assert.equal(ids.get("gemini-text").value,"gemini-3.6-flash");
 api.clearSession();assert.equal(ids.get("gemini-text").children.length,0);
});

test("mobile settings retain direct navigation and show login alternatives",async()=>{
 const {api,ids}=fixture();api.start();api.showPage("settings");
 assert.equal(ids.get("settings-page").hidden,false);
 await api.showSettingsArea("advanced");assert.equal(ids.get("settings-page").hidden,false);
 assert.equal(ids.get("setting-advanced").hidden,false);assert.equal(ids.get("setting-security").hidden,true);
 await api.showSettingsArea("security");assert.equal(ids.get("setting-advanced").hidden,true);assert.equal(ids.get("setting-security").hidden,false);
 assert.equal(ids.get("current-password-field").hidden,false);
 api.renderLoginMode(true);assert.equal(ids.get("bootstrap-field").hidden,true);assert.equal(ids.get("access").required,false);assert.equal(ids.get("recovery-toggle").hidden,false);assert.equal(ids.get("passkey-login").hidden,true);
 api.renderLoginMode(false);assert.equal(ids.get("bootstrap-field").hidden,false);assert.equal(ids.get("access").required,true);assert.equal(ids.get("recovery-toggle").disabled,true);
 await api.showSettingsArea(null);assert.equal(ids.get("settings-page").hidden,false);
});

test("logout clears memory/search and rejects late JSON from prior session",async()=>{const {api,ids,finishLate}=fixture();api.start();ids.get("memory-review-list").append(new El());ids.get("universal-results").append(new El());ids.get("v20-operations-list").append(new El());const pending=api.call("security_fixture_late");const rejected=assert.rejects(pending,/Sessione terminata/);await new Promise(setImmediate);api.clearSession();finishLate();await rejected;assert.equal(ids.get("memory-review-list").children.length,0);assert.equal(ids.get("universal-results").children.length,0);assert.equal(ids.get("v20-operations-list").children.length,0);});


test("a level is one explicit tap, and answering alone needs a second one",async()=>{
 const {api,ids,calls}=fixture();api.start();await api.choose({jid:"123@lid",name:"Fixture"});
 const [osserva,propone,risponde]=ids.get("level-options").children;assert.ok(osserva&&propone&&risponde);
 ids.get("level-confirm").hidden=true;risponde.onclick();
 assert.equal(ids.get("level-confirm").hidden,false);assert.ok(!calls.some(c=>c.action==="person_level"));
 await ids.get("level-yes").onclick();
 assert.deepEqual(calls.filter(c=>c.action==="person_level").at(-1),{action:"person_level",jid:"123@lid",level:"risponde",expected_revision:"rev-fixture",confirmed:true});
 await ids.get("level-options").children[1].onclick();
 assert.equal(calls.filter(c=>c.action==="person_level").at(-1).level,"propone");
 await api.choose({jid:"123@g.us",name:"Gruppo"});assert.equal(ids.get("level-options").children.length,2);
 api.clearSession();assert.equal(ids.get("level-options").children.length,0);assert.equal(ids.get("scope").value,"");
});

test("a chat Ghost could not finish is marked in the list, and chats are grouped by what Ghost may do",()=>{
 const {api,ids}=fixture();api.start();
 for(const state of ["needs_owner","expired","media_failed","failed_no_retry","unknown_no_retry"]){
  const [,info,time]=api.contactButton({jid:"1@lid",name:"Fixture",level:"propone",latest:{state}}).children;
  assert.match(time.className,/warn/,state);assert.notEqual(info.children[1].textContent,state);
 }
 api.showStatus({whatsapp:true,paused:false,contacts:[{jid:"1@lid",name:"Uno",level:"osserva"},{jid:"2@lid",name:"Due",level:"risponde"},{jid:"3@lid",name:"Tre",level:"propone"}]});
 const list=()=>ids.get("contacts").children;
 assert.deepEqual(list().filter(e=>/group-title/.test(e.className)).map(e=>e.className.split(" ")[1]),["risponde","propone","osserva"]);
 ids.get("name").value="due";ids.get("name").oninput();assert.equal(list().length,2);
 api.clearSession();assert.equal(list().length,0);assert.equal(ids.get("name").value,"");
});

test("a page opened from another one leads back to it",async()=>{
 const {api,ids}=fixture();api.start();api.showPage("people");await api.choose({jid:"123@lid",name:"Fixture"});
 assert.equal(ids.get("person-page").hidden,false);assert.equal(ids.get("detail-title").textContent,"Fixture");assert.equal(ids.get("today-page").hidden,true);
 await ids.get("person-memory").onclick();assert.equal(ids.get("memory-page").hidden,false);
 api.closePanel();assert.equal(ids.get("person-page").hidden,false);
 api.closePanel();assert.equal(ids.get("person-page").hidden,true);assert.equal(ids.get("people-page").hidden,false);
});

test("lessons show before and after, can be refused, and stay hidden on an older server",async()=>{
 const {api,ids,calls,reply}=fixture();await api.start();
 await api.loadLessons();assert.equal(ids.get("lessons-panel").hidden,true);
 reply.corrections={items:[{jid:"1@lid",id:"b1",name:"Uno",kind:"answered",incoming:"Ci sei?",bea:"",owner:"sì",lesson:"rispondi quando chiede conferma",at_ms:Date.now()}],weeks:[{weeks_ago:0,sent:20,corrected:1},{weeks_ago:1,sent:0,corrected:0}]};
 await api.loadLessons();assert.equal(ids.get("lessons-panel").hidden,false);
 assert.match(ids.get("lessons-trend").textContent,/1 su 20 \(5%\)\.$/);
 const [item]=ids.get("lessons").children;assert.equal(item.children[1].children[0].textContent,"Rispondi quando chiede conferma");
 reply.correction_forget={forgotten:true};await item.children[1].children[1].onclick();
 const sent=calls.find(c=>c.action==="correction_forget");assert.equal(sent.jid,"1@lid");assert.equal(sent.id,"b1");
 api.clearSession();assert.equal(ids.get("lessons").children.length,0);assert.equal(ids.get("lessons-panel").hidden,true);
});

test("health says what is wrong, never that a missing check is fine",async()=>{
 const {api,ids}=fixture();api.start();api.showStatus({whatsapp:false,paused:true,contacts:[]});
 const rows=()=>ids.get("today-status").children.filter(e=>e.children.length===2&&!/^verdict/.test(e.className)).map(e=>[e.className||"",e.children[1].textContent]);
 const verdict=ids.get("today-status").children[0];assert.equal(verdict.className,"verdict warn");assert.equal(verdict.children[0].textContent,"WhatsApp non è connesso");
 assert.deepEqual(rows(),[["warn","Non connesso"],["","Non ancora verificato"]]);
 assert.equal(ids.get("pause-label").textContent,"In pausa");
});

const all=e=>[e,...(e.children||[]).filter(c=>c instanceof El).flatMap(all)];
const named=(root,text)=>all(root).find(e=>e.textContent===text);
test("the owner teaches the words, not only whether the choice was right",async()=>{
 const {api,ids,calls,reply}=fixture();api.start();
 const item={jid:"1@lid",mid:"m1",name:"Uno",incoming:"Ci sei sabato?",bea:"sì alle 16",state:"accepted",reason:"",at_ms:Date.now(),event_updated_ms:77,reviewable:true,feedback:null,taught:null};
 reply.decisions={items:[item],more:false};reply.decision_feedback_save={saved:true};reply.answer_teach={taught:true,removed:false,everywhere:false};reply.corrections={items:[],weeks:[]};
 await api.loadFeed();const feed=ids.get("learn-feed");
 await named(feed,"Io avrei risposto così").onclick();
 const box=all(feed).find(e=>e.value==="sì alle 16");assert.ok(box,"starts from what Ghost wrote");
 box.value="ti dico domani";await all(feed).find(e=>e.onsubmit).onsubmit({preventDefault(){}});await new Promise(setImmediate);
 const said=calls.find(c=>c.action==="answer_teach");
 assert.deepEqual([said.jid,said.mid,said.event_updated_ms,said.answer,said.note,said.everywhere],["1@lid","m1",77,"ti dico domani","",false]);
 assert.equal(calls.find(c=>c.action==="decision_feedback_save").label,"correct");
 api.clearSession();assert.equal(feed.children.length,0);
});
test("a decision sits inside its conversation, and more of it opens in place",async()=>{
 const {api,ids,calls,reply}=fixture();api.start();reply.corrections={items:[],weeks:[]};
 const m=(id,who,text,answer)=>({id,who,text,media:"",at_ms:1000,answer});
 const item={jid:"1@lid",mid:"m1",name:"Uno",incoming:"Ci sei sabato?",bea:"sì alle 16",state:"accepted",reason:"",at_ms:Date.now(),event_updated_ms:77,reviewable:true,feedback:null,taught:null,
  context:{before:[m("a","owner","ehi")],after:[m("b","contact","rispondi?",false),m("c","bea","sì alle 16",true),m("d","owner","no scusa",false)],earlier:true,later:false}};
 reply.decisions={items:[item],more:false};await api.loadFeed();const feed=ids.get("learn-feed"),texts=()=>all(feed).filter(e=>/^bubble/.test(e.className||"")).map(e=>e.textContent);
 assert.deepEqual(texts(),["ehi","Ci sei sabato?","rispondi?","sì alle 16","no scusa"],"in order, and Ghost's answer only once");
 await named(feed,"Io avrei risposto così").onclick();const box=all(feed).find(e=>e.value==="sì alle 16");box.value="ti dico";
 reply.decision_context={...item.context,before:[m("z","contact","prima"),...item.context.before],earlier:false};
 await named(feed,"Mostra messaggi precedenti").onclick();await new Promise(setImmediate);
 const sent=calls.find(c=>c.action==="decision_context");assert.deepEqual([sent.jid,sent.mid,sent.before,sent.after],["1@lid","m1",11,3]);
 assert.equal(texts()[0],"prima");assert.ok(all(feed).includes(box)&&box.value==="ti dico","nothing typed is lost");assert.ok(!named(feed,"Mostra messaggi precedenti"));
});
test("a message that cannot be corrected says why",async()=>{
 const {api,ids,reply}=fixture();api.start();reply.corrections={items:[],weeks:[]};
 const item=(mid,closed)=>({jid:"1@lid",mid,name:"Uno",incoming:"Ci sei?",bea:"sì",state:"accepted",reason:"",at_ms:Date.now(),event_updated_ms:7,reviewable:false,closed,feedback:null,taught:null});
 reply.decisions={items:[item("m1","learning_off"),item("m2","suspended")],more:false};await api.loadFeed();
 const said=all(ids.get("learn-feed"));
 assert.equal(said.filter(e=>/^Non puoi correggerlo/.test(e.textContent||"")&&!(e.children||[]).length).length,2);
 assert.equal(said.filter(e=>e.textContent==="Apri la scheda").length,2);assert.ok(!said.some(e=>e.textContent==="Giusto"));
});
test("an older server still takes right or wrong, without a field it would lose",async()=>{
 const {api,ids,reply}=fixture();api.start();reply.corrections={items:[],weeks:[]};
 const at=Math.floor(Date.now()/1000);
 reply.today={recent_decisions:[{jid:"1@lid",mid:"m1",state:"accepted",at,event_updated_ms:5,reviewable:true}],actual_auto_replies:{items:[{jid:"1@lid",mid:"m1",name:"Uno",reply:"sì",kind:"text",at}]}};
 await api.refreshToday();await api.loadFeed();const feed=ids.get("learn-feed");
 assert.ok(named(feed,"sì"));assert.ok(named(feed,"Giusto"));assert.ok(!named(feed,"Io avrei risposto così"));
});
