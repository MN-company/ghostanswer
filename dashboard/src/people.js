const LEVELS={
  osserva:["Osserva","Legge e impara. Rispondi tu."],
  propone:["Propone","Prepara la risposta. Parte solo se dici di sì."],
  risponde:["Risponde","Scrive come te. Se non è sicuro chiede a te."]
};
const TROUBLE=["unknown_no_retry","exception","blocked","blocked_before_dispatch","failed","failed_no_retry","media_failed","expired","needs_owner"];
const isFavorite=jid=>favorites.some(f=>f.jid===jid);
function ownerIsWriting(c){return c.level==="risponde"&&Number(c.owner_active_until||0)>Date.now()/1000}
function chatStatus(c){
  if(state?.paused&&c.level!=="osserva")return "Ghost è in pausa ovunque";
  if(ownerIsWriting(c))return "Stai rispondendo tu, Ghost aspetta";
  return (LEVELS[c.level]||LEVELS.osserva)[0];
}
function contactButton(c) {
  const b=node("button",null,"contact");b.type="button";
  if(selected?.jid===c.jid) {b.classList.add("selected");b.setAttribute("aria-current","true");}
  const name=c.name||"Contatto";
  const trouble=TROUBLE.includes(c.latest?.state);
  const note=c.match_reason?contactMatchLabel(c):trouble?label(c.latest.state):ownerIsWriting(c)?chatStatus(c):"";
  const info=node("span",null,"contact-text");info.append(node("strong",(isFavorite(c.jid)?"★ ":"")+name),node("small",note,trouble&&!c.match_reason?"warn":""));
  b.append(avatar(name),info,node("span",ago(lastSeen(c)),"contact-time"+(trouble?" warn":"")));
  b.onclick=()=>manage(b,()=>choose(c));return b;
}
// The list is grouped by how much Ghost may do, so the answer to "where does it write alone?" is the first thing on it.
const lastSeen=c=>Math.max(c.last_interaction||0,c.latest?.at||0);
const GROUPS=[["risponde","Risponde da solo"],["propone","Ti propone la risposta"],["osserva","Osserva"]];
let showAllContacts=false;
function renderContacts(){
  const query=$("name").value.trim().toLocaleLowerCase("it"),parts=[];
  const list=(state?.contacts||[]).filter(c=>!query||(c.name||"").toLocaleLowerCase("it").includes(query)).sort((a,b)=>isFavorite(b.jid)-isFavorite(a.jid)||lastSeen(b)-lastSeen(a));
  for(const [level,title] of GROUPS){
    const all=list.filter(c=>(LEVELS[c.level]?c.level:"osserva")===level);if(!all.length)continue;
    const cut=level==="osserva"&&!query&&!showAllContacts?15:all.length,head=node("h2",title+" ","group-title "+level);
    head.append(node("span",String(all.length),"count"));parts.push(head,...all.slice(0,cut).map(contactButton));
    if(all.length>cut){const more=action("Mostra tutte",()=>{showAllContacts=true;renderContacts()});more.className="quiet";parts.push(more)}
  }
  $("contacts").replaceChildren(...parts);
  if(!parts.length)$("contacts").append(node("p",query?"Nessuno con questo nome fra le chat recenti. Premi Invio per cercare in rubrica.":"Le chat compaiono qui appena arrivano i primi messaggi.","muted"));
}
function showStatus(d) {
  state=d;
  if(selected){const latest=(d.contacts||[]).find(c=>c.jid===selected.jid);if(latest){selected.latest=latest.latest;selected.owner_active_until=latest.owner_active_until;if(!person)selected.level=latest.level;showChatState();}}
  $("pause").setAttribute("aria-checked",String(!d.paused));$("pause").title=d.paused?"Riattiva Ghost":"Metti Ghost in pausa";$("pause-label").textContent=d.paused?"In pausa":"Attivo";
  renderHealth();
  renderNativeNotices(d.notifications||[]);renderIssues(d.issues||[]);
  const gemini=d.gemini,backup=d.backup;
  $("system-state").textContent=(!d.whatsapp||gemini?.ok===false||backup?.ok===false)?"Da verificare":"";
  $("system-metrics").replaceChildren(metric("WhatsApp",d.whatsapp?"Connesso":"Non connesso",d.whatsapp?"good":"warn"),metric("Modello AI",gemini?(gemini.ok?"Ultima prova riuscita":"Errore"):"Non verificato",gemini?.ok?"good":"warn"),metric("Backup",backup?(backup.ok?fmt(backup.at):"Errore"):"Non verificato",backup?.ok?"good":"warn"));
  renderContacts();
}
function renderNativeNotices(items){
  const list=$("native-notice-list");list.replaceChildren();
  $("native-notice-count").textContent=String(items.filter(n=>n.state==="unread").length);
  for(const n of items){
    const who=state?.contacts?.find(c=>c.jid===n.chat_jid)?.name||"Conversazione";
    const details=[who,n.decision_state?label(n.decision_state):null,n.reply_text||n.call_summary||null,(n.proposed_actions||[]).map(x=>x.title).filter(Boolean).join("; "),n.appointment?[n.appointment.title,new Date(n.appointment.start).toLocaleString("it-IT",{timeZone:"Europe/Rome"})].join(" · "):null,n.reason||null].filter(Boolean).join(" · ");
    list.append(row(n.title||"Attività",details,n.state==="unread"?action("Letta",async()=>{await call("notifications_ack",{id:n.id});await refresh();}):null));
  }
  if(!items.length)list.append(node("p","Nessuna nuova attività.","muted"));
}
function replyRow(item, heading, button) {
  const last = item.events.at(-1);
  const received = item.message ? fmt(Date.parse(item.message.timestamp)/1000) : fmt(item.events[0]?.at);
  const reason = decisionReason(last?.reason);
  const card = node("article", null, "reply");
  card.append(row(heading || label(item.state),
    [heading && label(item.state), received, reason].filter(Boolean).join(" · "), button));
  if(item.message){
    const type=item.message.media_type;
    if(type){
      const media=node("div",null,"attachment");
      const mediaLabel=MEDIA[type]||type;
      media.append(node("strong",mediaLabel));
      const caption=item.message.caption??item.message.preview;
      if(caption){media.append(node("p","Didascalia originale","caption"),node("p",caption));}
      if(item.media_analysis){media.append(node("p",["audio","ptt","voice"].includes(type)?"Trascrizione AI":"Descrizione AI","caption"),node("p",item.media_analysis));}
      card.append(media);
    }else card.append(node("p",item.message.preview||"Messaggio"));
  }
  if (item.state === "sent") {
    const stage = item.receipt?.stage || 1;
    card.append(node("small", ["","✓ Inviato","✓✓ Consegnato","✓✓ Letto"][stage] +
      (item.format === "reaction" ? " · Reaction" : item.format === "sticker" ? " · Sticker" : ""),stage === 3 ? "read" : ""));
  }
  if (item.sources?.length) {const sources=node("details");sources.append(node("summary","Contesto utilizzato"),node("small",item.sources.map(s=>s.preview).join(" · ")));card.append(sources);}
  if (item.events?.length) {
    const detail = node("details");
    detail.append(node("summary", "Mostra i passaggi"));
    const steps = node("ol", null, "steps");
    item.events.forEach((step, index) => {
      const previous = item.events[index - 1];
      const elapsed = previous ? " · +" + Math.round(step.at - previous.at) + " s" : "";
      steps.append(node("li", label(step.state) + " · " + fmt(step.at) + elapsed + (step.reason?" · "+decisionReason(step.reason):"")));
    });
    detail.append(steps); card.append(detail);
  }
  return card;
}
function renderIssues(list){
  const container=$("issues");
  // Keep an open timeline in place while background polling runs.
  if(container.querySelector("details[open]"))return;
  $("issues-panel").hidden=!list.length;
  container.replaceChildren(...list.map(item=>{
    const contact=state.contacts.find(c=>c.jid===item.jid);
    return replyRow(item,contact?.name||"Chat •"+item.jid.split("@")[0].slice(-4),item.state==="unknown_no_retry"?action("Verifica invio",async()=>{
      const result=await call("reconcile",{jid:item.jid,mid:item.mid});await refresh();
      notice(result.state==="sent"?"WhatsApp ha confermato l’invio.":"Non è ancora certo. Controlla la chat sul telefono.");
    }):action("Apri",()=>openPerson(contact||{jid:item.jid,name:"Chat"})));
  }));
}
async function refresh() {
  if(refreshing)return;
  refreshing=true;
  try{showStatus(await call("status"));if(selected&&$("activity-view").open&&!$("person-page").hidden)await events();}
  finally{refreshing=false;}
}
// One person: level, instructions and knowledge arrive together; the rest on request.
let person=null,policySnapshot=null;
function resetPerson(){
  $("person-draft").hidden=true;$("person-draft").replaceChildren();
  person=policySnapshot=null;$("brain-results").replaceChildren();$("level-options").replaceChildren();$("person-facts").replaceChildren();$("person-work").replaceChildren();$("person-messages").replaceChildren();
  $("level-confirm").hidden=true;$("level-note").textContent="";$("scope").value="";$("policy-stop-phrases").value="";$("person-save").disabled=true;$("policy-fields").disabled=true;$("person-profile").hidden=true;
  for(const id of ["activity-view","history-view","person-advanced"])$(id).open=false;
}
const openPerson=c=>choose(c);
function showPerson(){
  const open=!!selected&&view==="people";
  $("person-page").hidden=!open;$("person-empty").hidden=open;$("people-page").classList.toggle("has-person",open);
}
function showAvatar(){$("person-avatar").textContent=avatar(selected?.name).textContent}
function leavePerson(){selected=null;resetPerson();$("details").hidden=true;showPerson();if(state)renderContacts()}
async function choose(c) {
  resetPerson();selected={...c};showPage("people");renderDraft();
  $("details").hidden=false;$("detail-title").textContent=c.name||"Contatto";$("chat-state").textContent="Caricamento…";showAvatar();
  const group=c.jid.endsWith("@g.us");
  $("person-favorite").hidden=$("person-call").hidden=$("brain-panel").hidden=$("person-form").hidden=group;
  $("person-favorite").textContent=isFavorite(c.jid)?"Togli dai preferiti":"Aggiungi ai preferiti";
  $("history-results").replaceChildren();$("events").replaceChildren();
  if(state)renderContacts();
  const mine=selected,v=await call("person",{jid:c.jid});
  if(selected!==mine)return;renderPerson(v,true);
  await recentMessages(mine);
}
// The last messages of the chat, to decide without picking up the phone.
async function recentMessages(c){
  const list=await call("history",{jid:c.jid,query:"",before:null,page:0}).catch(()=>null);if(selected!==c)return;
  const at=m=>Date.parse(m.timestamp),last=(list||[]).slice().sort((a,b)=>at(a)-at(b)).slice(-8);
  $("person-messages").replaceChildren(...(last.length?last.map(messageBubble):[node("p",list?"Nessun messaggio sincronizzato.":"Messaggi non disponibili.","muted")]));
}
const MEDIA={image:"Foto",audio:"Vocale",ptt:"Vocale",voice:"Vocale",video:"Video",document:"Documento",sticker:"Sticker"};
// A file is named, never opened: the dashboard has no way to serve it.
const messageWords=m=>[m.media&&(MEDIA[m.media]||"Allegato"),m.filename,m.text].filter(Boolean).join(": ");
function messageBubble(m){
  const el=bubble(m.content||MEDIA[m.media_type]||"Allegato",m.is_from_me?"mine":"theirs");
  el.append(node("small",ago(Date.parse(m.timestamp)/1000)));return el;
}
function showChatState(){if(selected){$("chat-state").textContent=chatStatus(selected);$("chat-state").className="muted"+(selected.level==="risponde"&&!state?.paused?" good":"")}}
function renderPerson(v,fill){
  person=v;selected.level=v.level;if(v.name){$("detail-title").textContent=selected.name=v.name;showAvatar()}
  const listed=state?.contacts?.find(c=>c.jid===v.jid);if(listed)listed.level=v.level;
  showChatState();if(state)renderContacts();
  $("level-confirm").hidden=true;
  $("level-options").replaceChildren(...v.levels.map(key=>{
    const b=node("button",null,"level"+(key===v.level?" active":""));b.type="button";b.setAttribute("aria-pressed",String(key===v.level));
    b.append(node("strong",LEVELS[key][0]),node("small",LEVELS[key][1]));
    b.onclick=()=>{
      if(key===v.level&&!v.fixed_replies)return;
      if(key!=="risponde")return manage(b,()=>saveLevel(key));
      $("level-question").textContent=v.group?"Quando ti chiamano in causa, Ghost scriverà nel gruppo "+selected.name+" al posto tuo, senza chiedere ogni volta. Confermi?":"Quando "+selected.name+" ti scrive, Ghost risponderà al posto tuo, senza chiedere ogni volta. Confermi?";$("level-confirm").hidden=false;$("level-yes").focus();
    };return b;
  }));
  $("level-note").textContent=v.group?(v.level==="risponde"&&v.questions_checked===false?"Il controllo delle risposte non è attivo, quindi Ghost per ora chiede sempre a te: verifica la chiave Gemini nella pagina Plugin.":"Vale per quando gli altri ti menzionano o rispondono a un tuo messaggio. Se scrivi tu @Ghost o @Bea, risponde a qualunque livello."):v.fixed_replies&&v.level==="risponde"?"Oggi usa solo le frasi che hai approvato. Premi di nuovo Risponde per lasciarlo scrivere liberamente.":"";
  $("first-lines").hidden=v.group||v.level!=="risponde"||v.fixed_replies;$("writes-first").checked=v.writes_first===true;
  $("group-open-lines").hidden=!v.group;$("group-open").checked=v.open_to_group===true;
  $("group-open-note").textContent=v.open_to_group&&v.questions_checked===false?"Il controllo delle domande non è attivo, quindi Ghost per ora non risponde agli altri: verifica la chiave Gemini nella pagina Plugin.":"";
  if(fill)$("scope").value=v.instructions;$("person-save").disabled=false;
  $("person-facts").replaceChildren(...v.memories.slice(0,6).map(m=>node("p",m.text+(m.confirmed?"":" (da confermare)"))));
  if(!v.memories.length)$("person-facts").append(node("p","Ancora niente. Impara leggendo la chat.","muted"));
  else if(v.memories.length>6)$("person-facts").append(node("p","E altre "+(v.memories.length-6)+".","muted"));
  $("person-work").replaceChildren(...(v.work.length?[node("h3","In sospeso"),...v.work.map(w=>row(w.title,w.due_at?"Entro "+fmt(new Date(w.due_at)/1000):""))]:[]));
}
async function saveLevel(level){
  const mine=selected,v=await call("person_level",{jid:mine.jid,level,expected_revision:person.revision,confirmed:true});
  if(selected!==mine)return;renderPerson(v,false);if(policySnapshot)await loadPolicy(mine);
  notice({osserva:"Ghost osserva e basta in questa chat.",propone:"Ghost ti proporrà le risposte sulla tua chat WhatsApp e in questa pagina.",risponde:"Da ora Ghost risponde qui come te."}[level]);
}
$("level-yes").onclick=()=>manage($("level-yes"),()=>saveLevel("risponde"));
$("level-no").onclick=()=>{$("level-confirm").hidden=true};
async function savePersonSettings(changes){
  const mine=selected,p=await call("settings",{jid:mine.jid,expected_revision:person.revision,confirmed:true,changes});
  if(selected!==mine)return;
  const v=await call("person",{jid:mine.jid});
  if(selected===mine){renderPerson(v,"scope" in changes);fillPolicy(mine,p);notice("Salvato per "+mine.name+".")}
}
$("group-open").onchange=e=>manage(e.target,async()=>{const on=e.target.checked;try{await savePersonSettings({open_to_group:on})}catch(x){e.target.checked=!on;throw x}});
$("writes-first").onchange=e=>manage(e.target,async()=>{const on=e.target.checked;try{await savePersonSettings({writes_first:on})}catch(x){e.target.checked=!on;throw x}});
submit("person-form",()=>savePersonSettings({scope:$("scope").value.trim()}));
$("person-memory").onclick=()=>manage($("person-memory"),async()=>{const c=selected;if(!c)return;showPage("memory");$("memory-state").value="all";memoryPage=0;memoryGroup={key:c.jid,name:c.name};await loadMemory()});
$("person-call").onclick=()=>manage($("person-call"),async()=>{const c=selected;if(!c)return;await openCall({chat_jid:c.jid,name:c.name})});
$("person-favorite").onclick=()=>manage($("person-favorite"),async()=>{const c=selected;if(!c)return;favorites=await call("favorite_save",{jid:c.jid,name:c.name,enabled:!isFavorite(c.jid)});if(selected===c)$("person-favorite").textContent=isFavorite(c.jid)?"Togli dai preferiti":"Aggiungi ai preferiti";renderContacts()});
async function events() {
  const c=selected;if(!c)return;
  const list=await call("reply_feed",{jid:c.jid}),container=$("events");
  if(selected!==c||container.querySelector("details[open]"))return;
  container.replaceChildren(...list.map(item=>replyRow(item)));
  if(!list.length)container.append(node("p","Ghost non ha ancora gestito messaggi qui.","muted"));
}
$("activity-view").addEventListener("toggle",()=>{if($("activity-view").open&&selected)manage(null,events)});
$("person-advanced").addEventListener("toggle",()=>{const c=selected;if(!$("person-advanced").open||!c)return;
  loadPolicy(c).catch(e=>{if(selected===c)$("policy-status").textContent=e.message});
  if(!c.jid.endsWith("@g.us"))loadPerson(c).catch(e=>notice(e.message));
});
function submit(id, callback) {
  $(id).onsubmit=e=>{e.preventDefault(); return manage(e.submitter||$(id).querySelector("button[type=submit],button"),callback);};
}
submit("login-form",async()=>{
  await signIn($("login-password").value,$("access").value.trim());
});
$("logout").onclick=()=>manage($("logout"),async()=>{await call("session_logout");clearSession();notice("");});
$("pause").onclick=()=>manage($("pause"),async()=>{await call("pause_all",{paused:!state?.paused});await refresh();await refreshToday()});
submit("find",async()=>{
  const d=await call("contacts",{query:$("name").value});
  const unique=[...new Map([...(d.matches||[]),...(d.suggestions||[])].map(x=>[x.chat_jid,x])).values()];
  $("results").replaceChildren(...unique.map(x=>{
    const c=state?.contacts?.find(c=>c.jid===x.chat_jid)||{level:"osserva"};
    return contactButton({...c,...x,jid:x.chat_jid,name:x.name||x.whatsapp_name||c.name||"Contatto"});
  }));
  if(!unique.length)$("results").append(node("p","Nessun contatto trovato.","muted"));
});
$("name").oninput=()=>{$("results").replaceChildren();renderContacts()};
function policyDays(){return Array.from($("policy-days").querySelectorAll('input[type="checkbox"]'))}
function fillPolicy(c,p){
  if(selected?.jid!==c.jid)return;
  policySnapshot={jid:c.jid,data:p};const group=c.jid.endsWith("@g.us");
  $("media").checked=p.media_enabled??(p.media_default===true);$("policy-stickers").checked=p.stickers_enabled!==false;$("policy-learn-memory").checked=p.learn_memory===true;$("policy-learn-style").checked=p.learn_persona===true;$("policy-organize").checked=p.organize_commitments===true;
  $("group-calendar-label").hidden=!group;$("policy-group-calendar").checked=group&&p.group_calendar===true;
  for(const id of ["media","policy-stickers","policy-learn-style","policy-organize"]){$(id).disabled=group;if(group)$(id).checked=false;}
  $("policy-stop-phrases").value=(p.stop_phrases||[]).join("\n");
  $("message-window").checked=!!p.active_window;
  $("message-start").value=p.active_window?.start||"09:00";$("message-end").value=p.active_window?.end||"18:00";$("policy-timezone").value=p.active_window?.timezone||"Europe/Rome";
  for(const d of policyDays())d.checked=(p.active_window?.days||[1,2,3,4,5,6,7]).includes(Number(d.value));
  $("policy-fields").disabled=false;$("policy-status").textContent="Valgono solo per questa chat.";
}
async function loadPolicy(c){const p=await call("conversation_policy",{jid:c.jid});fillPolicy(c,p)}
function buildPolicyPatch(p,form){
  const changes={};
  for(const k of ["mode","scope","paused","allow_freeform","media_enabled","learn_memory","learn_persona","organize_commitments","group_calendar","stickers_enabled"]){const prior=p[k]??(k==="scope"?"":k==="mode"?"on_request":k==="media_enabled"?p.media_default===true:k==="stickers_enabled");if(Object.hasOwn(form,k)&&form[k]!==prior)changes[k]=form[k]}
  if(Object.hasOwn(form,"stop_phrases")&&JSON.stringify(p.stop_phrases||[])!==JSON.stringify(form.stop_phrases))changes.stop_phrases=form.stop_phrases;
  const w=p.active_window||null;const f=form.active_window;
  if(JSON.stringify(w?{start:w.start,end:w.end,timezone:w.timezone,days:[...w.days].sort()}:null)!==JSON.stringify(f))changes.active_window=f;
  return changes;
}
submit("settings",async()=>{
  const c=selected,p=policySnapshot;if(!c||!p||p.jid!==c.jid)throw Error("Carica prima le impostazioni.");
  const group=c.jid.endsWith("@g.us");
  const window=$("message-window").checked?{start:$("message-start").value,end:$("message-end").value,timezone:$("policy-timezone").value.trim(),days:policyDays().filter(d=>d.checked).map(d=>Number(d.value)).sort()}:null;
  if(window&&(!window.days.length||!window.timezone||window.start===window.end))throw Error("Controlla giorni, fuso e orari.");
  const stop_phrases=$("policy-stop-phrases").value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean);
  if(stop_phrases.length>20||stop_phrases.some(x=>new TextEncoder().encode(x).length>120))throw Error("Massimo 20 frasi, 120 byte ciascuna.");
  const form={stop_phrases,learn_memory:$("policy-learn-memory").checked,active_window:window};
  if(group)form.group_calendar=$("policy-group-calendar").checked;
  else Object.assign(form,{media_enabled:$("media").checked,stickers_enabled:$("policy-stickers").checked,learn_persona:$("policy-learn-style").checked,organize_commitments:$("policy-organize").checked});
  const changes=buildPolicyPatch(p.data,form);
  if(!Object.keys(changes).length){notice("Nessuna modifica.");return}
  await savePersonSettings(changes);
});
async function loadPerson(c){
  const p=await call("person_profile",{jid:c.jid});if(selected!==c)return;
  $("person-profile").hidden=false;$("person-identity").textContent=p.identity_verified?"Identità WhatsApp verificata":p.person?"Identità collegata in precedenza · verifica attuale non disponibile":"Identità da verificare";
  $("person-alias-save").disabled=!p.identity_verified;
  $("person-call-rule").value=p.call_rule===null?"":String(p.call_rule);
  $("person-alias-list").textContent=(p.records||[]).flatMap(r=>r.data?.aliases||[]).join(" · ");
}
submit("person-rule-form",async()=>{const c=selected;if(!c)return;const value=$("person-call-rule").value;await call("person_call_rule",{jid:c.jid,rule:value===""?null:value==="manual"?"manual":Number(value)});await loadPerson(c);notice("Regola chiamate salvata.")});
submit("person-alias-form",async()=>{const c=selected;if(!c)return;await call("person_alias",{jid:c.jid,name:c.name,alias:$("person-alias").value});$("person-alias").value="";await loadPerson(c);notice("Alias salvato.")});
let historyPage=0,historySelection=null;
async function renderHistory(page){
  const c=selected;if(!c)return;
  const list=await call("history",{jid:c.jid,query:$("history-query").value,before:$("before").value||null,page});
  if(selected!==c)return;
  historyPage=page;historySelection=c.jid;
  $("history-results").replaceChildren(...list.map(m=>row(m.content||MEDIA[m.media_type]||"Allegato",(m.is_from_me?"Tu · ":"")+new Date(m.timestamp).toLocaleString("it-IT",ROME))));
  if(!list.length)$("history-results").append(node("p","Nessun risultato sincronizzato.","muted"));
  $("history-prev").disabled=page===0;$("history-next").disabled=list.length<25;
  $("history-status").textContent="Pagina "+(page+1)+" · Lo storico remoto può essere incompleto.";
}
submit("history",()=>renderHistory(0));
$("history-prev").onclick=()=>manage($("history-prev"),()=>renderHistory(historySelection===selected?.jid?Math.max(0,historyPage-1):0));
$("history-next").onclick=()=>manage($("history-next"),()=>renderHistory(historySelection===selected?.jid?historyPage+1:0));
// Messages from before the archive, asked to the phone. Returns what to tell the owner.
async function askOlder(jid){
  const a=await call("history_anchor",{jid});
  if(!a.can_request)return "Nessun messaggio locale da cui richiedere lo storico. Apri la chat sul telefono o attendi la sincronizzazione.";
  if(!window.confirm("Richiedere fino a 50 messaggi precedenti da WhatsApp per questa chat?"))return "";
  const r=await call("history_request",{jid,confirmed:true,request_id:crypto.randomUUID()},30000);
  return "Richiesta: "+(r.state||"ricevuta")+". La disponibilità dei messaggi dipende dal telefono. Non ripetere automaticamente.";
}
$("history-request").onclick=()=>manage($("history-request"),async()=>{
  const c=selected;if(!c)return;const said=await askOlder(c.jid);
  if(said&&selected===c)$("history-status").textContent=said;
});


const BRAINS={classic:"Attuale",single:"Nuovo"};
const brainSays=v=>v.decision==="skip"?"nessuna risposta":v.decision==="needs_owner"?`chiede a te: ${v.question||"cosa rispondo?"}${v.text?` (bozza: «${v.text}»)`:""}`:v.decision==="error"?"non riuscito":v.text||v.decision;
$("brain-compare").onclick=()=>manage($("brain-compare"),async()=>{
 const c=selected,epoch=generation;if(!c||c.jid.endsWith("@g.us"))throw Error("Seleziona una chat privata.");
 const root=$("brain-results"),total=node("p","","muted");root.replaceChildren(total);
 const data=await call("brain_cases",{jid:c.jid,limit:10});
 if(selected!==c||generation!==epoch)return;
 if(!data.cases.length){total.textContent="In questa chat non ci sono ancora abbastanza risposte tue da confrontare.";return}
 const sum={classic:{same:0,like:0,n:0},single:{same:0,like:0,n:0}};let done=0;
 for(const x of data.cases){
  total.textContent=`Confronto ${done+1} di ${data.cases.length}…`;
  const v=await call("brain_compare",{confirmed:true,jid:c.jid,mid:x.mid},90000);
  if(selected!==c||generation!==epoch)return;
  done++;const card=node("article",null,"brain-case");
  card.append(node("p",x.incoming),node("p","Tu: "+(x.owner.join(" / ")||"nessuna risposta"),"muted"));
  for(const k in BRAINS){const r=v[k];card.append(node("p",BRAINS[k]+": "+brainSays(r)));if(r.outcome==="same")sum[k].same++;if(Number.isFinite(r.likeness)){sum[k].like+=r.likeness;sum[k].n++}}
  root.append(card);
 }
 total.textContent=Object.keys(BRAINS).map(k=>`${BRAINS[k]}: stessa scelta tua in ${sum[k].same} casi su ${done}${sum[k].n?`, somiglianza ${(sum[k].like/sum[k].n).toFixed(1)} su 4`:""}`).join(" · ");
});
