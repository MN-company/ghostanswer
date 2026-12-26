"use strict";
const endpoint = "/api/operator";
const $ = id => document.getElementById(id);
const node = (tag, text, cls) => {
  const el = document.createElement(tag);
  el.textContent = text ?? "";
  if (cls) el.className = cls;
  return el;
};
const fmt = stamp => stamp ? new Date(stamp * 1000).toLocaleString("it-IT", {timeZone:"Europe/Rome", dateStyle:"short", timeStyle:"short"}) : "—";
const labels = {sent:"Inviato",queued:"In coda",analyzing:"In elaborazione",dispatching:"Invio in corso",unknown_no_retry:"Non so se è partito",exception:"Errore",expired:"Scaduto",superseded:"Superato da un messaggio successivo",covered:"Gestito nella stessa risposta",handled_outgoing:"Già risposto",media_failed:"Media non elaborato",media_ready:"Media analizzato",cancelled_policy_changed:"Interrotto da impostazioni",stale:"Contesto cambiato",no_reply:"Nessuna risposta necessaria",needs_owner:"Aspetta te",blocked:"Fuori dalle autorizzazioni",blocked_before_dispatch:"Fermato prima dell’invio",failed:"Non riuscito",failed_no_retry:"Non riuscito"};
const label = value => labels[value] || value || "—";
function decisionReason(r){return ({owner_active:"Stai rispondendo tu: Bea in attesa",manual_mode:"Solo su richiesta",owner_consent_missing:"Autorizzazione mancante",contact_paused:"Chat sospesa",global_pause:"Pausa generale",global_mode_restricts_messages:"Modalità globale restrittiva",outside_active_window:"Fuori fascia oraria",before_policy_activation:"Messaggio precedente all’autorizzazione",coalesced_newer_input:"Accorpato a messaggio successivo",newer_message_or_owner_reply:"Contesto superato",ingestion_not_observed_or_newer_context:"Contesto non ancora sincronizzato",media_permission_or_provider_disabled:"Allegati o provider non abilitati (registro precedente)",media_permission_disabled:"Elaborazione allegati disattivata",media_provider_disabled:"Provider allegati non attivo",media_download_failed:"Allegato non scaricabile",media_size_limit:"Allegato oltre il limite",media_unsupported_mime:"Formato non supportato",media_timeout:"Tempo elaborazione allegato superato",media_provider_failed:"Interpretazione allegato fallita",document_extraction_failed:"Documento non leggibile",unsupported_message_type:"Tipo di messaggio non supportato",media_unavailable:"Allegato non disponibile",provider_auth:"Chiave del modello AI non valida",provider_rate_limit:"Limite richieste del modello AI",provider_configuration:"Configurazione o modello AI non valido",provider_unavailable:"Modello AI temporaneamente indisponibile",provider_timeout:"Il modello AI non ha risposto in tempo",provider_transport:"Errore di connessione al modello AI",provider_output_limit:"Risposta del modello AI troncata",provider_empty_output:"Risposta del modello AI vuota",provider_invalid_json:"Formato del modello AI non valido",provider_invalid_decision:"Decisione Gemini non valida",provider_safety_block:"Blocco di sicurezza del modello AI",provider_incomplete:"Risposta del modello AI incompleta",provider_budget:"Budget richieste esaurito",provider_http_error:"Errore HTTP del modello AI",local_processing_failed:"Errore interno da diagnosticare",ingestion_not_observed:"Messaggio non ancora acquisito",owner_decision_required:"Serve una tua decisione",outside_scope:"Fuori ambito autorizzato",no_response_needed:"Non richiede una risposta",configured_stop_signal:"Segnale di fine conversazione",uncertain:"Informazioni insufficienti",clarification:"Richiesta di chiarimento",action_not_approved:"Azione non autorizzata",memory_grant_changed:"Autorizzazione memoria cambiata",context_budget:"Contesto troppo grande",provider_or_policy_or_context_failure:"Errore precedente non classificato",policy_changed:"Impostazioni cambiate",provider_decision_failed:"Errore Gemini",outside_scope_or_uncertain:"Fuori ambito o risposta incerta",persistent_queue_full:"Coda piena",expired_in_queue:"Scaduto in coda",dispatch_not_verified:"WhatsApp non ha confermato",outgoing_message:"Risposta già inviata dalla chat",newer_incoming:"Arrivato un nuovo messaggio",context_changed:"La conversazione è cambiata",deadline:"Tempo massimo superato",worker_restart:"Servizio riavviato",worker_shutdown:"Servizio in riavvio",bridge_offline:"Recuperato dopo una disconnessione",bridge_ack_reconciled:"Invio confermato dal bridge"})[r]||r||""}
let authenticated = false;
function oldAccess(){try{return sessionStorage.getItem("copilot_access")||""}catch{return ""}}
function forgetOldAccess(){try{sessionStorage.removeItem("copilot_access")}catch{}}
let selected, state, generation = 0, refreshing=false;
function notice(text) { $("notice").hidden = !text; $("notice").textContent = text || ""; }
function clearSession() {
  generation++;authenticated=false;resetKnowledge();resetPerson();levelFilter="";resetV18Costs();resetV18Connections();favorites=[];modeDirty=false;
  stopEvents();editingProposal=null;resetVoice();resetWorkEditor();organizerDirty=false;
  for(const id of ["today-waiting","today-review","today-work","open-loop-list","today-decisions","today-proposals","today-call-list","today-integrations","today-real-replies","profile-message-list","profile-call-list","v20-operations-list","contacts","results","issues","events","history-results","system-metrics","native-notice-list"])$(id).replaceChildren();
  for(const id of ["name","history-query","before"])$(id).value="";
  document.documentElement.classList.remove("privacy-shield-active");selected=state=null;forgetOldAccess();
  $("access").value = "";$("login-password").value="";$("current-password").value="";$("new-password").value="";$("confirm-password").value="";$("passkey-current-password").value="";for(const id of ["recovery-code","recovery-password","recovery-confirm"])$(id).value="";clearRecoveryKey();$("recovery-panel").hidden=true;$("recovery-toggle").setAttribute("aria-expanded","false");refreshLoginMode().catch(()=>{});
  $("chat-workspace").classList.remove("chat-open");$("empty-chat").hidden=false;$("issues-panel").hidden=true;
  $("app").hidden=$("details").hidden=$("logout").hidden=$("lock-app").hidden=$("nav-search").hidden=$("connection").hidden=true;$("login").hidden=false;
}
async function call(action, extra = {}, timeout = 30000, access = "") {
  const version = generation;
  const headers={"Content-Type":"application/json"};
  if(access)headers.Authorization="Bearer "+access;
  const controller=new AbortController();const timer=setTimeout(()=>controller.abort(),timeout);
  let r;try{r=await fetch(endpoint,{method:"POST",headers,credentials:"same-origin",cache:"no-store",body:JSON.stringify({action,...extra}),signal:controller.signal});}catch(e){throw new Error(e.name==="AbortError"?"Il backend non risponde entro il tempo previsto.":"Connessione al backend non disponibile.");}finally{clearTimeout(timer);}
  if (version !== generation) throw new Error("Sessione terminata");
  if (r.status === 401) { if(!["session_login","account_setup","account_change","account_recover","passkey_register_begin","passkey_register_finish","passkey_login_begin","passkey_login_finish","passkey_recover_begin","passkey_recover_finish","recovery_key_issue"].includes(action)&&authenticated)clearSession(); const error=new Error(["session_login","account_setup","account_change","account_recover","passkey_register_begin","passkey_register_finish","passkey_login_begin","passkey_login_finish","passkey_recover_begin","passkey_recover_finish","recovery_key_issue"].includes(action)?"Credenziali non valide.":"Sessione scaduta. Accedi nuovamente.");error.status=401;throw error; }
  let data;try{data=await r.json();}catch{throw new Error("Risposta non valida dal backend (HTTP "+r.status+").");}
  if(version!==generation)throw new Error("Sessione terminata");
  if (!r.ok) {const err=new Error([data.error||"Operazione non disponibile.",data.recovery].filter(Boolean).join(" "));err.code=data.code;err.status=r.status;throw err;}
  return data;
}
function action(text, fn) {
  const button = node("button",text); button.type = "button";
  button.onclick = () => manage(button, fn);
  return button;
}
async function manage(button, fn) {
  if (button) button.disabled = true;
  try { notice(""); await fn(); }
  catch (error) { notice(error.message || "Operazione non disponibile."); }
  finally { if (button) button.disabled = false; }
}
function row(title, subtitle, button) {
  const r = node("div",null,"row"), info = node("div");
  info.append(node("strong",title),node("small",subtitle)); r.append(info);
  if (button) r.append(button);
  return r;
}
function metric(title,value,level) {
  const item = node("div",null,"metric"); item.append(node("small",title),node("strong",value,level)); return item;
}
function contactMatchLabel(c){const labels={confirmed_alias:"Soprannome confermato",exact_name:"Nome esatto",exact_id:"Identità esatta",nickname_expansion:"Diminutivo compatibile",name_token:"Nome compatibile",name_prefix:"Nome parziale",substring:"Corrispondenza testuale"};const e=c.relationship_evidence||{};return [labels[c.match_reason]||"Corrispondenza",e.last_interaction_ms?"Ultima interazione "+fmt(e.last_interaction_ms/1000):"Nessuna interazione osservata",e.messages_30d?e.messages_30d+" messaggi negli ultimi 30 giorni":""].filter(Boolean).join(" · ")}
const LEVELS={
  osserva:["Osserva","Legge e impara. Rispondi tu."],
  propone:["Propone","Prepara la risposta. Parte solo se dici di sì."],
  risponde:["Risponde","Scrive come te. Se non è sicura chiede a te."]
};
const TROUBLE=["unknown_no_retry","exception","blocked","blocked_before_dispatch","failed","failed_no_retry","media_failed","expired","needs_owner"];
const isFavorite=jid=>favorites.some(f=>f.jid===jid);
function ownerIsWriting(c){return c.level==="risponde"&&Number(c.owner_active_until||0)>Date.now()/1000}
function chatStatus(c){
  if(state?.paused&&c.level!=="osserva")return "Bea è in pausa ovunque";
  if(ownerIsWriting(c))return "Stai rispondendo tu, Bea aspetta";
  return (LEVELS[c.level]||LEVELS.osserva)[0];
}
function contactButton(c) {
  const b=node("button",null,"contact");b.type="button";
  if(selected?.jid===c.jid) {b.classList.add("selected");b.setAttribute("aria-current","true");}
  const name=c.name||"Contatto", avatar=node("span",name.trim().split(/\s+/).slice(0,2).map(s=>s[0]?.toUpperCase()).join("")||"C","avatar");
  avatar.setAttribute("aria-hidden","true");
  const trouble=TROUBLE.includes(c.latest?.state),active=c.level==="risponde"&&!state?.paused&&!ownerIsWriting(c);
  const info=node("div");info.append(node("strong",(isFavorite(c.jid)?"★ ":"")+name),node("small",c.match_reason?contactMatchLabel(c):trouble?label(c.latest.state):chatStatus(c)));
  b.append(avatar,info,node("span",null,"dot "+(trouble?"warn":active?"good":"")));
  b.onclick=()=>manage(b,()=>choose(c));return b;
}
let levelFilter="";
function renderFilter(){
  $("level-filter").replaceChildren(...[["","Tutte"],...Object.entries(LEVELS).map(([k,v])=>[k,v[0]])].map(([key,text])=>{
    const b=node("button",text,"tab"+(key===levelFilter?" active":""));b.type="button";b.setAttribute("aria-pressed",String(key===levelFilter));
    b.onclick=()=>{levelFilter=key;renderContacts()};return b;
  }));
}
function renderContacts(){
  renderFilter();
  const recent=c=>Math.max(c.last_interaction||0,c.latest?.at||0);
  const list=(state?.contacts||[]).filter(c=>!levelFilter||c.level===levelFilter).sort((a,b)=>isFavorite(b.jid)-isFavorite(a.jid)||recent(b)-recent(a));
  $("contacts").replaceChildren(...list.map(contactButton));
  if(!list.length)$("contacts").append(node("p",levelFilter?"Nessuna chat a questo livello.":"Le chat compaiono qui appena arrivano i primi messaggi.","muted"));
}
function showStatus(d) {
  state=d;
  if(selected){const latest=(d.contacts||[]).find(c=>c.jid===selected.jid);if(latest){selected.latest=latest.latest;selected.owner_active_until=latest.owner_active_until;if(!person)selected.level=latest.level;showChatState();}}
  $("connection").textContent=d.whatsapp?"WhatsApp connesso":"WhatsApp non connesso";
  $("connection").className="connection "+(d.whatsapp?"good":"warn");$("connection").hidden=false;
  $("pause").textContent=d.paused?"Riattiva Bea":"Metti in pausa";$("pause").classList.toggle("primary",d.paused===true);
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
      const mediaLabel={image:"Foto",audio:"Vocale",ptt:"Vocale",voice:"Vocale",video:"Video",document:"Documento"}[type]||type;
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
  try{showStatus(await call("status"));if(selected&&$("activity-view").open&&!$("people-page").hidden)await events();}
  finally{refreshing=false;}
}
// One person: level, instructions and knowledge arrive together; the rest on request.
let person=null,policySnapshot=null;
function resetPerson(){
  person=policySnapshot=null;$("brain-results").replaceChildren();$("level-options").replaceChildren();$("person-facts").replaceChildren();$("person-work").replaceChildren();
  $("level-confirm").hidden=true;$("level-note").textContent="";$("scope").value="";$("policy-stop-phrases").value="";$("person-save").disabled=true;$("policy-fields").disabled=true;$("person-profile").hidden=true;
  for(const id of ["activity-view","history-view","person-advanced"])$(id).open=false;
}
async function openPerson(c){showPage("people");await choose(c)}
async function choose(c) {
  $("chat-workspace").classList.add("chat-open");resetPerson();selected={...c};
  $("details").hidden=false;$("empty-chat").hidden=true;$("detail-title").textContent=c.name||"Contatto";$("chat-state").textContent="Caricamento…";
  const group=c.jid.endsWith("@g.us");
  $("person-favorite").hidden=$("person-call").hidden=$("brain-panel").hidden=$("person-form").hidden=group;
  $("person-favorite").textContent=isFavorite(c.jid)?"Togli dai preferiti":"Aggiungi ai preferiti";
  $("history-results").replaceChildren();$("events").replaceChildren();
  if(state)renderContacts();
  if(window.matchMedia?.("(max-width:799px)").matches)window.scrollTo?.(0,0);
  const mine=selected,v=await call("person",{jid:c.jid});
  if(selected===mine)renderPerson(v,true);
}
function showChatState(){if(selected){$("chat-state").textContent=chatStatus(selected);$("chat-state").className="muted"+(selected.level==="risponde"&&!state?.paused?" good":"")}}
function renderPerson(v,fill){
  person=v;selected.level=v.level;if(v.name)$("detail-title").textContent=selected.name=v.name;
  const listed=state?.contacts?.find(c=>c.jid===v.jid);if(listed)listed.level=v.level;
  showChatState();if(state)renderContacts();
  $("level-confirm").hidden=true;
  $("level-options").replaceChildren(...v.levels.map(key=>{
    const b=node("button",null,"level"+(key===v.level?" active":""));b.type="button";b.setAttribute("aria-pressed",String(key===v.level));
    b.append(node("strong",LEVELS[key][0]),node("small",LEVELS[key][1]));
    b.onclick=()=>{
      if(key===v.level&&!v.fixed_replies)return;
      if(key!=="risponde")return manage(b,()=>saveLevel(key));
      $("level-question").textContent="Bea scriverà a "+selected.name+" al posto tuo, senza chiedere ogni volta. Confermi?";$("level-confirm").hidden=false;$("level-yes").focus();
    };return b;
  }));
  $("level-note").textContent=v.group?"Nei gruppi Bea non scrive mai da sola: ti propone la risposta quando ti chiamano in causa.":v.fixed_replies&&v.level==="risponde"?"Oggi usa solo le frasi che hai approvato. Premi di nuovo Risponde per lasciarla scrivere liberamente.":"";
  if(fill)$("scope").value=v.instructions;$("person-save").disabled=false;
  $("person-facts").replaceChildren(...v.memories.slice(0,6).map(m=>node("p",m.text+(m.confirmed?"":" (da confermare)"))));
  if(!v.memories.length)$("person-facts").append(node("p","Ancora niente. Impara leggendo la chat.","muted"));
  else if(v.memories.length>6)$("person-facts").append(node("p","E altre "+(v.memories.length-6)+".","muted"));
  $("person-work").replaceChildren(...(v.work.length?[node("h3","In sospeso"),...v.work.map(w=>row(w.title,w.due_at?"Entro "+fmt(new Date(w.due_at)/1000):""))]:[]));
}
async function saveLevel(level){
  const mine=selected,v=await call("person_level",{jid:mine.jid,level,expected_revision:person.revision,confirmed:true});
  if(selected!==mine)return;renderPerson(v,false);if(policySnapshot)await loadPolicy(mine);
  notice({osserva:"Bea osserva e basta in questa chat.",propone:"Bea ti proporrà le risposte sulla tua chat WhatsApp e in Oggi.",risponde:"Da ora Bea risponde qui come te."}[level]);
}
$("level-yes").onclick=()=>manage($("level-yes"),()=>saveLevel("risponde"));
$("level-no").onclick=()=>{$("level-confirm").hidden=true};
async function savePersonSettings(changes){
  const mine=selected,p=await call("settings",{jid:mine.jid,expected_revision:person.revision,confirmed:true,changes});
  if(selected!==mine)return;
  const v=await call("person",{jid:mine.jid});
  if(selected===mine){renderPerson(v,"scope" in changes);fillPolicy(mine,p);notice("Salvato per "+mine.name+".")}
}
submit("person-form",()=>savePersonSettings({scope:$("scope").value.trim()}));
$("person-memory").onclick=()=>manage($("person-memory"),async()=>{const c=selected;if(!c)return;showPage("memory");$("memory-state").value="all";memoryPage=0;memoryGroup={key:c.jid,name:c.name};await loadMemory()});
$("person-call").onclick=()=>manage($("person-call"),async()=>{const c=selected;if(!c)return;showPage("voice");await refreshVoice(true);selectCandidate({chat_jid:c.jid,name:c.name});$("voice-objective").focus()});
$("person-favorite").onclick=()=>manage($("person-favorite"),async()=>{const c=selected;if(!c)return;favorites=await call("favorite_save",{jid:c.jid,name:c.name,enabled:!isFavorite(c.jid)});if(selected===c)$("person-favorite").textContent=isFavorite(c.jid)?"Togli dai preferiti":"Aggiungi ai preferiti";renderContacts()});
async function events() {
  const c=selected;if(!c)return;
  const list=await call("reply_feed",{jid:c.jid}),container=$("events");
  if(selected!==c||container.querySelector("details[open]"))return;
  container.replaceChildren(...list.map(item=>replyRow(item)));
  if(!list.length)container.append(node("p","Bea non ha ancora gestito messaggi qui.","muted"));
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
$("name").oninput=()=>{if(!$("name").value.trim())$("results").replaceChildren()};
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
  $("history-results").replaceChildren(...list.map(m=>row(m.content||("["+m.media_type+"]"),new Date(m.timestamp).toLocaleString("it-IT",{timeZone:"Europe/Rome"})+(m.is_from_me?" · Tu":"")+" · ID "+m.id)));
  if(!list.length)$("history-results").append(node("p","Nessun risultato sincronizzato.","muted"));
  $("history-prev").disabled=page===0;$("history-next").disabled=list.length<25;
  $("history-status").textContent="Pagina "+(page+1)+" · Lo storico remoto può essere incompleto.";
}
submit("history",()=>renderHistory(0));
$("history-prev").onclick=()=>manage($("history-prev"),()=>renderHistory(historySelection===selected?.jid?Math.max(0,historyPage-1):0));
$("history-next").onclick=()=>manage($("history-next"),()=>renderHistory(historySelection===selected?.jid?historyPage+1:0));
$("history-request").onclick=()=>manage($("history-request"),async()=>{
  const c=selected;if(!c)return;const a=await call("history_anchor",{jid:c.jid});
  if(selected!==c)return;
  if(!a.can_request){$("history-status").textContent="Nessun messaggio locale da cui richiedere lo storico. Apri la chat sul telefono o attendi la sincronizzazione.";return;}
  if(!window.confirm("Richiedere fino a 50 messaggi precedenti da WhatsApp per questa chat?"))return;
  const r=await call("history_request",{jid:c.jid,confirmed:true,request_id:crypto.randomUUID()},30000);
  if(selected!==c)return;
  $("history-status").textContent="Richiesta: "+(r.state||"ricevuta")+". La disponibilità dei messaggi dipende dal telefono. Non ripetere automaticamente.";
});

$("chat-back").onclick=()=>{$("chat-workspace").classList.remove("chat-open");selected=null;resetPerson();$("details").hidden=true;$("empty-chat").hidden=false;window.scrollTo?.(0,0);if(state)renderContacts()};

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
let voiceSettings=null, voiceBusy=false, voiceLoading=false, pairLoading=false, qrUrl=null, voicePending=null, voiceChosen=null;
let routing=null,routeChosen=null,incomingBusy=false,incomingSignature="",lastPairRefresh=0,liveSelected=null,liveDismissed=null,liveBusy=false,liveSignature="",liveHistorySignature="";
const voiceLabels={offer_sent:"Offerta inviata",accepted:"Accettata · connessione",media_ready:"Audio collegato",duration_limit:"Limite raggiunto",queued:"In coda",initializing:"Connessione",dialing:"Chiamata in avvio",ringing:"Squilla",connected:"In corso",completed:"Completata",ended:"Terminata",failed:"Errore",no_answer:"Nessuna risposta",rejected:"Rifiutata",cancelled:"Interrotta",unknown_no_retry:"Esito incerto"};
const voiceActive=new Set(["offer_sent","accepted","media_ready","queued","initializing","dialing","ringing","connected"]);
const isActive=c=>typeof c.active==="boolean"?c.active:voiceActive.has(c.state);
const voiceReady=s=>!!(s?.enabled&&s?.paired&&s?.worker_installed&&s?.key_configured);
const failureLabel=r=>({oom_kill:"Memoria insufficiente",voip_stack_error:"Stack VoIP non pronto",model_unavailable:"Modello Live non disponibile",setup_rejected:"Setup Gemini rifiutato",auth_denied:"Accesso Gemini negato",quota:"Quota Gemini esaurita",audio_timeout:"Nessun audio ricevuto",requires_qr:"Sessione scaduta",timeout:"Tempo di avvio scaduto",worker_killed:"Worker terminato"}[r]||r||"Da verificare");
const voiceMinutes=sec=>new Intl.NumberFormat("it-IT",{maximumFractionDigits:1}).format((sec||0)/60)+" min";
function voiceNotice(text){$("voice-message").textContent=text||"";$("voice-message").hidden=!text;if($("voice-page").hidden)notice(text||"")}
async function voiceCall(name,extra={}){
  const d=await call(name,extra);
  if(d?.voice_error){const error=Error(d.voice_error);error.noCall=true;throw error}
  return d;
}
function clearQr(){
  if(qrUrl){URL.revokeObjectURL(qrUrl);qrUrl=null}
  $("voice-qr").removeAttribute("src");$("voice-qr-area").hidden=true;
}
function resetVoice(){
  $("gemini-model-results").replaceChildren();$("calendar-results").replaceChildren();
  geminiModelSelection=null;for(const [r] of GEMINI_ROLES){$("gemini-"+r).replaceChildren();$("gemini-"+r).disabled=true;$("gemini-test-"+r).disabled=true}$("gemini-model-save").disabled=true;$("gemini-model-status").textContent="Carica le impostazioni del provider.";
  routing=null;routeChosen=null;incomingSignature="";$("voice-incoming").hidden=true;$("voice-incoming-list").replaceChildren();$("voice-route-list").replaceChildren();$("voice-route-results").replaceChildren();$("voice-route-rule").hidden=true;
  clearQr();voiceSettings=null;voicePending=null;voiceChosen=null;voiceBusy=false;liveSelected=null;liveDismissed=null;liveSignature="";liveHistorySignature="";$("voice-live-panel").hidden=true;$("voice-live-transcript").replaceChildren();$("voice-live-summary").replaceChildren();
  for(const id of ["voice-recipient","voice-objective","voice-instructions"])$(id).value="";
  $("voice-confirm").checked=false;
  for(const id of ["voice-candidates","voice-history","voice-connections","voice-usage"])$(id).replaceChildren();
  $("voice-pair-status").textContent="";voiceNotice("");
}
// Three areas; calls, search and memory are rooms inside them.
const PAGES={today:"today",voice:"today",search:"today",people:"people",memory:"people",settings:"settings"};
function showPage(name,settingsArea=null){
  const next=PAGES[name]?name:"today";
  for(const n of Object.keys(PAGES))$(n+"-page").hidden=n!==next;
  for(const n of new Set(Object.values(PAGES))){const active=PAGES[next]===n;$("nav-"+n).classList.toggle("active",active);$("nav-"+n).setAttribute("aria-pressed",String(active))}
  if(next==="people"&&!selected)$("chat-workspace").classList.remove("chat-open");
  if(next==="settings")showSettingsArea(settingsArea).catch(e=>notice(e.message));else{clearQr();cancelV18Credential()}
  window.scrollTo?.(0,0);
}
function voiceSettingsVisible(){return !$("settings-page").hidden&&!$("setting-voice").hidden}
function connectionSettingsVisible(){return !$("settings-page").hidden&&!$("setting-links").hidden}
function voiceContextVisible(){return !$("voice-page").hidden||voiceSettingsVisible()||connectionSettingsVisible()}
function renderVoiceSettings(s,fill){
  voiceSettings=s;
  $("voice-release").textContent=s.backend_release?`Runtime ${s.backend_release} · ${s.incoming_auto_answer?.mode==="all"?"Risposta automatica attiva":"Assistente vocale"}`:"Versione runtime non comunicata";
  const caps=s.capabilities||{}; $("voice-capabilities").replaceChildren(...[["Ragionamento",caps.public_reasoning?(s.gemini?.reasoning?.ok?"Verificato":s.reasoning_model||"Configurato"):"Non verificato"],["Ricerca pubblica",caps.public_search?(s.gemini?.public_search?.ok?"Verificata":"Configurata · da verificare"):"Non verificata"],["Memoria",caps.scoped_memory?"Solo dati autorizzati":"Non verificata"],["Calendario in ingresso",caps.incoming_calendar_configured?"Contatti autorizzati":"Non autorizzato"],["Trascrizione",caps.live_transcript?"Live · nessun audio grezzo":"Non verificata"]].map(([a,b])=>row(a,b)));
  $("voice-state").textContent=voiceReady(s)?(s.gemini?.ok?"Chiamate abilitate":"Abilitate · verifica audio consigliata"):s.paired&&s.gemini?.ok?"Pronto · in pausa":s.saved_auth?"WhatsApp collegato · "+(s.pairing_active?"verifica in corso":"motore da verificare"):"Da collegare";
  $("voice-state").className="voice-state "+(voiceReady(s)&&s.gemini?.ok?"good":"");
  $("voice-enabled").checked=!!s.enabled;
  $("voice-enabled").disabled=!s.enabled&&!(s.paired&&s.worker_installed&&s.key_configured);
  $("voice-pair").disabled=!!s.paired||!s.worker_installed||!!s.pairing_active||s.gemini?.status==="checking";
  $("voice-pair").textContent=s.saved_auth&&!["requires_qr","whatsapp_401","whatsapp_403","whatsapp_440"].includes(s.voip_reason)?"Verifica sessione salvata":"Genera QR";
  $("voice-pair-help").textContent=s.saved_auth?"La sessione WhatsApp è salvata. Non occorre ripetere il QR, salvo revoca del dispositivo.":"Usa WhatsApp → Dispositivi collegati → Collega un dispositivo. Il QR resta nella sessione privata.";
  $("voice-dial").disabled=voiceBusy||!voiceReady(s);
  $("voice-duration").max=String(s.max_seconds);
  if(fill){
    $("voice-duration").value=String(Math.min(s.max_seconds,Number($("voice-duration").value)||s.max_seconds));
    $("voice-language").value=s.language;
    $("voice-model").value=s.live_model||s.model||"";
    $("voice-name").value=s.voice;
    $("voice-instructions").value=s.instructions;
    $("voice-max").value=s.max_seconds;
    $("voice-ring").value=s.ring_seconds;
    $("voice-day").value=s.max_daily_seconds/60;
    $("voice-month").value=s.max_monthly_seconds/60;
  }
  $("voice-models").replaceChildren(...(s.gemini?.available_models||[]).map(model=>{const el=node("option");el.value=model;return el}));
  $("voice-connections").replaceChildren(
    row("Autenticazione WhatsApp",s.saved_auth?"Collegata · credenziali salvate":"Non abbinata"),
    row("Motore VoIP",s.paired?"Pronto · verificato":s.pairing_active?"Verifica: "+(s.voip_stage||"avvio"):s.voip_reason?failureLabel(s.voip_reason):s.worker_installed?"Installato · da verificare":"Non disponibile"),
    row("Gemini Live",s.gemini?.ok?s.model+" · audio sintetico verificato":s.gemini?.status==="checking"?"Verifica audio in corso":s.key_configured?s.model+" · "+failureLabel(s.gemini?.reason):"Chiave non configurata"),
    row("Chiamate reali",s.live_call_verified?"Collaudate":"Da collaudare"),
    row("Google · agenda e posta",googleSummary(s.google_calendar)));
  const google=s.google_calendar||{},linked=google.connected||google.mail;
  if(google.configured){
    if(!(google.connected&&google.mail)||google.mail_failing)$("voice-connections").append(action(linked?"Collega di nuovo Google":"Collega Google",async()=>{
      const grant=await voiceCall("voice_google_connect");
      if(grant.status!=="consent_required")throw Error("Configura prima OAuth Google.");
      const url=new URL(grant.authorization_url);if(url.origin!=="https://accounts.google.com")throw Error("Indirizzo OAuth non valido");
      window.location.assign(url.href);
    }));
    if(linked)$("voice-connections").append(action("Scollega Google",async()=>{
      if(!window.confirm("Bea non leggerà più disponibilità e posta. Scollegare?"))return;
      await voiceCall("voice_google_disconnect");await refreshVoice(false);
    }));
  }
  const usage=(title,reserved,max)=>{
    const el=node("div",null,"usage-item"),top=node("div",null,"usage-top");
    top.append(node("span",title),node("strong",voiceMinutes(reserved)+" / "+voiceMinutes(max)));
    const meter=node("progress");meter.max=max;meter.value=Math.min(max,reserved||0);meter.setAttribute("aria-label",title);
    el.append(top,meter,node("small","Durata massima riservata"));return el;
  };
  $("voice-usage").replaceChildren(usage("Oggi",s.daily_reserved_seconds,s.max_daily_seconds),usage("Questo mese",s.monthly_reserved_seconds,s.max_monthly_seconds));
}
async function refreshIncoming(){
  if(incomingBusy||!authenticated||document.hidden)return;
  incomingBusy=true;const epoch=generation;
  try{
    const d=await voiceCall("voice_incoming");if(epoch!==generation||!authenticated)return;
    const offers=d.offers||[],signature=JSON.stringify(offers);
    if(signature===incomingSignature)return;incomingSignature=signature;
    $("voice-incoming").hidden=!offers.length;
    $("voice-incoming-list").replaceChildren(...offers.map(o=>{
      const wrap=node("div",null,"voice-record");wrap.append(node("strong",callerName(o)),node("p",o.auto_in===null?"In attesa della tua risposta":"Bea risponderà tra "+o.auto_in+" s","muted"));
      const buttons=node("div",null,"voice-live-actions");
      for(const [label,decision] of [["Rispondo io","manual"],["Fai rispondere Bea","delegate"]]){
        const b=action(label,async()=>{await voiceCall("voice_incoming_decision",{call_id:o.id,decision});incomingSignature="";await refreshIncoming();if(decision==="delegate"){showPage("voice");await refreshVoice(false)}});buttons.append(b);
      }wrap.append(buttons);return wrap;
    }));
  }finally{incomingBusy=false}
}
function renderRouting(v){
  routing=v;$("voice-default-delay").value=v.default_delay;$("voice-unknown-delay").value=v.unknown_delay;
  $("voice-route-list").replaceChildren(...Object.entries(v.rules||{}).map(([id,rule])=>row(callerName({recipient:id}),rule==="manual"?"Solo io":"Bea dopo "+rule+" s",action("Rimuovi",async()=>{const rules={...routing.rules};delete rules[id];renderRouting(await voiceCall("voice_route_save",{settings:{...routing,rules}}))}))));
}
async function loadRouting(){renderRouting(await voiceCall("voice_routing"))}
submit("voice-routing-form",async()=>{if(!routing)return;renderRouting(await voiceCall("voice_route_save",{settings:{...routing,default_delay:Number($("voice-default-delay").value),unknown_delay:Number($("voice-unknown-delay").value)}}));voiceNotice("Regole salvate.")});
submit("voice-route-lookup",async()=>{
  routeChosen=null;$("voice-route-rule").hidden=true;const result=await voiceCall("contacts",{query:$("voice-route-query").value.trim()});const rows=(result.matches||[]).filter(c=>/^[0-9]+@(lid|s\.whatsapp\.net)$/.test(c.chat_jid));
  $("voice-route-results").replaceChildren(...rows.map(c=>action((c.name||"Contatto")+" · "+c.chat_jid.split("@")[0].slice(-4),()=>{routeChosen=c.chat_jid;$("voice-route-rule").hidden=false;$("voice-route-results").replaceChildren(node("p",c.name||c.chat_jid));const old=routing?.rules?.[routeChosen];$("voice-route-mode").value=old==="manual"?"manual":[2,15,20].includes(old)?String(old):"15"})));
  if(!rows.length)$("voice-route-results").append(node("p","Nessun contatto trovato.","muted"));
});
submit("voice-route-rule",async()=>{if(!routing||!routeChosen)return;const mode=$("voice-route-mode").value;renderRouting(await voiceCall("voice_route_save",{settings:{...routing,rules:{...routing.rules,[routeChosen]:mode==="manual"?mode:Number(mode)}}}));routeChosen=null;$("voice-route-rule").hidden=true;$("voice-route-results").replaceChildren();voiceNotice("Eccezione salvata.")});
function callerName(c){const contact=state?.contacts?.find(x=>x.jid===c.recipient);return c.name||contact?.name||"Contatto •"+String(c.recipient||"").split("@")[0].slice(-4)}
function selectLive(id){liveSelected=id;liveDismissed=null;liveSignature="";$("voice-live-panel").hidden=false;$("voice-live-transcript").replaceChildren(node("p","Caricamento…","muted"));$("voice-live-summary").replaceChildren();refreshLive().catch(e=>voiceNotice(e.message))}
$("voice-live-close").onclick=()=>{liveDismissed=liveSelected;liveSelected=null;liveSignature="";$("voice-live-panel").hidden=true;$("voice-live-transcript").replaceChildren();$("voice-live-summary").replaceChildren()};
$("voice-live-end").onclick=()=>manage($("voice-live-end"),async()=>{if(liveSelected)await voiceCall("voice_end",{call_id:liveSelected});await refreshLive()});
function renderLiveDetail(d,c){
  const transcript=$("voice-live-transcript"), wasNearBottom=transcript.scrollHeight-transcript.scrollTop-transcript.clientHeight<60;
  const phase={listening:"In ascolto",speaking:"Bea sta parlando",thinking:"Bea sta elaborando"}[d.live?.phase];
  $("voice-live-heading").textContent=callerName(c);
  $("voice-live-kind").textContent=isActive(c)?"In diretta":"Conversazione conclusa";
  const seconds=Math.max(0,Math.floor((c.ended||Date.now()/1000)-c.created));
  $("voice-live-meta").textContent=(c.direction==="inbound"?"In entrata":"In uscita")+" · "+fmt(c.created)+" · "+Math.floor(seconds/60)+":"+String(seconds%60).padStart(2,"0");
  $("voice-live-phase").textContent=isActive(c)?(c.media_verified&&phase?phase:voiceLabels[c.state]||c.state):(voiceLabels[c.state]||c.state);
  $("voice-live-phase").className="voice-state "+(isActive(c)?"good":"");
  $("voice-live-end").hidden=!isActive(c);
  const signature=JSON.stringify([d.transcript,d.summary,d.proposals,d.metrics]);
  if(signature!==liveSignature){
    liveSignature=signature;
    const groups=[];
    for(const seg of d.transcript||[]){const last=groups[groups.length-1];if(last&&last.speaker===seg.speaker&&seg.at_ms-last.at<2000){last.text+=" "+seg.text;last.at=seg.at_ms}else groups.push({speaker:seg.speaker,text:seg.text,at:seg.at_ms})}
    transcript.replaceChildren(...groups.map(g=>{const line=node("div",null,"voice-turn "+(g.speaker==="assistant"?"assistant":"recipient"));line.append(node("small",g.speaker==="assistant"?"Bea":"Interlocutore"),node("p",g.text));return line}));
    if(!groups.length)transcript.append(node("p",isActive(c)?"In attesa della prima frase…":"Nessuna trascrizione disponibile.","muted"));
    if(wasNearBottom)transcript.scrollTop=transcript.scrollHeight;
    const summary=$("voice-live-summary");summary.replaceChildren();
    if(d.summary?.summary)summary.append(node("h3","Riepilogo"),node("p",d.summary.summary,"voice-summary"));
    for(const p of d.proposals||[]){summary.append(row("Proposta · "+(p.state||"da verificare"),p.proposal?.summary||""))}
    const metrics=d.metrics;
    if(metrics&&typeof metrics==="object"&&Object.hasOwn(metrics,"input_frames")){
      const detail=node("details");detail.append(node("summary","Qualità della chiamata"));
      const ms=n=>Number.isFinite(n)?n+" ms":"Non misurato";
      detail.append(row("Primo audio locale",ms(metrics.first_playout_ms)),row("Trascrizione → audio locale",ms(metrics.transcript_to_playout_mean_ms)),row("Interruzioni gestite",String(metrics.interruptions??"—")),row("Frame in ingresso persi",String(metrics.input_dropped??"—")),row("Picco audio in attesa",ms(metrics.peak_pending_audio_ms)),node("p","Misure del bridge locale, non latenza percepita dall’interlocutore.","muted"));
      summary.append(detail);
    }
  }
  $("voice-live-sync").textContent=(isActive(c)?"Aggiornato "+new Date().toLocaleTimeString("it-IT")+" · ":"")+"Trascrizione automatica, non verificata. Nessun audio grezzo conservato.";
}
async function refreshLive(){
  if(liveBusy||!authenticated||$("voice-page").hidden||document.hidden)return;
  liveBusy=true;const epoch=generation;
  try{
    const data=await voiceCall("voice_live");
    if(epoch!==generation||!authenticated||$("voice-page").hidden)return;
    renderCalls(data.calls||[]);
    const current=(data.calls||[]).find(c=>isActive(c));
    if(current&&current.id!==liveDismissed&&current.id!==liveSelected){liveSelected=current.id;liveSignature="";$("voice-live-panel").hidden=false}
    const selected=(data.calls||[]).find(c=>c.id===liveSelected);
    if(!selected)return;
    const id=selected.id,detail=await voiceCall("voice_detail",{call_id:id});
    if(epoch===generation&&authenticated&&liveSelected===id&&!$("voice-page").hidden){ $("voice-live-panel").hidden=false;renderLiveDetail(detail,selected)}
  }finally{liveBusy=false}
}
function renderCalls(calls){
  const parent=$("voice-history");
  const signature=JSON.stringify(calls);if(signature===liveHistorySignature)return;liveHistorySignature=signature;
  const items=calls.map(c=>{
    const item=node("article",null,"voice-record"),top=node("div",null,"voice-record-top"),meta=node("div");
    meta.append(node("strong",callerName(c)),node("small",(c.direction==="inbound"?"Entrata":"Uscita")+" · "+fmt(c.created)));
    const status=node("span",voiceLabels[c.state]||c.state,"voice-record-state"+(c.state==="completed"?" good":""));
    top.append(meta,status);item.append(top,node("p",c.objective||""));
    if(c.summary)item.append(node("p",c.summary,"voice-summary"));
    for(const proposal of c.proposed_actions||[]){
      const box=node("div",null,"attachment");box.append(node("strong","Proposta per ChatGPT · non eseguita"),node("p",proposal.title),node("small",[proposal.details,proposal.start,proposal.end,(proposal.participants||[]).join(", ")].filter(Boolean).join(" · ")));item.append(box);
    }
    item.append(action(isActive(c)?"Segui in diretta":"Apri conversazione",()=>selectLive(c.id)));
    if(isActive(c)){
      item.append(action("Interrompi chiamata",async()=>{await voiceCall("voice_end",{call_id:c.id});await refreshVoice(false)}));
    }else if(c.state==="unknown_no_retry")item.append(node("small","Non richiamare senza verificare l’esito.","warn"));
    return item;
  });
  parent.replaceChildren(...items);
  $("voice-dial").disabled=voiceBusy||!voiceReady(voiceSettings)||calls.some(isActive);
  if(!items.length){const empty=node("div",null,"voice-empty");empty.append(node("h3","Nessuna chiamata"),node("p","Gli esiti delle chiamate compariranno qui.","muted"));parent.append(empty)}
}
function googleSummary(g){
  if(!g?.configured)return "Da configurare qui sopra, in Google OAuth";
  if(!g.connected&&!g.mail)return "Da collegare. Bea legge soltanto: non invia e non cancella email.";
  if(g.mail&&g.mail_failing)return "La posta non risponde: collega di nuovo Google";
  return g.connected&&g.mail?"Agenda e posta collegate, sola lettura":g.mail?"Collegata solo la posta":"Collegata solo l’agenda";
}
async function refreshVoice(fill=false){
  if(voiceLoading)return;
  voiceLoading=true;
  try{
    const d=await voiceCall("voice_overview");
    if(!voiceContextVisible()||!authenticated)return;
    renderVoiceSettings(d.settings,fill||!voiceSettings);liveHistorySignature="";renderCalls(d.calls);
    if(!$("voice-page").hidden){await refreshIncoming().catch(()=>{});await refreshLive().catch(()=>{});}if(voiceSettingsVisible()&&(fill||!routing))await loadRouting();if(connectionSettingsVisible())await refreshIntegrations().catch(e=>voiceNotice(e.message));
  }finally{voiceLoading=false}
}
function selectCandidate(c){
  voiceChosen=c.chat_jid;
  $("voice-recipient").value=c.name||c.whatsapp_name||c.chat_jid;
  $("voice-candidates").replaceChildren(node("small","Contatto selezionato •"+c.chat_jid.split("@")[0].slice(-4)));
}
function renderCandidates(matches){
  const parent=$("voice-candidates");
  parent.replaceChildren(node("p",matches?.length?"Seleziona il destinatario esatto.":"Nessun contatto verificato trovato.","muted"));
  for(const c of matches||[]){
    if(!c.chat_jid||c.chat_jid.endsWith("@g.us"))continue;
    parent.append(row(c.name||c.whatsapp_name||"Contatto",contactMatchLabel(c),action("Seleziona",()=>selectCandidate(c))));
  }
}
function renderPair(d){
  if(!connectionSettingsVisible())return;
  $("voice-pair").disabled=d.pairing||d.paired||voiceSettings?.gemini?.status==="checking";
  $("voice-pair-status").textContent=d.paired?"Motore VoIP verificato.":d.pairing?(d.saved_auth?"Sessione salvata; verifica del motore: "+(d.stage||"avvio"):"In attesa di scansione."):d.failed?(d.saved_auth?"WhatsApp collegato. Motore: "+failureLabel(d.reason):"Abbinamento non riuscito. Genera un nuovo QR."):"";
  clearQr();
  if(d.qr&&d.pairing&&!d.paired){
    qrUrl=URL.createObjectURL(new Blob([Uint8Array.from(atob(d.qr),x=>x.charCodeAt(0))],{type:d.qr_mime==="image/svg+xml"?"image/svg+xml":"image/png"}));
    $("voice-qr").src=qrUrl;$("voice-qr-area").hidden=false;
  }
}
async function refreshPair(){
  if(pairLoading||!connectionSettingsVisible()||!authenticated)return;
  pairLoading=true;
  try{
    const d=await voiceCall("voice_pair_status");
    renderPair(d);
    await refreshVoice(false);
  }finally{pairLoading=false}
}
$("voice-refresh").onclick=()=>manage($("voice-refresh"),()=>refreshVoice(false));
$("voice-check").onclick=()=>manage($("voice-check"),async()=>{await voiceCall("voice_preflight");await refreshVoice(true);await refreshPair()});
$("voice-pair").onclick=()=>manage($("voice-pair"),async()=>{renderPair(await voiceCall("voice_pair"));await refreshPair()});
$("voice-enabled").onchange=()=>manage($("voice-enabled"),async()=>{
  try{const s=await voiceCall("voice_save",{changes:{enabled:$("voice-enabled").checked}});renderVoiceSettings(s,true);voiceNotice(s.enabled?"Chiamate abilitate.":"Chiamate disabilitate.")}
  catch(e){$("voice-enabled").checked=!!voiceSettings?.enabled;throw e}
});
submit("voice-budget-form",async()=>{
  const changes={max_seconds:Number($("voice-max").value),ring_seconds:Number($("voice-ring").value),max_daily_seconds:Number($("voice-day").value)*60,max_monthly_seconds:Number($("voice-month").value)*60};
  renderVoiceSettings(await voiceCall("voice_save",{changes}),true);voiceNotice("Limiti salvati.");
});
submit("voice-agent-form",async()=>{
  const model=$("voice-model").value.trim();
  const changes={language:$("voice-language").value,voice:$("voice-name").value,instructions:$("voice-instructions").value,live_model:model===voiceSettings?.model?(voiceSettings?.live_model||""):model};
  renderVoiceSettings(await voiceCall("voice_save",{changes}),true);voiceNotice("Preferenze salvate.");
});
$("voice-recipient").addEventListener("input",()=>{voiceChosen=null;$("voice-candidates").replaceChildren()});
submit("voice-call-form",async()=>{
  if(voiceBusy||!voiceReady(voiceSettings))return;
  if(!$("voice-confirm").checked)throw Error("Autorizza questa chiamata.");
  voiceBusy=true;
  const args={recipient:voiceChosen||$("voice-recipient").value.trim(),objective:$("voice-objective").value.trim(),max_duration_seconds:Number($("voice-duration").value),confirmed:true};
  const fingerprint=JSON.stringify(args);
  if(voicePending&&voicePending.fingerprint!==fingerprint){voiceBusy=false;throw Error("L’esito della richiesta precedente è incerto. Controlla lo storico prima di modificare l’incarico.")}
  if(!voicePending)voicePending={fingerprint,id:crypto.randomUUID()};
  try{
    const d=await voiceCall("voice_start",{...args,request_id:voicePending.id});
    voicePending=null;
    if(d.status==="recipient_unresolved"){renderCandidates(d.candidates);voiceNotice("Nessuna chiamata avviata. Seleziona un contatto.");return}
    $("voice-confirm").checked=false;$("voice-objective").value="";$("voice-candidates").replaceChildren();
    voiceNotice("Richiesta ricevuta. Controlla lo stato nello storico.");
    await refreshVoice(false);
  }catch(e){
    // Owner-facing API validation is an explicit no-call outcome; a transport failure is uncertain.
    if(e.noCall){voicePending=null;voiceNotice(e.message);return}
    voiceNotice("Richiesta non confermata: "+e.message+". Controlla lo storico; un nuovo tentativo identico non duplica la richiesta.");
    const id=voicePending?.id;
    try{
      const data=await voiceCall("voice_overview");
      if(data.calls.some(c=>c.id===id)){voicePending=null;$("voice-confirm").checked=false}
      renderVoiceSettings(data.settings,false);renderCalls(data.calls);
    }catch{}
  }finally{voiceBusy=false;await refreshVoice(false).catch(()=>{})}
});

function renderIntegrations(b,c){
  $("bark-status").textContent=b.configured?(b.last_result?.provider_accepted?"Ultima richiesta accettata da Bark · consegna da verificare":"Pronto · prova consigliata"):"Configura la chiave Bark in Impostazioni · Connessioni";
  $("bark-previews").checked=!!b.previews;$("bark-previews").disabled=!b.configured;$("bark-enabled").checked=!!b.enabled;$("bark-enabled").disabled=!b.configured;$("bark-test").disabled=!b.configured;
  $("icloud-contacts-status").textContent=c.syncing?"Sincronizzazione in corso…":!c.configured?"Configura account e password app iCloud in Impostazioni · Connessioni":c.last_result?.ok===false?"Ultima sincronizzazione non riuscita":c.last_sync?c.count+" numeri · "+fmt(c.last_sync):"Pronto per la prima sincronizzazione";
  $("icloud-contacts-enabled").checked=!!c.enabled;$("icloud-contacts-enabled").disabled=!c.configured;$("icloud-contacts-sync").disabled=!c.enabled||c.syncing;
}
async function refreshIntegrations(){const [b,c,cal]=await Promise.all([voiceCall("bark_status"),voiceCall("icloud_contacts_status"),call("calendar_status")]);renderIntegrations(b,c);renderCalendar(cal)}
function renderCalendar(c){$("calendar-status").textContent=c.live_verified?"Disponibilità verificata":c.credentials_present?"Credenziali presenti · verifica necessaria":"Credenziali mancanti";$("calendar-results").replaceChildren(...(c.calendar_results||c.last_probe?.calendar_results||[]).map(r=>row(r.alias,r.verified?"Verificato":"Non verificato · "+(r.error_code||"Errore"))))}
$("calendar-probe").onclick=()=>manage($("calendar-probe"),async()=>{const r=await call("calendar_probe",{},50000);renderCalendar({...r,credentials_present:true});voiceNotice(r.live_verified?"Calendari verificati.":"Disponibilità non ancora verificata per tutti i calendari.")});
$("bark-enabled").onchange=()=>manage($("bark-enabled"),async()=>{await voiceCall("bark_save",{enabled:$("bark-enabled").checked});await refreshIntegrations()});
$("bark-previews").onchange=()=>manage($("bark-previews"),async()=>{if($("bark-previews").checked&&!window.confirm("Mostrare estratti dei contenuti nelle notifiche inviate tramite Bark?")){$("bark-previews").checked=false;return}await voiceCall("bark_save",{enabled:$("bark-enabled").checked,previews:$("bark-previews").checked});await refreshIntegrations()});
$("bark-test").onclick=()=>manage($("bark-test"),async()=>{const r=await voiceCall("bark_test");await refreshIntegrations();voiceNotice(r.provider_accepted?"Bark ha accettato la notifica. Verifica l'iPhone.":"Bark non ha accettato la notifica.")});
$("icloud-contacts-enabled").onchange=()=>manage($("icloud-contacts-enabled"),async()=>{await voiceCall("icloud_contacts_save",{enabled:$("icloud-contacts-enabled").checked});await refreshIntegrations()});
$("icloud-contacts-sync").onclick=()=>manage($("icloud-contacts-sync"),async()=>{await voiceCall("icloud_contacts_sync");voiceNotice("Sincronizzazione richiesta. Lo stato si aggiorna automaticamente.");await refreshIntegrations()});

const GEMINI_ROLES=[["text","Risposte automatiche e bozze"],["fallback","Riserva automatica"],["media","Foto, video e sticker"],["learning","Memoria e stile"],["reasoning","Consigli di Bea e ragionamento nelle chiamate"],["search","Ricerca online"],["live","Voce Gemini Live"]];
let geminiModelSelection=null,geminiModelBusy=false;
function renderModelSettings(d){
  geminiModelSelection=d.selection||null;
  for(const [role] of GEMINI_ROLES){
    const el=$("gemini-"+role),selected=d.selection?.[role]||"",list=d.options?.[role]||[];
    el.replaceChildren(...list.map(model=>{const e=node("option",model);e.value=model;return e}));
    el.value=selected;el.disabled=!selected;$("gemini-test-"+role).disabled=!selected;
  }
  $("gemini-model-save").disabled=!geminiModelSelection;
  $("gemini-model-status").textContent=d.catalog_checked_at?"Catalogo verificato · "+fmt(d.catalog_checked_at):"Modelli configurati · aggiorna il catalogo per verificare la disponibilità";
  $("gemini-model-results").replaceChildren(...GEMINI_ROLES.filter(([r])=>d.last_test?.[r]).map(([r,label])=>modelResult(label,d.last_test[r])));
}
function modelResult(label,r){
  return row(label,r.model+" · "+(r.ok?"Test riuscito"+(r.latency_ms!=null?" · "+r.latency_ms+" ms":""):decisionReason(r.reason)||"Test fallito"));
}
async function loadModelSettings(){
  loadV18Costs().catch(e=>{if(authenticated)$("v18-cost-status").textContent=e.message;});
  if(geminiModelBusy)return;const epoch=generation;
  try{const d=await call("gemini_model_settings");if(authenticated&&epoch===generation)renderModelSettings(d)}
  catch(e){if(epoch===generation)$("gemini-model-status").textContent="Impostazioni non disponibili: "+e.message}
}
async function modelOperation(fn){
  if(geminiModelBusy)return;geminiModelBusy=true;const epoch=generation;
  for(const [r] of GEMINI_ROLES){$("gemini-"+r).disabled=true;$("gemini-test-"+r).disabled=true}
  $("gemini-model-save").disabled=$("gemini-model-refresh").disabled=true;
  try{await fn(epoch)}
  finally{
    geminiModelBusy=false;
    if(authenticated&&epoch===generation){
      for(const [r] of GEMINI_ROLES){$("gemini-"+r).disabled=!geminiModelSelection;$("gemini-test-"+r).disabled=!geminiModelSelection}
      $("gemini-model-save").disabled=!geminiModelSelection;$("gemini-model-refresh").disabled=false;
    }
  }
}
$("gemini-model-refresh").onclick=()=>manage($("gemini-model-refresh"),()=>modelOperation(async epoch=>{
  const d=await call("gemini_model_catalog",{},50000);
  if(epoch===generation&&authenticated)renderModelSettings(d);
}));
for(const [role,label] of GEMINI_ROLES){
  $("gemini-test-"+role).onclick=()=>manage($("gemini-test-"+role),()=>modelOperation(async epoch=>{
    const r=await call("gemini_model_test",{role,model:$("gemini-"+role).value},45000);
    if(epoch===generation&&authenticated)$("gemini-model-results").replaceChildren(modelResult(label,r));
  }));
}
submit("gemini-model-form",()=>modelOperation(async epoch=>{
  if(!geminiModelSelection)return;
  const changes={};
  for(const [role] of GEMINI_ROLES){const v=$("gemini-"+role).value;if(v&&v!==geminiModelSelection[role])changes[role]=v;}
  if(!Object.keys(changes).length){$("gemini-model-status").textContent="Nessuna modifica.";return}
  const result=await call("gemini_model_save",{changes},50000);
  if(epoch!==generation||!authenticated)return;
  renderModelSettings(result.settings);
  $("gemini-model-status").textContent=result.saved?"Modelli salvati e verificati.":"Nessuna modifica applicata: uno o più test sono falliti.";
  if(result.tests?.length)$("gemini-model-results").replaceChildren(...result.tests.map(r=>modelResult(GEMINI_ROLES.find(([id])=>id===r.role)?.[1]||r.role,r)));
}));

let v18CostRevision=null,v18PriceRevision=null;
function resetV18Costs(){resetV18Attempts();v18CostRevision=null;v18PriceRevision=null;$("v18-price-form").reset();$("v18-price-save").disabled=true;$("v18-price-status").textContent="";$("v18-cost-save").disabled=true;$("v18-batch-save").disabled=true;$("v18-total").value="";$("v18-audio").value="";$("v18-cost-confirm").checked=false;$("v18-cost-status").textContent="";$("v18-batch-status").textContent="";$("v18-batch-enabled").checked=false;}
async function loadV18Costs(){const epoch=generation;const [c,b,p]=await Promise.all([call("v18_cost_status"),call("v18_memory_schedule"),call("v18_price_status")]);if(!authenticated||epoch!==generation)return;v18CostRevision=c.revision;v18PriceRevision=p.revision;$("v18-prices").value=JSON.stringify(p.prices||{},null,2);$("v18-price-confirm").checked=false;$("v18-price-save").disabled=false;$("v18-price-status").textContent=p.source==="dashboard"?"Massimali salvati · routing economico con budget attivo.":"Massimali non ancora configurati dalla dashboard.";$("v18-total").value=c.configured?String(c.total/1e6):"";$("v18-audio").value=c.configured?String(c.audio_reserved/1e6):"";$("v18-cost-confirm").checked=false;$("v18-cost-save").disabled=false;$("v18-cost-status").textContent=c.configured?"Residuo contabile stimato: $"+(c.remaining/1e6).toFixed(6)+" · "+(c.settled_attempts||0)+" costi riconciliati, "+((c.unknown_attempts||0)+(c.reserved_attempts||0))+" riserve non riconciliate. Riserva stimata, non fattura. Per le chiamate imposta un massimale per sessione e modello (live_session_bounded:MODELLO e voice_probe_bounded:MODELLO).":"Nessun budget configurato. Serve una configurazione prezzi verificata prima dell'attivazione."; $("v18-batch-enabled").checked=b.scheduled===true;$("v18-batch-start").value=b.window?.start||"01:00";$("v18-batch-end").value=b.window?.end||"06:00";$("v18-batch-save").disabled=false;$("v18-batch-status").textContent=b.scheduled?"Bea studia le chat passate solo nella fascia scelta.":"Bea studia le chat passate quando è libera.";}
function microUSD(value){if(!/^\d+(?:\.\d{1,6})?$/.test(value))throw Error("Importo non valido.");const [a,b=""]=value.split(".");const n=Number(a)*1e6+Number(b.padEnd(6,"0"));if(!Number.isSafeInteger(n)||n>1e12)throw Error("Importo non valido.");return n;}
submit("v18-cost-form",async()=>{if(v18CostRevision===null||!$("v18-cost-confirm").checked)throw Error("Conferma il budget.");const total=microUSD($("v18-total").value),audio=microUSD($("v18-audio").value);if(audio>total)throw Error("Riserva superiore al budget.");await call("v18_cost_configure",{confirmed:true,total_micros:total,audio_micros:audio,expected_revision:v18CostRevision});await loadV18Costs();notice("Budget salvato.");});
submit("v18-price-form",async()=>{if(v18PriceRevision===null||!$("v18-price-confirm").checked)throw Error("Conferma i massimali.");let prices;try{prices=JSON.parse($("v18-prices").value)}catch{throw Error("Tabella JSON non valida.")}await call("v18_price_configure",{confirmed:true,prices,expected_revision:v18PriceRevision});await loadV18Costs();notice("Massimali salvati.");});
submit("v18-batch-form",async()=>{const window=$("v18-batch-enabled").checked?{start:$("v18-batch-start").value,end:$("v18-batch-end").value,timezone:"Europe/Rome",days:[1,2,3,4,5,6,7]}:null;await call("v18_memory_schedule_save",{confirmed:true,window});await loadV18Costs();notice("Fascia salvata.");});

let v18ConnectionEpoch=0;
function cancelV18Credential(){
  for(const form of $("v18-connections-list").querySelectorAll("form"))form.reset();
}
function resetV18Connections(){resetV18CalendarSelection();v18ConnectionEpoch++;cancelV18Credential();$("v18-connections-list").replaceChildren();$("v18-connections-status").textContent="";}
const connectionMeta={
  GEMINI_API_KEY:{mark:"G",hint:"Decisioni e telefonate",url:"https://aistudio.google.com/apikey"},
  OPENROUTER_API_KEY:{mark:"O",hint:"Risposte, consigli, memoria, foto, vocali e ricerche",url:"https://openrouter.ai/settings/keys"},
  WACOPILOT_BARK_DEVICE_KEY:{mark:"B",hint:"Notifiche sul tuo iPhone"},
  ICLOUD_CALENDAR:{mark:"C",hint:"Disponibilità e calendari"},
  ICLOUD_CONTACTS:{mark:"R",hint:"Rubrica in sola lettura"},
  GOOGLE_OAUTH:{mark:"G",hint:"Agenda e posta, in sola lettura",url:"https://console.cloud.google.com/auth/clients"}
};
function renderV18Connection(item,ready){
  const meta=connectionMeta[item.name]||{mark:"·",hint:"Servizio esterno"};
  const card=node("article",null,"connection-card");
  const head=node("div",null,"connection-card-head"),badge=node("span",meta.mark,"connection-mark"),identity=node("div");
  identity.append(node("h3",item.label),node("p",meta.hint,"muted"));
  const state=node("span",item.configured?"Collegato":item.source==="disabled"?"Disconnesso":"Da collegare","connection-state"+(item.configured?" connected":""));
  head.append(badge,identity,state);card.append(head);
  const form=node("form",null,"connection-card-form");form.autocomplete="off";
  let account=null;
  if(item.paired){
    const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client ID":"Account iCloud");
    account=node("input");account.type=item.name==="GOOGLE_OAUTH"?"text":"email";account.maxLength=320;account.required=true;account.autocomplete="off";
    label.append(account);form.append(label);
  }
  const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client Secret":item.paired?"Password specifica per l’app":item.name==="WACOPILOT_BARK_DEVICE_KEY"?"Chiave dispositivo":"Chiave API");
  const secret=node("input");secret.type="password";secret.maxLength=4096;secret.required=true;secret.autocomplete="off";secret.spellcheck=false;secret.autocapitalize="off";
  secret.placeholder=item.configured?"Inserisci una nuova chiave":"Incolla la chiave";
  label.append(secret);form.append(label);
  const feedback=node("p","","connection-feedback");feedback.setAttribute("role","status");
  const actions=node("div",null,"connection-card-actions"),save=node("button",item.configured?"Sostituisci":"Collega","primary");
  save.type="submit";save.disabled=!ready;actions.append(save);
  let busy=false;
  async function change(disable){
    if(busy||!ready||!authenticated)return;
    const epoch=generation,local=v18ConnectionEpoch;
    const payload={name:item.name,expected_revision:item.revision,disable,confirmed:true};
    if(!disable){payload.credential=secret.value.trim();if(account)payload.account=account.value.trim();}
    busy=true;save.disabled=true;if(off)off.disabled=true;
    form.reset();feedback.textContent=disable?"Disconnessione…":"Verifica della chiave…";
    try{
      const result=await call("v18_connections_save",payload,50000);
      if(!authenticated||epoch!==generation||local!==v18ConnectionEpoch)return;
      await loadV18Connections();
      notice(disable?"Connessione disattivata.":result.verification?.oauth_consent_required?"Client OAuth salvato. Completa il consenso Google Calendar.":"Connessione salvata.");
    }catch(e){if(authenticated&&epoch===generation&&local===v18ConnectionEpoch){feedback.textContent=e.message;feedback.classList.add("warn");}}
    finally{if("credential" in payload)payload.credential="";if("account" in payload)payload.account="";busy=false;save.disabled=!ready;if(off)off.disabled=!ready;}
  }
  let off=null;
  if(item.configured||item.source==="dashboard"){
    off=node("button","Disconnetti","quiet");off.type="button";off.disabled=!ready;
    off.onclick=()=>{if(window.confirm("Disconnettere "+item.label+" da Bea?"))void change(true)};actions.append(off);
  }
  if(meta.url){const link=node("a","Ottieni chiave");link.href=meta.url;link.target="_blank";link.rel="noopener noreferrer";actions.append(link);}
  form.append(actions,feedback);form.addEventListener("submit",e=>{e.preventDefault();void change(false)});
  if(!ready){secret.disabled=true;if(account)account.disabled=true;}
  card.append(form);return card;
}
async function loadV18Connections(){
 const epoch=generation,local=++v18ConnectionEpoch;cancelV18Credential();
 const root=$("v18-connections-list");root.replaceChildren();
 $("v18-connections-status").textContent="Caricamento delle connessioni…";
 try{
  const data=await call("v18_connections_status");
  if(!authenticated||epoch!==generation||local!==v18ConnectionEpoch)return;
  const items=Array.isArray(data.services)?data.services:[];
  $("v18-connections-status").textContent=data.vault_ready?items.filter(i=>i.configured).length+" di "+items.length+" servizi collegati · archivio cifrato":"Archivio cifrato non disponibile. Le modifiche sono bloccate.";
  root.replaceChildren(...items.map(item=>renderV18Connection(item,data.vault_ready===true)));
  if(!items.length)root.append(node("p","Nessun servizio disponibile.","muted"));
 }catch(e){if(epoch===generation&&local===v18ConnectionEpoch)$("v18-connections-status").textContent=e.message;}
}
$("v18-connections-refresh").onclick=()=>manage($("v18-connections-refresh"),loadV18Connections);

let v18CalendarSelection=null;
function resetV18CalendarSelection(){v18CalendarSelection=null;$("v18-calendar-selection").hidden=true;$("v18-calendar-options").replaceChildren();$("v18-calendar-selection-status").textContent="";}
$("v18-calendar-cancel").onclick=resetV18CalendarSelection;
$("v18-calendar-discover").onclick=()=>manage($("v18-calendar-discover"),async()=>{
 resetV18CalendarSelection();const epoch=generation;const r=await call("v18_calendar_selection_list",{},30000);if(epoch!==generation)return;
 v18CalendarSelection={revision:r.revision,credentialRevision:r.credential_revision};const selected=new Set(r.selected||[]);
 for(const cal of r.calendars||[]){const label=document.createElement("label");label.className="check";const input=document.createElement("input");input.type="checkbox";input.value=cal.alias;input.checked=selected.has(cal.alias);label.append(input,document.createTextNode(" "+(cal.display_name||cal.alias)));$("v18-calendar-options").append(label);}
 $("v18-calendar-selection-status").textContent=r.reconfirmation_required?"Credenziali aggiornate: conferma nuovamente la selezione.":"Seleziona i calendari da usare per la disponibilità.";
 $("v18-calendar-selection").hidden=false;
});
submit("v18-calendar-selection",async()=>{
 const selection=v18CalendarSelection;if(!selection)throw Error("Ricarica i calendari.");
 const aliases=Array.from($("v18-calendar-options").querySelectorAll("input:checked"),e=>e.value);
 if(aliases.length<1||aliases.length>5)throw Error("Seleziona da 1 a 5 calendari.");
 const epoch=generation;await call("v18_calendar_selection_save",{aliases,expected_revision:selection.revision,credential_revision:selection.credentialRevision,confirmed:true},30000);
 if(epoch!==generation)return;resetV18CalendarSelection();await refreshIntegrations();voiceNotice("Selezione salvata. Verifica ora la disponibilità.");
});

let v18AttemptsOffset=0,v18AttemptsEpoch=0;
function resetV18Attempts(){v18AttemptsEpoch++;v18AttemptsOffset=0;$("v18-cost-attempts-list").replaceChildren();$("v18-cost-attempts-panel").open=false;$("v18-cost-attempts-prev").disabled=true;$("v18-cost-attempts-next").disabled=true;}
async function loadV18Attempts(offset=0){
 const epoch=generation,local=++v18AttemptsEpoch;const v=await call("v18_cost_attempts",{offset});if(!authenticated||epoch!==generation||local!==v18AttemptsEpoch)return;
 v18AttemptsOffset=v.offset;$("v18-cost-attempts-prev").disabled=offset===0;$("v18-cost-attempts-next").disabled=!v.has_more;
 const root=$("v18-cost-attempts-list");root.replaceChildren();
 for(const x of v.attempts){const controls=node("div",null,"actions");if(x.manual_reconciliation_allowed)controls.append(action("Riconcilia",async()=>{
  if(!authenticated||epoch!==generation||local!==v18AttemptsEpoch)return;const amount=window.prompt("Costo effettivo della singola richiesta in micro-USD. Nessuna stima.",String(x.charged));if(amount===null)return;
  if(!/^\d+$/.test(amount)||!Number.isSafeInteger(Number(amount)))throw Error("Importo non valido.");const receipt=window.prompt("Identificativo univoco della ricevuta della singola richiesta (non segreti, non fattura aggregata).");if(!receipt)return;
  if(!window.confirm("Confermi la verifica esterna del costo attribuibile a questa richiesta?"))return;
  await call("v18_cost_owner_reconcile",{confirmed:true,id:x.id,actual_micros:Number(amount),expected_charged:x.charged,receipt});await loadV18Attempts(v18AttemptsOffset);await loadV18Costs();
 }));
 root.append(row(x.kind||"Richiesta precedente",[(x.model||"Modello non registrato"),x.id,x.state,x.source||"Fonte non registrata","Riserva "+x.reserved+" · addebito "+x.charged].join(" · "),controls));}
 if(!v.attempts.length)root.append(node("p","Nessun movimento registrato.","muted"));
}
$("v18-cost-attempts-panel").addEventListener("toggle",()=>{if(authenticated&&$("v18-cost-attempts-panel").open)loadV18Attempts(0).catch(e=>notice(e.message));});
$("v18-cost-attempts-refresh").onclick=()=>manage(null,()=>loadV18Attempts(v18AttemptsOffset));
$("v18-cost-attempts-prev").onclick=()=>manage(null,()=>loadV18Attempts(Math.max(0,v18AttemptsOffset-50)));
$("v18-cost-attempts-next").onclick=()=>manage(null,()=>loadV18Attempts(v18AttemptsOffset+50));
let favorites=[];
async function loadFavorites(){const v=await call("favorites");favorites=Array.isArray(v)?v:[]}
const modeDescriptions={normal:"Rispetta tutte le regole per contatto.",manual:"Sospende tutte le risposte automatiche. Le azioni manuali restano disponibili."};
let modeDirty=false;
const ruleLabel=r=>r==="authorized"?"solo autorizzazioni esistenti":r==="selected"?"solo eccezioni selezionate":"sospese";
async function previewMode(){const mode=$("mode-select").value;$("mode-minutes").disabled=mode==="normal";if(modeDescriptions[mode]){$("mode-preview").textContent=modeDescriptions[mode];return}try{const p=await call("global_mode_profile",{mode});if($("mode-select").value===mode)$("mode-preview").textContent="Messaggi: "+ruleLabel(p.messages)+" · chiamate: "+ruleLabel(p.calls)}catch(e){if($("mode-select").value===mode)$("mode-preview").textContent=e.message}}
function renderMode(m){$("mode-status").textContent=m.until?m.mode+" attiva fino alle "+fmt(m.until):"Modalità normale";if(!modeDirty&&$("mode-select").value!==m.mode){$("mode-select").value=m.mode;previewMode()}}
$("mode-select").onchange=()=>{modeDirty=true;previewMode()};$("mode-minutes").oninput=()=>{modeDirty=true};
submit("mode-form",async()=>{const r=await call("global_mode_save",{mode:$("mode-select").value,minutes:Number($("mode-minutes").value)});modeDirty=false;renderMode(r);await previewMode();notice("Modalità aggiornata.")});
function profileChecks(root,selected){const list=[...new Map([...favorites,...selected.map(jid=>({jid,name:"Contatto •"+jid.split("@")[0].slice(-4)}))].map(x=>[x.jid,x])).values()];root.replaceChildren(...list.map(c=>{const l=node("label",null,"check"),i=node("input");i.type="checkbox";i.value=c.jid;i.checked=selected.includes(c.jid);l.append(i,node("span",c.name));return l}));}
async function loadModeProfile(){const mode=$("profile-mode").value,p=await call("global_mode_profile",{mode});if($("profile-mode").value!==mode)return;$("profile-messages").value=p.messages;$("profile-calls").value=p.calls;profileChecks($("profile-message-list"),p.message_jids||[]);profileChecks($("profile-call-list"),p.call_jids||[]);$("profile-confirm").checked=false}
$("profile-mode").onchange=()=>manage(null,loadModeProfile);
$("mode-profile-form").parentElement.addEventListener("toggle",e=>{if(e.currentTarget.open)loadModeProfile().catch(x=>notice(x.message))});
submit("mode-profile-form",async()=>{if(!$("profile-confirm").checked)throw Error("Conferma le restrizioni.");const get=id=>[...$(id).querySelectorAll('input:checked')].map(e=>e.value);await call("global_mode_profile_save",{mode:$("profile-mode").value,messages:$("profile-messages").value,calls:$("profile-calls").value,message_jids:get("profile-message-list"),call_jids:get("profile-call-list"),confirmed_by_user:true});$("profile-confirm").checked=false;await previewMode();notice("Profilo modalità salvato.")});
$("brain-engine").onchange=e=>manage(e.target,async()=>{const v=await call("brain_configure",{confirmed_by_user:true,engine:e.target.value});e.target.value=v.engine;notice(v.engine==="single"?"Bea usa il nuovo cervello.":"Bea usa il cervello attuale.")});
async function loadBrain(){const v=await call("brain");$("brain-engine").value=v.engine}

const SETTING_AREAS=["bea","voice","links","security","advanced"];
let selectedSetting="bea";
async function showSettingsArea(area){
  const next=SETTING_AREAS.includes(area)?area:selectedSetting;
  selectedSetting=next;
  for(const name of SETTING_AREAS){
    const active=name===next;
    $("setting-"+name).hidden=!active;
    $("settings-"+name+"-open").classList.toggle("active",active);
    $("settings-"+name+"-open").setAttribute("aria-pressed",String(active));
  }
  if(next!=="links"){clearQr();cancelV18Credential();}
  if(next==="links")await loadV18Connections();
  if(next==="advanced")await loadModelSettings();
  if(next==="bea"||next==="advanced")await refreshToday();
  if(next==="security")await loadAccountSettings();
  if(next==="voice"||next==="links"){await refreshVoice(true);if(next==="links")await refreshPair()}
}
for(const name of SETTING_AREAS)$("settings-"+name+"-open").onclick=()=>manage($("settings-"+name+"-open"),()=>showSettingsArea(name));
$("nav-settings").onclick=()=>{showPage("settings",selectedSetting)};
$("voice-settings-shortcut").onclick=()=>{showPage("settings","voice")};
$("voice-model-settings").onclick=()=>{showPage("settings","advanced")};

$("probe").onclick=()=>manage($("probe"),async()=>{const r=await call("probe");await refresh();notice(r.ok?"Il modello ha risposto.":r.error||"Verifica già in corso.");});
$("backup").onclick=()=>manage($("backup"),async()=>{const r=await call("backup",{},90000);await refresh();notice(r.ok?"Backup verificato: "+r.databases+" database.":r.error||"Backup già in corso.");});

$("v20-operations-refresh").onclick=()=>manage($("v20-operations-refresh"),async()=>{
 const epoch=generation;const v=await call("v20_operational_history",{});if(!authenticated||epoch!==generation)return;
 const box=$("v20-operations-list");box.replaceChildren();
 const rows=v.events||[];box.append(node("p",rows.length+" eventi persistiti · "+(v.crash_tail_not_guaranteed?"Gli ultimi eventi prima di un arresto potrebbero non essere persistiti.":""),"muted"));
 for(const e of rows)box.append(row(e.component+" / "+e.event+" · "+e.code,new Date(e.at).toLocaleString("it-IT")+" · "+e.level+" · "+e.elapsed_ms+" ms · "+e.count));
});
async function openTranscript(id){showPage("voice");await refreshVoice(false);selectLive(id)}
$("nav-search").onclick=()=>{showPage("search");$("universal-query").focus()};
$("open-memory").onclick=()=>manage($("open-memory"),async()=>{memoryGroup=null;memoryPage=0;showPage("memory");await loadMemory()});
$("memory-back").onclick=()=>{showPage("people")};
document.addEventListener("keydown",e=>{if(authenticated&&(e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==="k"){e.preventDefault();showPage("search");$("universal-query").focus()}});
submit("universal-form",async()=>{
 const q=$("universal-query").value.trim();const d=await call("universal_search",{query:q});
 const root=$("universal-results");root.replaceChildren();
 const section=(title,rows)=>{root.append(node("h3",title));if(!rows.length)root.append(node("p","Nessun risultato.","muted"));else root.append(...rows)};
 section("Contatti",(d.contacts||[]).map(c=>row(c.name,contactMatchLabel(c),action("Apri",()=>openPerson({...c,jid:c.preferred_chat_jid||c.jid})))));
 section("Messaggi",(d.messages||[]).map(m=>row(m.content||"Allegato",m.timestamp||"",action("Apri chat",()=>openPerson({jid:m.chat_jid,name:m.chat_jid})))));
 section("Trascrizioni",(d.transcripts||[]).map(t=>row(t.text,fmt(t.at_ms/1000),action("Apri telefonata",()=>openTranscript(t.call_id)))));
 section("Memorie",(d.memory||[]).map(m=>row(m.data?.text||"",m.data?.confirmed_by_user?"Confermata":"Da rivedere")));
 const media=d.media?.items||d.media?.results||d.media?.media||[];section("Allegati",Array.isArray(media)?media.map(m=>row(m.filename||m.caption||m.media_type||"Allegato",m.timestamp||"")):[]);
});
let memoryPage=0;
let memoryRequest=0;
let memoryGroup=null;
let memoryGroupPage=0;
function resetKnowledge(){memoryRequest++;memoryPage=0;memoryGroup=null;memoryGroupPage=0;for(const id of ["memory-review-list","universal-results"])$(id).replaceChildren();for(const id of ["memory-query","memory-new-text","universal-query"])$(id).value="";$("memory-group-title").textContent="Per contatto";$("memory-coverage").textContent="";$("memory-group-back").hidden=true;}
$("memory-group-back").onclick=()=>manage($("memory-group-back"),async()=>{memoryGroup=null;memoryPage=memoryGroupPage;await loadMemory()});
$("memory-prev").onclick=()=>manage($("memory-prev"),async()=>{memoryPage=Math.max(0,memoryPage-1);await loadMemory()});
$("memory-next").onclick=()=>manage($("memory-next"),async()=>{memoryPage++;await loadMemory()});
submit("memory-filter",async()=>{memoryPage=0;memoryGroup=null;await loadMemory()});
$("memory-state").onchange=()=>{memoryPage=0;loadMemory().catch(e=>notice(e.message))};
async function loadMemory(){
 const seq=++memoryRequest;
 const params={query:$("memory-query").value.trim(),filter:$("memory-state").value,page:memoryPage};
 const d=memoryGroup===null?await call("memory_review_groups",params):await call("memory_review_list",{...params,group_key:memoryGroup.key});
 if(seq!==memoryRequest)return;
 const root=$("memory-review-list");root.replaceChildren();
 root.classList.toggle("memory-card-grid",memoryGroup===null);
 $("memory-group-back").hidden=memoryGroup===null;
 $("memory-group-title").textContent=memoryGroup===null?"Per contatto":memoryGroup.name;
 const status=d.status||{},acq=d.acquisition||{},coverage=acq.coverage||{};
 const totals=[];
 if(Number.isFinite(status.pending_review))totals.push(status.pending_review+" da confermare");
 if(Number.isFinite(status.confirmed_active_before_validity_filter))totals.push(status.confirmed_active_before_validity_filter+" confermate");
 if(Number.isFinite(coverage.chats_processed))totals.push(coverage.chats_processed+" chat analizzate");
 if(Number.isFinite(coverage.chats_with_unprocessed_eligible_text))totals.push(coverage.chats_with_unprocessed_eligible_text+" con messaggi ancora da analizzare");
 if(acq.state==="daily_budget")totals.push("Limite giornaliero raggiunto");
 if(acq.state==="disabled_or_paused")totals.push("Acquisizione sospesa");
 $("memory-coverage").textContent=totals.join(" · ");
 $("memory-prev").disabled=memoryPage===0;
 $("memory-next").disabled=d.has_more!==true;
 if(memoryGroup===null){
   for(const g of d.groups||[]){
     const card=node("button",null,"memory-contact-card");card.type="button";
     const avatar=node("span",g.key===""?"O":(g.name||"C").slice(0,2).toUpperCase(),"memory-avatar");avatar.setAttribute("aria-hidden","true");
     const body=node("span",null,"memory-card-copy");body.append(node("strong",g.name),node("small",g.key===""?"Memorie su di te":g.key.endsWith("@g.us")?"Gruppo":g.key),node("span",g.pending+" da confermare · "+g.confirmed+" confermate","memory-counts"),node("small","Aggiornata "+fmt(g.updated_ms/1000)));
     card.append(avatar,body);card.onclick=()=>manage(card,async()=>{const previous=memoryPage;memoryGroup=g;memoryGroupPage=previous;memoryPage=0;try{await loadMemory()}catch(e){memoryGroup=null;memoryPage=previous;throw e}});root.append(card);
   }
   if(!root.children.length)root.append(node("p","Nessun contatto in questa vista.","muted"));return;
 }
 for(const r of d.records||[]){
   const info=r.data||{},el=node("div",null,"voice-record"),direct=/^(?:[0-9]+@(lid|s\.whatsapp\.net)|[0-9]+(?:-[0-9]+)*@g\.us)$/.test(r.chat_jid||"");
   const groupChat=(r.chat_jid||"").endsWith("@g.us"),canUse=direct&&(!groupChat||r.group_memory_use_permitted===true);
   const contact=r.contact_name||state?.contacts?.find(c=>c.jid===r.chat_jid)?.name||(direct?"Contatto "+r.chat_jid:"Memoria personale");
   const title=node("textarea");title.value=info.text||"";title.maxLength=8000;title.rows=3;title.setAttribute("aria-label","Testo della memoria");
   const subject=info.subject==="owner"?"Owner":info.subject==="shared"?"Owner e "+contact:info.subject==="contact"||info.subject==="group"?contact:contact;
   el.append(node("strong",subject),node("small",r.chat_jid?"Chat: "+contact:"Memoria personale"),node("p",info.status==="retracted"?"Ritirata":info.confirmed_by_user?(info.owner_global?"Confermata · tutte le chat autorizzate":info.shareable?"Confermata · solo chat di origine":"Confermata · privata"):"Da confermare"),title);
   if(groupChat&&!canUse)el.append(node("p","Uso automatico disabilitato: puoi confermare privatamente o abilitare la memoria nelle impostazioni del gruppo.","muted"));
   if(r.possible_duplicate===true)el.append(node("p","Possibile duplicato nella stessa chat. Nessuna unione automatica.","muted"));
   if(info.why_useful)el.append(node("p",info.why_useful,"muted"));
   const sources=Array.isArray(info.sources)?info.sources:[];
   if(sources.length){for(const source of sources.slice(0,5))el.append(node("small",(source.speaker==="owner"?"Owner":source.speaker?.startsWith("participant_")?"Partecipante "+source.speaker.slice(12):contact)+" · "+(source.timestamp_ms?fmt(source.timestamp_ms/1000):"")+" · «"+(source.excerpt||"messaggio "+source.message_id)+"»"))}
   else if(info.source_message_id)el.append(node("small","Fonte: messaggio "+info.source_message_id));
   const buttons=node("div",null,"actions");
   const review=async(decision,confirmed=false)=>{await call("memory_review_save",{kind:r.kind,record_id:r.record_id,decision,confirmed,text:title.value,expected_updated_ms:r.updated_ms,expected_data:info});await loadMemory()};
   if(info.status==="active"&&!info.confirmed_by_user){
     buttons.append(action("Conferma privata",()=>review("confirm")));
     if(canUse)buttons.append(action("Conferma e usa in chat",async()=>{
       if(title.value!==info.text)throw Error("Salva prima la correzione.");
       if(window.confirm("Confermi la memoria e autorizzi Bea a usarla soltanto in questa chat?"))await review("confirm_use",true);
     }));
   }
   if(info.status==="active"){
     buttons.append(action("Salva correzione",()=>review("save")),action("Ritira",()=>review("retract")));
   }
   if(info.confirmed_by_user&&info.status==="active"){
     const setScope=async(scope,question)=>{
       if(title.value!==info.text)throw Error("Salva prima la correzione.");
       if(!window.confirm(question))return;
       await call("memory_scope",{kind:r.kind,record_id:r.record_id,expected_data:info,confirmed:true,scope});await loadMemory();
     };
     if(info.shareable)buttons.append(action("Mantieni privata",()=>setScope("private","Revocare l’uso automatico di questa memoria in tutte le chat?")));
     if(canUse&&(!info.shareable||info.owner_global))buttons.append(action("Solo questa chat",()=>setScope("chat","Consentire l’uso soltanto nella chat di origine?")));
     if(!groupChat&&r.kind==="memory"&&info.subject==="owner"&&!info.owner_global)buttons.append(action("Tutte le chat",()=>setScope("global","Autorizzi Bea a usare questo fatto personale anche con altri contatti e nei gruppi abilitati? Non scegliere questa opzione per informazioni riservate o relative a terzi.")));
   }
   el.append(buttons);root.append(el);
 }
 if(!root.children.length)root.append(node("p",memoryPage?"Nessun risultato in questa pagina.":"Nessuna memoria in questa vista.","muted"));
}
submit("memory-new",async()=>{await call("memory_review_save",{kind:"memory",decision:"save",text:$("memory-new-text").value});$("memory-new-text").value="";await loadMemory()});
let editingProposal=null;
async function executeProposal(p,root){
  editingProposal=p.action_id;
  root.replaceChildren(node("p","Controlla i dati proposti da Bea. Solo la conferma finale esegue l’azione.","muted"),action("Annulla modifica",async()=>{editingProposal=null;await refreshToday()}));
  const type=p.proposal?.kind;const args={call_id:p.call_id,action_id:p.action_id,confirmed:true};
  const field=(label,kind="text")=>{const el=node("input");el.type=kind;el.setAttribute("aria-label",label);el.placeholder=label;root.append(node("label",label),el);return el};
  if(type==="message"){
    const q=field("Cerca destinatario");q.value=p.proposal?.details?.recipient_hint||"";const choices=node("div");let recipient=null;
    root.append(action("Cerca",async()=>{recipient=null;const d=await call("contacts",{query:q.value.trim()});choices.replaceChildren(...(d.matches||[]).filter(c=>c.identity_verified&&/^[0-9]+@(s\.whatsapp\.net|lid)$/.test(c.chat_jid||c.jid)).map(c=>action(c.name+" · "+c.jid.split("@")[0].slice(-4),()=>{recipient=c.chat_jid||c.jid;choices.replaceChildren(node("p","Destinatario: "+c.name))})));}),choices);
    const message=node("textarea");message.maxLength=5000;message.rows=4;message.value=p.proposal?.details?.message||"";message.setAttribute("aria-label","Testo esatto da inviare");root.append(node("label","Testo esatto da inviare"),message);
    root.append(action("Conferma e invia",async()=>{if(!recipient||!message.value.trim())throw Error("Seleziona il destinatario e scrivi il messaggio.");const d=await call("today_proposal_execute",{...args,recipient,message:message.value.trim()},45000);notice(d.provider_accepted?"Invio accettato da WhatsApp.":"Esito non confermato. Non riprovare automaticamente.");editingProposal=null;await refreshToday()}));
  }else if(type==="calendar"){
    const d=await call("proposal_meetings");if(!d.calendar?.writes||!d.calendar?.live_verified){root.append(node("p","Calendario non abilitato o disponibilità non ancora verificata.","muted"));return}
    const title=field("Titolo");title.value=p.proposal?.details?.title||"";const start=field("Inizio","datetime-local");const end=field("Fine","datetime-local");const localInput=v=>{if(!v)return "";const t=new Date(v);return Number.isNaN(t.getTime())?"":new Date(t.getTime()-t.getTimezoneOffset()*60000).toISOString().slice(0,16)};start.value=localInput(p.proposal?.details?.start);end.value=localInput(p.proposal?.details?.end);const select=node("select");select.setAttribute("aria-label","Calendario");for(const id of d.calendar.calendar_ids||[]){const o=node("option",id);o.value=id;select.append(o)}root.append(select);
    root.append(action("Conferma appuntamento",async()=>{if(!title.value.trim()||!start.value||!end.value||!select.value)throw Error("Compila i dati dell’appuntamento.");const a=new Date(start.value),b=new Date(end.value);if(!(b>a))throw Error("Intervallo non valido.");const r=await call("today_proposal_execute",{...args,meeting:{title:title.value.trim(),start:a.toISOString(),end:b.toISOString()},calendar_alias:select.value},60000);notice(r.provider_accepted?"Appuntamento accettato da iCloud.":"Esito non verificato. Controlla prima di riprovare.");editingProposal=null;await refreshToday()}));
  }else if(type==="follow_up"){
    const title=field("Titolo del promemoria");title.value=p.proposal?.details?.title||p.proposal?.summary||"";
    const due=field("Scadenza (facoltativa)","datetime-local"),remind=field("Promemoria (facoltativo)","datetime-local");
    const stamp=e=>e.value?new Date(e.value).toISOString():null;
    root.append(action("Conferma impegno locale",async()=>{if(!title.value.trim())throw Error("Inserisci un titolo.");const r=await call("today_proposal_execute",{...args,title:title.value.trim(),due_at:stamp(due),remind_at:stamp(remind)});notice(r.local_work_created?"Impegno salvato. Nessun messaggio inviato.":"Proposta già risolta.");editingProposal=null;await refreshToday()}));
  }else root.append(node("p","Questo promemoria richiede una decisione manuale.","muted"));
}
let editingWork=null,organizerDirty=false;
const workLocal=v=>{if(!v)return "";const t=new Date(v);return Number.isNaN(t.getTime())?"":new Date(t.getTime()-t.getTimezoneOffset()*60000).toISOString().slice(0,16)};
function resetWorkEditor(){editingWork=null;for(const id of ["work-title","work-due","work-remind"])$(id).value="";$("work-editor").open=false}
function editWork(w){editingWork=w.record_id;$("work-title").value=w.data?.title||"";$("work-due").value=workLocal(w.data?.due_at);$("work-remind").value=workLocal(w.data?.remind_at);$("work-editor").open=true;$("work-title").focus()}
function organizerSettings(v){if(organizerDirty)return;const s=v?.settings||{};$("organizer-reminders").checked=s.reminders_enabled===true;$("organizer-hour").value=s.digest_hour??"";$("organizer-zone").value=s.timezone||"Europe/Rome"}
$("work-cancel").onclick=resetWorkEditor;
submit("work-form",async()=>{const title=$("work-title").value.trim();if(!title)throw Error("Inserisci un titolo.");const stamp=id=>$(id).value?new Date($(id).value).toISOString():null;const args={changes:{title,due_at:stamp("work-due"),remind_at:stamp("work-remind")}};if(editingWork)args.record_id=editingWork;await call("organizer_work_save",args);resetWorkEditor();notice("Impegno salvato.");await refreshToday()});
for(const id of ["organizer-reminders","organizer-hour","organizer-zone"])$(id).addEventListener("input",()=>{organizerDirty=true});
submit("organizer-form",async()=>{const h=$("organizer-hour").value;const d=await call("organizer_configure",{settings:{confirmed_by_user:true,reminders_enabled:$("organizer-reminders").checked,digest_hour:h===""?null:Number(h),timezone:$("organizer-zone").value}});organizerDirty=false;organizerSettings(d);notice("Preferenze promemoria salvate.");await refreshToday()});
function guardianSummary(g){
  if(!g||g.state==="unavailable")return "Stato non disponibile";
  if(g.state==="checking")return "Controllo iniziale in corso";
  const names={runtime:"WhatsApp e Bea",style_training:"Apprendimento stile",backup_local:"Backup locale",backup_external:"Backup esterno",semantic_index:"Memoria semantica",calendar_availability:"Calendario iCloud",system1_metrics:"Motore decisionale",adaptive_feedback:"Apprendimento decisioni"};
  const labels={autopilot_queue_expired:"Messaggi scaduti",autopilot_job_errors:"Errori automazione",autopilot_jobs_dropped:"Attività perse",autopilot_local_finalization_pending:"Finalizzazione locale",provider_circuit_degraded:"Provider AI",whatsapp_disconnected:"WhatsApp offline",client_stopped:"Client arrestato",autopilot_worker_unavailable:"Autopilot non disponibile",live_gate_not_ready:"Ricezione in attesa",queue_read_failed:"Coda non leggibile",resource_pressure:"Risorse insufficienti"};
  const r=g.runtime||{},p=r.provider_probe||{};
  const faults=Object.entries(g.workers||{}).filter(([,w])=>w.consecutive_failures>0||["degraded","stalled","heartbeat_overdue","retry_budget_exhausted"].includes(w.state)).map(([k])=>names[k]||k);
  for(const key of (Array.isArray(r.faults)?r.faults:[]))faults.push(labels[key]||"Anomalia operativa");
  const mode=g.mode==="bounded_local_recovery"?(p.enabled===true?"Recupero autonomo attivo":"Recupero locale attivo"):"Solo monitoraggio";
  const details=[];
  if(g.state==="needs_attention"||faults.length)details.push(faults.length?[...new Set(faults)].join(", ")+" da controllare":"Anomalia rilevata");
  else if(r.functional_sample_complete===false)details.push("Verifica funzionale incompleta");
  else details.push("nessun guasto rilevato nei controlli coperti");
  if((r.queue?.chats_near_deadline||0)>0)details.push(r.queue.chats_near_deadline+" chat a rischio di scadenza");
  if(p.verified===true)details.push("Ripristino provider verificato");
  else if(p.attempted===true)details.push("Tentativo provider non verificato");
  else if(p.reason==="persistent_probe_budget")details.push("Recupero provider in attesa del limite di sicurezza");
  return mode+" · "+details.join(" · ");
}
function adaptiveSummary(s,f){
  if(!f||f.state!=="evaluated")return "Valutazione decisionale in attesa";
  return (f.samples||0)+" esiti valutati · "+(f.accuracy==null?"accuratezza non misurata":(100*f.accuracy).toFixed(1)+"% accuracy")+" · nessuna modifica automatica delle regole";
}
const decisionFeedbackLabels={correct:"Corretta",should_reply:"Doveva rispondere",should_skip:"Doveva tacere",should_review:"Doveva chiedermi"};
function decisionFeedbackRow(r){
  const el=row(r.state==="accepted"?"Invio accettato da WhatsApp":r.state==="draft_ready"?"Bozza pronta":label(r.state),[state?.contacts?.find(c=>c.jid===r.jid)?.name||"Conversazione",fmt(r.at),decisionReason(r.reason),r.feedback?"Valutazione: "+(decisionFeedbackLabels[r.feedback]||"Registrata"):""].filter(Boolean).join(" · "),action("Apri",()=>openPerson({jid:r.jid,name:state?.contacts?.find(c=>c.jid===r.jid)?.name||"Conversazione"})));
  if(r.reviewable||r.feedback){
    const panel=node("div",null,"actions");panel.hidden=true;
    const save=async value=>{await call("decision_feedback_save",{jid:r.jid,mid:r.mid,event_updated_ms:r.event_updated_ms,label:value});await refreshToday()};
    if(r.reviewable)for(const [value,name] of Object.entries(decisionFeedbackLabels))panel.append(action(name,()=>save(value)));
    if(r.feedback)panel.append(action("Rimuovi valutazione",()=>save("remove")));
    el.append(action("Valuta",async()=>{panel.hidden=!panel.hidden}),panel);
  }
  return el;
}
// A chat that waits for the owner, with Bea's reply when there is one.
function waitingRow(x){
  const el=node("article",null,"waiting"),head=node("div",null,"section-head"),field=node("div"),controls=node("div",null,"actions");
  head.append(node("strong",x.name||"Conversazione"),node("small",x.at?fmt(x.at):""));
  const editor=text=>{
    const box=node("textarea");box.value=text;box.rows=Math.min(6,Math.max(2,Math.ceil(text.length/60)));box.maxLength=5000;box.setAttribute("aria-label","Risposta per "+(x.name||"questa chat"));box.oninput=()=>{box.dataset.touched="1"};
    field.replaceChildren(box);
    send.hidden=false;prepare.hidden=true;return box;
  };
  const send=action("Manda",async()=>{
    const text=field.querySelector("textarea").value.trim();if(!text)throw Error("Scrivi la risposta.");
    const r=await call("reply_send",{jid:x.jid,mid:x.mid,text,confirmed:true},45000);
    el.remove();notice(r.accepted?"Inviato a "+(x.name||"questa chat")+".":"Non so se è partito, quindi non lo rimando. Controlla la chat.");await refreshToday();
  });
  send.className="primary";send.hidden=true;
  const prepare=action("Prepara una risposta",async()=>{const r=await call("recovery_draft",{jid:x.jid,mid:x.mid},90000);if(!r.draft)throw Error("Qui serve una tua decisione: scrivi tu la risposta.");editor(r.draft).dataset.touched="1"});
  controls.append(send,prepare,action("Apri",()=>openPerson({jid:x.jid,name:x.name})),action("Non serve",async()=>{await call("waiting_skip",{jid:x.jid,mid:x.mid});el.remove();await refreshToday()}));
  el.append(head,node("p",x.incoming||"Allegato"),field,controls);
  if(x.reply)editor(x.reply);
  return el;
}
const LOOP_KIND={unanswered:"Aspetta una tua risposta",silent:"Non ti ha risposto",owed:"Ti deve qualcosa",promise:"Hai detto che lo farai",due:"In scadenza",late:"Scaduto",reminder:"Promemoria",mail:"Email da leggere"};
function loopRow(x){
  const controls=node("div",null,"actions");
  controls.append(action("Fatto",async()=>{await call("open_loop_done",{key:x.key});await refreshToday()}),action("Lascia perdere",async()=>{await call("open_loop_dismiss",{key:x.key});await refreshToday()}));
  if(x.chat_jid)controls.append(action("Apri",()=>openPerson({jid:x.chat_jid,name:x.person})));
  return row([x.person,x.title].filter(Boolean).join(": "),(LOOP_KIND[x.kind]||"Aperto")+(x.at?" · "+fmt(new Date(x.at)/1000):"")+(x.state==="told"?" · Bea te ne ha parlato":""),controls);
}
function workRow(w){
  const at=v=>fmt(new Date(v)/1000),d=w.data||{},buttons=node("div",null,"actions");
  const update=async state=>{await call("organizer_work_save",{record_id:w.record_id,changes:{state}});if(editingWork===w.record_id)resetWorkEditor();await refreshToday()};
  if(d.state==="proposed")buttons.append(action("Conferma",()=>update("open")),action("Rifiuta",()=>update("skip")));
  else buttons.append(action("Fatto",()=>update("done")));
  buttons.append(action("Modifica",()=>editWork(w)));
  return row(d.title||"Impegno",[{waiting:"In attesa",snoozed:"Rinviato",proposed:"Da confermare"}[d.state],d.due_at&&"Entro "+at(d.due_at),d.remind_at&&"Promemoria "+at(d.remind_at)].filter(Boolean).join(" · "),buttons);
}
function proposalRow(p){
  const el=row(p.proposal?.summary||"Proposta da esaminare",p.state==="approved"?"Approvata, non eseguita":p.state==="unknown"?"Esito da verificare, non ripetere":"In attesa");
  if(p.proposal?.evidence)el.append(node("small",p.proposal.evidence));
  if(p.state==="pending"||p.state==="approved"){const detail=node("div");el.append(action("Controlla e conferma",()=>executeProposal(p,detail)),detail);if(p.state==="pending")el.append(action("Rifiuta",async()=>{await call("today_proposal_review",{call_id:p.call_id,action_id:p.action_id,decision:"rejected"});await refreshToday()}));}
  return el;
}
let todayBusy=false;
const todayVisible=()=>!$("today-page").hidden||(!$("settings-page").hidden&&["bea","advanced"].some(n=>!$("setting-"+n).hidden));
async function refreshToday(){
  if(todayBusy||!authenticated||!todayVisible())return;todayBusy=true;
  const epoch=generation;
  try{
    const [d,open]=await Promise.all([voiceCall("today"),call("open_loops").catch(()=>null)]);
    if(epoch!==generation||!authenticated||!todayVisible())return;
    const health=d.autopilot_health;
    $("today-health").textContent=[!d.connected?"WhatsApp non è connesso":d.paused?"Bea è in pausa":"Bea è attiva",health?health.accepted+" messaggi inviati nelle ultime 24 ore":"",health?.technical_failures?health.technical_failures+" errori tecnici":""].filter(Boolean).join(" · ");
    await Promise.allSettled([loadFavorites(),call("global_mode").then(renderMode),loadBrain()]);
    if(epoch!==generation||!authenticated)return;
    const fill=(id,rows,empty)=>$(id).replaceChildren(...(rows.length||!empty?rows:[node("p",empty,"muted")]));
    const chat=x=>{const c=x.chat||{};return {jid:c.jid,mid:c.last_message_id,name:c.name,incoming:c.last_message,at:c.last_message_time?Date.parse(c.last_message_time)/1000:0}};
    const ready=d.ready||[],known=new Set(ready.map(x=>x.jid)),waiting=[...ready,...(d.attention?.reply||[]).map(chat).filter(x=>!known.has(x.jid))];
    const shown=new Set(waiting.map(x=>x.jid));
    $("waiting-count").textContent=String(waiting.length);$("waiting-count").hidden=!waiting.length;
    // Never throw away a reply the owner is editing.
    if(!$("today-waiting").querySelector("textarea[data-touched]"))fill("today-waiting",waiting.map(waitingRow),"Nessuno aspetta una tua risposta.");
    const review=(d.attention?.review||[]).map(chat).filter(x=>!shown.has(x.jid));
    $("home-review").hidden=!review.length;fill("today-review",review.map(x=>row(x.name||"Conversazione",x.incoming||"Allegato",action("Apri",()=>openPerson(x)))));
    organizerSettings(d.organizer);
    const loops=(open?.loops||[]).filter(x=>x.state!=="dismissed"&&!(x.kind==="unanswered"&&shown.has(x.chat_jid))),inLoops=new Set(loops.map(x=>x.work_id));
    fill("open-loop-list",loops.map(loopRow));
    const work=(d.work||[]).filter(w=>!inLoops.has(w.record_id));
    fill("today-work",work.map(workRow),loops.length?"":open?"Niente in sospeso.":"Elenco non disponibile. Riprova tra poco.");
    renderActualReplies((d.actual_auto_replies?.items||[]).slice(0,5));
    fill("today-decisions",(d.recent_decisions||[]).map(decisionFeedbackRow),"Nessuna decisione registrata.");
    fill("today-call-list",(d.calls||[]).map(c=>row(callerName(c),voiceLabels[c.state]||c.state,action("Apri",()=>openTranscript(c.id)))),"Nessuna telefonata oggi.");
    const proposals=d.pending?.actions||[];
    if(!editingProposal){$("proposals-panel").hidden=!proposals.length;fill("today-proposals",proposals.map(proposalRow))}
    const meter=d.provider_usage?.provider_meter?.by_model_kind,sum=k=>meter.reduce((a,v)=>a+v[k],0).toLocaleString("it-IT");
    fill("today-integrations",[row("Guardian",guardianSummary(d.guardian)),row("Uso dell’AI",meter?`${sum("requests")} richieste · ${sum("input_tokens")} token letti · ${meter.reduce((a,v)=>a+v.output_tokens+v.thinking_tokens,0).toLocaleString("it-IT")} scritti · non è una fattura`:"Dati non disponibili"),row("Decisioni, ultimi 30 giorni",d.decision_usage?`${d.decision_usage.requests} richieste · ${Number(d.decision_usage.estimated_usd||0).toFixed(3)} USD stimati`:"Dati non disponibili"),row("Valutazioni",adaptiveSummary(d.system1,d.adaptive_feedback))]);
  }finally{todayBusy=false}
}
function renderActualReplies(items){
  const rows=items.map(r=>{
    const name=r.name||"Contatto WhatsApp";
    const title=r.kind==="sticker"?"Sticker":r.kind==="reaction"?"Reazione":"Risposta";
    const el=row(name+" · "+title,[fmt(r.at),r.delivery_verified?"Consegna verificata":"Invio accettato · consegna non verificata",r.model||"Modello non registrato"].join(" · "),action("Apri chat",()=>openPerson({jid:r.jid,name})));
    if(r.reply)el.append(node("p",r.kind==="sticker"?"Sticker inviato":r.reply));return el;
  });
  $("today-real-replies").replaceChildren(...(rows.length?rows:[node("p","Nessuna risposta automatica accettata da WhatsApp registrata.","muted")]));
}
$("today-more-replies").onclick=()=>manage($("today-more-replies"),async()=>{const d=await call("actual_auto_replies");renderActualReplies(d.items||[])});

$("nav-today").onclick=()=>manage($("nav-today"),async()=>{showPage("today");await refreshToday()});
$("nav-people").onclick=()=>{showPage("people");$("chat-back").click?.();refresh().catch(e=>notice(e.message))};
$("home-call").onclick=()=>manage($("home-call"),async()=>{showPage("voice");await refreshVoice(true);$("voice-recipient").focus()});
$("today-calls").onclick=()=>manage($("today-calls"),async()=>{showPage("voice");await refreshVoice(true)});
for(const id of ["voice-back","search-back"])$(id).onclick=()=>manage($(id),async()=>{showPage("today");await refreshToday()});
let eventStream=null,eventHealthy=false,eventTimer=0,eventTopics=new Set();
function stopEvents(){if(eventStream)eventStream.close();eventStream=null;eventHealthy=false;clearTimeout(eventTimer);eventTimer=0;eventTopics.clear()}
function startEvents(){
  if(!authenticated||document.hidden||eventStream||typeof EventSource==="undefined")return;
  const stream=new EventSource("/api/events?origin="+encodeURIComponent(window.location.origin));
  eventStream=stream;stream.onopen=()=>{if(eventStream===stream)eventHealthy=true};
  stream.onerror=()=>{if(eventStream===stream)eventHealthy=false};
  stream.addEventListener("invalidate",e=>{
    if(eventStream!==stream||!authenticated)return;eventHealthy=true;eventTopics.add(e.data);
    if(eventTimer)return;
    eventTimer=setTimeout(()=>{eventTimer=0;const topics=new Set(eventTopics);eventTopics.clear();
      if(!authenticated||document.hidden)return;
      if(topics.has("incoming")||topics.has("snapshot")||topics.has("connection"))refreshIncoming().catch(()=>{});
      if(topics.has("calls")||topics.has("incoming")||topics.has("snapshot"))refreshLive().catch(()=>{});
      if([...topics].some(t=>t!=="calls"&&t!=="incoming")){refresh().catch(()=>{});refreshToday().catch(()=>{});}
    },300);
  });
}
setInterval(()=>{
  if(!authenticated||$("app").hidden||document.hidden)return;
  startEvents();
  if(!eventHealthy)refreshIncoming().catch(()=>{});
  if(!voiceContextVisible())return;
  if(!$("voice-page").hidden&&!eventHealthy){refreshLive().catch(e=>{$("voice-live-sync").textContent="Aggiornamento non disponibile · "+e.message});}
  if(connectionSettingsVisible()&&Date.now()-lastPairRefresh>4000){lastPairRefresh=Date.now();refreshPair().catch(e=>voiceNotice(e.message));}
},1200);

async function openNotificationRoute(){if(!authenticated)return;const route=window.location.hash.slice(1);if(route==="voice"){showPage("voice");await refreshVoice(true)}else if(route==="memory"){showPage("memory");await loadMemory()}else if(route==="native-notices"){showPage("today");await refreshToday();$("native-notices").open=true}else{showPage("today");await refreshToday()}}
window.addEventListener("hashchange",()=>{if(authenticated)openNotificationRoute().catch(e=>notice(e.message))});
let passwordConfigured=null,setupSession=false;
let enrollmentCode=/^#setup=([A-Za-z0-9_-]{43})$/.exec(window.location.hash)?.[1]||"";
// A one-time reset link opens the form where only the new password is missing.
let resetCode=/^#reset=([A-Za-z0-9_-]{43})$/.exec(window.location.hash)?.[1]||"";
if(enrollmentCode||resetCode)history.replaceState(null,"",window.location.pathname+window.location.search);
function renderLoginMode(configured,session=false,passkeyCount=0,passkeysEnabled=false,mail=false){
  $("recovery-mail").hidden=!mail;
  const usable=configured&&passkeysEnabled&&passkeyCount>0&&passkeySupported();
  $("passkey-login").disabled=!usable;
  $("passkey-recover").disabled=!usable;
  $("passkey-login-status").textContent=!configured?"Disponibile dopo la prima configurazione.":!passkeySupported()?"Questo browser non supporta le passkey.":!passkeysEnabled?"Passkey non ancora abilitate sul server.":passkeyCount===0?"Nessuna passkey registrata. Configurala in Impostazioni → Accesso.":"Usa la passkey salvata sul dispositivo.";
  $("recovery-toggle").disabled=!configured;
  passwordConfigured=configured;setupSession=session;
  if(!configured){$("recovery-panel").hidden=true;$("recovery-toggle").setAttribute("aria-expanded","false")}
  if(configured)enrollmentCode="";
  if(configured&&resetCode){
    $("recovery-code").value=resetCode;resetCode="";
    for(const id of ["login-form","login-alternatives","recovery-mail","recovery-help","recovery-code-field","passkey-recover"])$(id).hidden=true;
    $("recovery-panel").hidden=false;$("recovery-submit").textContent="Salva e accedi";$("recovery-submit").classList.add("primary");
  }
  const requireCode=!configured&&!session&&!enrollmentCode;
  $("bootstrap-field").hidden=!requireCode;$("access").required=requireCode;
  $("login-password").autocomplete=configured?"current-password":"new-password";
  $("login-password").minLength=configured?0:4;
  $("login-intro").textContent=configured?"Il tuo spazio privato.":"Primo accesso: crea la tua password personale.";
  $("login-submit").textContent=configured?"Accedi":"Crea password e accedi";
  $("login-note").textContent=configured?"L’accesso rimane valido per 30 giorni su questo dispositivo.":requireCode?"Apri il link di attivazione personale oppure inserisci il codice di attivazione.":"Scegli almeno 4 caratteri: vale su tutti i tuoi dispositivi.";
}
async function refreshLoginMode(){const epoch=generation;try{const d=await call("account_status");if(epoch===generation)renderLoginMode(d.password_configured===true,d.authenticated===true,d.passkey_count||0,d.passkeys_enabled===true,d.mail_recovery===true)}catch(e){if(epoch===generation){$("login-intro").textContent="Bea non è raggiungibile: il suo server è spento o senza rete. Riprova quando è di nuovo attivo.";}}}
async function enterSession(){
  const s=await call("session_status");authenticated=true;updatePrivacyShield();startEvents();$("login").hidden=true;$("app").hidden=$("logout").hidden=$("nav-search").hidden=false;forgetOldAccess();
  showPage("today"); const results=await Promise.allSettled([refresh(),openNotificationRoute()]); const errors=results.filter(r=>r.status==="rejected").map(r=>r.reason?.message||"Dati non disponibili"); if(errors.length)notice("Accesso riuscito. Alcuni dati non sono disponibili: "+errors.join(" · "));
  return s;
}
async function signIn(password,access=""){
  generation++;
  if(passwordConfigured===null){await refreshLoginMode();if(passwordConfigured===null)throw Error("Accesso non disponibile. Riprova.");}
  if(passwordConfigured){await call("session_login",{password},20000)}
  else{const code=enrollmentCode||access||oldAccess();if(!setupSession&&!code)throw Error("Apri il link di attivazione personale o inserisci il codice.");await call("account_setup",{password},20000,code);enrollmentCode="";passwordConfigured=true;forgetOldAccess()}
  $("access").value=$("login-password").value="";await enterSession();
}
$("recovery-toggle").onclick=()=>{
  const visible=$("recovery-panel").hidden;
  $("recovery-panel").hidden=!visible;
  $("recovery-toggle").setAttribute("aria-expanded",String(visible));
  if(visible)$("recovery-code").focus();
};
function recoveryPassword(){
  const password=$("recovery-password").value;
  if(password!==$("recovery-confirm").value)throw Error("Le password non coincidono.");
  if(password.length<4||password.length>256)throw Error("Usa almeno 4 caratteri.");
  return password;
}
async function finishRecovery(){
  $("recovery-code").value=$("recovery-password").value=$("recovery-confirm").value="";
  $("recovery-panel").hidden=true;$("recovery-toggle").setAttribute("aria-expanded","false");
  for(const id of ["login-form","login-alternatives","recovery-help","recovery-code-field","passkey-recover"])$(id).hidden=false;
  await enterSession();notice("Accesso recuperato. Controlla le passkey e salva una nuova chiave di recupero in Impostazioni → Accesso.");
}
$("recovery-mail-send").onclick=()=>manage($("recovery-mail-send"),async()=>{
  const d=await call("account_recovery_mail",{},20000);
  notice("Email inviata. Apri il link entro "+d.minutes+" minuti. Se non la vedi, guarda nello spam.");
});
submit("recovery-form",async()=>{
  const code=$("recovery-code").value.trim(),password=recoveryPassword();
  if(!/^[A-Za-z0-9_-]{43}$/.test(code))throw Error("Inserisci la chiave di recupero già salvata, oppure usa la passkey.");
  await call("account_recover",{password},20000,code).catch(e=>{throw e.status===401?Error("La chiave o il link è scaduto o già usato. Serve un nuovo codice."):e});
  await finishRecovery();
});
$("passkey-recover").onclick=()=>manage($("passkey-recover"),async()=>{
  const password=recoveryPassword();
  if(!passkeySupported())throw Error("Passkey non disponibile in questo browser");
  const challenge=await call("passkey_recover_begin");
  const c=await navigator.credentials.get(passkeyOptions(challenge.options,false));
  await call("passkey_recover_finish",{password,challenge_id:challenge.challenge_id,credential:passkeyWire(c,false)},20000);
  await finishRecovery();
});
function clearRecoveryKey(){
  $("recovery-key-value").value="";$("recovery-key-result").hidden=true;$("recovery-key-password").value="";
}
$("recovery-key-hide").onclick=clearRecoveryKey;
submit("recovery-key-form",async()=>{
  const password=$("recovery-key-password").value;
  clearRecoveryKey();
  const result=await call("recovery_key_issue",{password},20000);
  if(!/^[A-Za-z0-9_-]{43}$/.test(result.recovery_key||""))throw Error("Chiave non disponibile");
  $("recovery-key-value").value=result.recovery_key;$("recovery-key-result").hidden=false;
  $("recovery-key-status").textContent="Chiave di recupero attiva. Salvala: non sarà mostrata di nuovo.";
});
// WebAuthn wire data uses base64url; only public credential responses leave the browser.
function passkeySupported(){return window.isSecureContext&&typeof PublicKeyCredential!=="undefined"&&!!navigator.credentials}
function passkeyDecode(s){const base=s.replace(/-/g,"+").replace(/_/g,"/");return Uint8Array.from(atob(base.padEnd(Math.ceil(base.length/4)*4,"=")),c=>c.charCodeAt(0))}
function passkeyEncode(value){const bytes=new Uint8Array(value);let str="";for(let i=0;i<bytes.length;i++)str+=String.fromCharCode(bytes[i]);return btoa(str).replace(/\+/g,"-").replace(/\//g,"_").replace(/=+$/,"")}
function passkeyOptions(options,registration){
  const pk=JSON.parse(JSON.stringify(options.publicKey));
  pk.challenge=passkeyDecode(pk.challenge);
  if(registration){pk.user.id=passkeyDecode(pk.user.id);if(pk.excludeCredentials)pk.excludeCredentials=pk.excludeCredentials.map(c=>({...c,id:passkeyDecode(c.id)}))}
  else if(pk.allowCredentials)pk.allowCredentials=pk.allowCredentials.map(c=>({...c,id:passkeyDecode(c.id)}));
  return {publicKey:pk};
}
function passkeyWire(c,registration){
  if(!c||!c.response)throw Error("Verifica annullata");
  const response={clientDataJSON:passkeyEncode(c.response.clientDataJSON)};
  if(registration){response.attestationObject=passkeyEncode(c.response.attestationObject);response.transports=c.response.getTransports?.()||[]}
  else{response.authenticatorData=passkeyEncode(c.response.authenticatorData);response.signature=passkeyEncode(c.response.signature);response.userHandle=c.response.userHandle?passkeyEncode(c.response.userHandle):null}
  return {id:c.id,rawId:passkeyEncode(c.rawId),type:c.type,response,extensions:c.getClientExtensionResults()};
}
$("passkey-login").onclick=()=>manage($("passkey-login"),async()=>{
  if(!passkeySupported())throw Error("Passkey non disponibile in questo browser");
  const challenge=await call("passkey_login_begin");
  const c=await navigator.credentials.get(passkeyOptions(challenge.options,false));
  await call("passkey_login_finish",{challenge_id:challenge.challenge_id,credential:passkeyWire(c,false)});
  $("login-password").value="";await enterSession();
});
submit("passkey-register-form",async()=>{
  if(!passkeySupported())throw Error("Passkey non disponibile in questo browser");
  const password=$("passkey-current-password").value;
  $("passkey-current-password").value="";
  const challenge=await call("passkey_register_begin",{password},20000);
  const c=await navigator.credentials.create(passkeyOptions(challenge.options,true));
  await call("passkey_register_finish",{challenge_id:challenge.challenge_id,credential:passkeyWire(c,true)});
  await loadAccountSettings();notice("Passkey registrata.");
});
async function loadAccountSettings(){
  const epoch=generation;const d=await call("account_status");if(epoch!==generation||!authenticated)return;
  const configured=d.password_configured===true;
  $("passkey-settings").hidden=false;
  $("passkey-register-form").hidden=!(configured&&d.passkeys_enabled===true&&passkeySupported());
  $("passkey-status").textContent=!configured?"Imposta prima una password.":!passkeySupported()?"Il browser non supporta WebAuthn.":d.passkeys_enabled!==true?"Passkey non ancora abilitate sul server. Puoi continuare a usare la password.":`Passkey registrate: ${d.passkey_count||0}. Puoi usarle per recuperare una password dimenticata.`;
  $("current-password-field").hidden=!configured;$("current-password").required=configured;
  $("recovery-key-form").hidden=!configured;
  $("recovery-key-status").textContent=d.recovery_key_configured===true?"Chiave di recupero attiva. Puoi sostituirla se l’hai persa.":"Nessuna chiave di recupero attiva. Creane una e salvala.";
  $("account-status").textContent=configured?"Password personale attiva.":"Imposta una password personale. Non sarà più necessario usare la chiave Railway.";
  $("account-save").textContent=configured?"Cambia password":"Crea password";
}
submit("account-form",async()=>{
  const password=$("new-password").value;if(password!==$("confirm-password").value)throw Error("Le password non coincidono.");
  if(password.length<4)throw Error("Usa almeno 4 caratteri.");
  const d=await call("account_status");
  await call(d.password_configured?"account_change":"account_setup",{password,current_password:$("current-password").value},20000);
  $("current-password").value=$("new-password").value=$("confirm-password").value="";
  stopEvents();startEvents();await loadAccountSettings();notice("Password salvata. Le altre sessioni, le passkey e la precedente chiave di recupero sono state revocate.");
});
async function restoreSession(){
  const attempt=generation;
  try{const d=await call("session_status");if(attempt!==generation)return;if(d.password_configured!==true){renderLoginMode(false,true);return}await enterSession()}
  catch(error){if(attempt!==generation)return;if(error.status!==401)notice(error.message);await refreshLoginMode()}
}
function updatePrivacyShield(){
  const enabled=$("privacy-shield").checked;
  document.documentElement.classList.toggle("privacy-shield-active",authenticated&&enabled&&(document.hidden||!document.hasFocus()));
  $("lock-app").hidden=!authenticated;
}
try{$("privacy-shield").checked=localStorage.getItem("bea_privacy_shield")!=="off"}catch{}
$("privacy-shield").onchange=()=>{try{localStorage.setItem("bea_privacy_shield",$("privacy-shield").checked?"on":"off")}catch{}updatePrivacyShield()};
$("lock-app").onclick=()=>manage($("lock-app"),async()=>{await call("session_logout");clearSession();notice("Bea bloccata. Accedi nuovamente.");});
window.addEventListener("blur",updatePrivacyShield);window.addEventListener("focus",updatePrivacyShield);document.addEventListener("visibilitychange",updatePrivacyShield);
restoreSession().finally(updatePrivacyShield);
setInterval(()=>{if(authenticated&&!$("app").hidden&&!document.hidden){refresh().catch(e=>notice(e.message));refreshToday().catch(e=>notice(e.message));refreshIncoming().catch(()=>{});refreshLive().catch(()=>{});}},30000);
document.addEventListener("visibilitychange",()=>{if(document.hidden){stopEvents();return}if(authenticated&&!$("app").hidden){startEvents();refresh().catch(e=>notice(e.message));refreshToday().catch(()=>{});refreshIncoming().catch(()=>{});refreshLive().catch(()=>{});}});

if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("/sw.js").catch(() => {});
}


