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
const ROME={timeZone:"Europe/Rome"};
// "adesso", "12 min", "14:05", "ieri", "lun 21", "3/11/25": the shortest form that is still exact enough.
function ago(stamp){
  if(!stamp)return "";
  const d=new Date(stamp*1000),min=Math.floor((Date.now()-d)/60000),day=x=>x.toLocaleDateString("sv-SE",ROME);
  if(min>=0&&min<1)return "adesso";
  if(min>=0&&min<60)return min+" min";
  if(day(d)===day(new Date()))return d.toLocaleTimeString("it-IT",{...ROME,hour:"2-digit",minute:"2-digit"});
  if(day(d)===day(new Date(Date.now()-864e5)))return "ieri";
  if(day(d)===day(new Date(Date.now()+864e5)))return "domani";
  return d.toLocaleDateString("it-IT",Math.abs(min)<7*1440?{...ROME,weekday:"short",day:"numeric"}:{...ROME,day:"numeric",month:"numeric",year:"2-digit"});
}
const labels = {sent:"Inviato",queued:"In coda",analyzing:"In elaborazione",dispatching:"Invio in corso",unknown_no_retry:"Non so se è partito",exception:"Errore",expired:"Scaduto",superseded:"Superato da un messaggio successivo",covered:"Gestito nella stessa risposta",handled_outgoing:"Già risposto",media_failed:"Media non elaborato",media_ready:"Media analizzato",cancelled_policy_changed:"Interrotto da impostazioni",stale:"Contesto cambiato",no_reply:"Nessuna risposta necessaria",needs_owner:"Ghost ha chiesto a te",blocked:"Fuori dalle autorizzazioni",blocked_before_dispatch:"Fermato prima dell’invio",failed:"Non riuscito",failed_no_retry:"Non riuscito"};
const label = value => labels[value] || value || "—";
function decisionReason(r){return ({message_deleted:"Messaggio eliminato da chi lo aveva scritto",started_by_bea:"Ha scritto Ghost per primo",owner_active:"Stai rispondendo tu: Ghost in attesa",manual_mode:"Solo su richiesta",owner_consent_missing:"Autorizzazione mancante",contact_paused:"Chat sospesa",global_pause:"Pausa generale",global_mode_restricts_messages:"Modalità globale restrittiva",outside_active_window:"Fuori fascia oraria",before_policy_activation:"Messaggio precedente all’autorizzazione",coalesced_newer_input:"Accorpato a messaggio successivo",newer_message_or_owner_reply:"Contesto superato",ingestion_not_observed_or_newer_context:"Contesto non ancora sincronizzato",media_permission_or_provider_disabled:"Allegati o provider non abilitati (registro precedente)",media_permission_disabled:"Elaborazione allegati disattivata",media_provider_disabled:"Provider allegati non attivo",media_download_failed:"Allegato non scaricabile",media_size_limit:"Allegato oltre il limite",media_unsupported_mime:"Formato non supportato",media_timeout:"Tempo elaborazione allegato superato",media_provider_failed:"Interpretazione allegato fallita",document_extraction_failed:"Documento non leggibile",unsupported_message_type:"Tipo di messaggio non supportato",media_unavailable:"Allegato non disponibile",provider_auth:"Chiave del modello AI non valida",provider_rate_limit:"Limite richieste del modello AI",provider_configuration:"Configurazione o modello AI non valido",provider_unavailable:"Modello AI temporaneamente indisponibile",provider_timeout:"Il modello AI non ha risposto in tempo",provider_transport:"Errore di connessione al modello AI",provider_output_limit:"Risposta del modello AI troncata",provider_empty_output:"Risposta del modello AI vuota",provider_invalid_json:"Formato del modello AI non valido",provider_invalid_decision:"Decisione Gemini non valida",provider_safety_block:"Blocco di sicurezza del modello AI",provider_incomplete:"Risposta del modello AI incompleta",provider_budget:"Budget richieste esaurito",provider_http_error:"Errore HTTP del modello AI",local_processing_failed:"Errore interno da diagnosticare",ingestion_not_observed:"Messaggio non ancora acquisito",owner_decision_required:"Serve una tua decisione",outside_scope:"Fuori ambito autorizzato",no_response_needed:"Non richiede una risposta",configured_stop_signal:"Segnale di fine conversazione",uncertain:"Informazioni insufficienti",clarification:"Richiesta di chiarimento",action_not_approved:"Azione non autorizzata",memory_grant_changed:"Autorizzazione memoria cambiata",context_budget:"Contesto troppo grande",provider_or_policy_or_context_failure:"Errore precedente non classificato",policy_changed:"Impostazioni cambiate",provider_decision_failed:"Errore Gemini",outside_scope_or_uncertain:"Fuori ambito o risposta incerta",persistent_queue_full:"Coda piena",expired_in_queue:"Scaduto in coda",dispatch_not_verified:"WhatsApp non ha confermato",outgoing_message:"Risposta già inviata dalla chat",newer_incoming:"Arrivato un nuovo messaggio",context_changed:"La conversazione è cambiata",deadline:"Tempo massimo superato",worker_restart:"Servizio riavviato",worker_shutdown:"Servizio in riavvio",bridge_offline:"Recuperato dopo una disconnessione",bridge_ack_reconciled:"Invio confermato dal bridge"})[r]||r||""}
let authenticated = false;
function oldAccess(){try{return sessionStorage.getItem("copilot_access")||""}catch{return ""}}
function forgetOldAccess(){try{sessionStorage.removeItem("copilot_access")}catch{}}
let selected, state, today, generation = 0, refreshing=false;
// It floats over the board, so it leaves by itself, sooner when there is little to read.
let noticeTimer=0;
function notice(text) { $("notice").hidden = !text; $("notice").textContent = text || ""; clearTimeout(noticeTimer); if(text)noticeTimer=setTimeout(()=>{$("notice").hidden=true},4000+text.length*60); }
function clearSession() {
  generation++;authenticated=false;resetKnowledge();resetPerson();resetBoard();resetChat();showAllContacts=false;today=null;resetV18Costs();resetV18Connections();favorites=[];
  stopEvents();editingProposal=null;resetVoice();resetWorkEditor();organizerDirty=false;
  for(const id of ["today-work","open-loop-list","today-proposals","today-call-list","today-integrations","learn-feed","ghost-stats","person-draft","plugins-list","v20-operations-list","contacts","results","issues","events","history-results","system-metrics","native-notice-list","today-status","today-alert","lessons-trend","lessons"])$(id).replaceChildren();
  for(const id of ["name","history-query","before"])$(id).value="";
  document.documentElement.classList.remove("privacy-shield-active");selected=state=null;document.title="GhostAnswer";forgetOldAccess();
  $("access").value = "";$("login-password").value="";$("current-password").value="";$("new-password").value="";$("confirm-password").value="";$("passkey-current-password").value="";for(const id of ["recovery-code","recovery-password","recovery-confirm"])$(id).value="";clearRecoveryKey();$("recovery-panel").hidden=true;$("recovery-toggle").setAttribute("aria-expanded","false");refreshLoginMode().catch(()=>{});
  $("app").hidden=$("details").hidden=$("issues-panel").hidden=true;$("login").hidden=false;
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
// A round with the initials.
function avatar(name){
  const words=(name||"C").trim().split(/\s+/).filter(w=>/[\p{L}\p{N}]/u.test(w[0])),el=node("span",words.slice(0,2).map(w=>w[0].toUpperCase()).join("")||"C","avatar");
  el.setAttribute("aria-hidden","true");return el;
}
function bubble(text,cls){return node("p",text,"bubble "+cls)}
function metric(title,value,level) {
  const item = node("div",null,"metric"); item.append(node("small",title),node("strong",value,level)); return item;
}
function contactMatchLabel(c){const labels={confirmed_alias:"Soprannome confermato",exact_name:"Nome esatto",exact_id:"Identità esatta",nickname_expansion:"Diminutivo compatibile",name_token:"Nome compatibile",name_prefix:"Nome parziale",substring:"Corrispondenza testuale"};const e=c.relationship_evidence||{};return [labels[c.match_reason]||"Corrispondenza",e.last_interaction_ms?"Ultima interazione "+fmt(e.last_interaction_ms/1000):"Nessuna interazione osservata",e.messages_30d?e.messages_30d+" messaggi negli ultimi 30 giorni":""].filter(Boolean).join(" · ")}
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


const brainSays=v=>v.decision==="skip"?"nessuna risposta":v.decision==="needs_owner"?`chiede a te: ${v.question||"cosa rispondo?"}${v.text?` (bozza: «${v.text}»)`:""}`:v.decision==="error"?"non riuscito":v.text||v.decision;
$("brain-compare").onclick=()=>manage($("brain-compare"),async()=>{
 const c=selected,epoch=generation;if(!c||c.jid.endsWith("@g.us"))throw Error("Seleziona una chat privata.");
 const root=$("brain-results"),total=node("p","","muted");root.replaceChildren(total);
 const data=await call("brain_cases",{jid:c.jid,limit:10});
 if(selected!==c||generation!==epoch)return;
 if(!data.cases.length){total.textContent="In questa chat non ci sono ancora abbastanza risposte tue da confrontare.";return}
 let same=0,done=0;
 for(const x of data.cases){
  total.textContent=`Confronto ${done+1} di ${data.cases.length}…`;
  const v=await call("brain_compare",{confirmed:true,jid:c.jid,mid:x.mid},90000);
  if(selected!==c||generation!==epoch)return;
  done++;const card=node("article",null,"brain-case");
  card.append(node("p",x.incoming),node("p","Tu: "+(x.owner.join(" / ")||"nessuna risposta"),"muted"));
  card.append(node("p","Ghost: "+brainSays(v.ghost)));if(v.ghost.outcome==="same")same++;
  root.append(card);
 }
 total.textContent=`Stessa scelta tua in ${same} casi su ${done}`;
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
  closeCall();newestCalls=[];olderCalls=[];$("voice-older").hidden=true;
  for(const id of ["voice-candidates","voice-history","voice-connections","voice-usage"])$(id).replaceChildren();
  $("voice-pair-status").textContent="";voiceNotice("");
}
// Six places in the floating bar; search, memory and settings open over them and lead back.
const PAGES={today:"GhostAnswer",chat:"Chat",learn:"Impara",people:"Persone",voice:"Chiamate",plugins:"Plugin",search:"Cerca",memory:"Cosa sa Ghost",settings:"Impostazioni"};
const TABS=["today","chat","learn","people","voice","plugins"];
let view="today",trail=[];
function showPage(name,settingsArea=null,back=false){
  const next=PAGES[name]?name:"today";
  if(next!==view){trail=back?trail.slice(0,-1):TABS.includes(next)?[]:[...trail.filter(v=>v!==next),view];view=next;$("view").scrollTop=0}
  if(!["people","memory"].includes(next)&&selected)leavePerson();
  for(const n of Object.keys(PAGES))$(n+"-page").hidden=n!==next;
  // Ghost's own page and the list of people open with their own heading.
  $("page-head").hidden=["today","chat","people"].includes(next);$("panel-title").textContent=PAGES[next];$("panel-close").hidden=TABS.includes(next);
  for(const n of TABS){const active=next===n;$("nav-"+n).classList.toggle("active",active);$("nav-"+n).setAttribute("aria-pressed",String(active))}
  showPerson();if(next!=="chat")endCorrection();showChat();
  if(next==="chat")refreshChat().catch(e=>notice(e.message));
  if(next==="settings")showSettingsArea(settingsArea).catch(e=>notice(e.message));
  if(next==="plugins")loadPlugins().catch(e=>notice(e.message));else{clearQr();cancelV18Credential();apiSecret=chatgptRequest=""}
  if(next==="learn")loadFeed().catch(e=>notice(e.message));
}
function closePanel(){
  if(view==="people"&&selected)leavePerson();
  else if(view==="chat"&&chat)leaveChat();
  else if(!TABS.includes(view))showPage(trail.at(-1)||"today",null,true);
}
$("panel-close").onclick=closePanel;$("person-back").onclick=()=>leavePerson();
function voiceSettingsVisible(){return !$("settings-page").hidden&&!$("setting-voice").hidden}
function connectionSettingsVisible(){return !$("plugins-page").hidden}
function voiceContextVisible(){return !$("voice-page").hidden||!$("call-sheet").hidden||voiceSettingsVisible()||connectionSettingsVisible()}
function renderVoiceSettings(s,fill){
  voiceSettings=s;
  $("voice-release").hidden=!(s.live_model||s.model);$("voice-release").textContent="Voce: "+(s.live_model||s.model||"");
  const caps=s.capabilities||{}; $("voice-capabilities").replaceChildren(...[["Ragionamento",caps.public_reasoning?(s.gemini?.reasoning?.ok?"Verificato":s.reasoning_model||"Configurato"):"Non verificato"],["Ricerca pubblica",caps.public_search?(s.gemini?.public_search?.ok?"Verificata":"Configurata · da verificare"):"Non verificata"],["Memoria",caps.scoped_memory?"Solo dati autorizzati":"Non verificata"],["Calendario in ingresso",caps.incoming_calendar_configured?"Contatti autorizzati":"Non autorizzato"],["Trascrizione",caps.live_transcript?"Live · nessun audio grezzo":"Non verificata"]].map(([a,b])=>row(a,b)));
  $("voice-state").textContent=voiceReady(s)?(s.gemini?.ok?"Chiamate abilitate":"Abilitate · verifica audio consigliata"):s.paired&&s.gemini?.ok?"Pronto · in pausa":s.saved_auth?"WhatsApp collegato · "+(s.pairing_active?"verifica in corso":"motore da verificare"):"Da collegare";
  $("voice-state").className="voice-state "+(voiceReady(s)&&s.gemini?.ok?"good":"");
  $("voice-enabled").checked=!!s.enabled;
  $("voice-enabled").disabled=!s.enabled&&!(s.paired&&s.worker_installed&&s.key_configured);
  $("voice-pair").disabled=!!s.paired||!s.worker_installed||!!s.pairing_active||s.gemini?.status==="checking";
  $("voice-pair").textContent=s.saved_auth&&!["requires_qr","whatsapp_401","whatsapp_403","whatsapp_440"].includes(s.voip_reason)?"Verifica sessione salvata":"Genera QR";
  $("voice-pair-help").textContent=s.saved_auth?"La sessione WhatsApp è salvata. Non occorre ripetere il QR, salvo revoca del dispositivo.":"Usa WhatsApp → Dispositivi collegati → Collega un dispositivo. Il QR resta nella sessione privata.";
  $("voice-dial").disabled=voiceBusy||!voiceReady(s);$("voice-dial-note").textContent=voiceReady(s)?"Ghost chiama appena premi. Leggi la conversazione mentre avviene.":"Le telefonate sono spente o non collegate: controlla in Plugin.";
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
  $("voice-models").replaceChildren(...(s.gemini?.available_models||[]).filter(m=>!/3\.8.*live/.test(m)).map(model=>{const el=node("option");el.value=model;return el}));
  $("voice-connections").replaceChildren(
    row("Autenticazione WhatsApp",s.saved_auth?"Collegata · credenziali salvate":"Non abbinata"),
    row("Motore VoIP",s.paired?"Pronto · verificato":s.pairing_active?"Verifica: "+(s.voip_stage||"avvio"):s.voip_reason?failureLabel(s.voip_reason):s.worker_installed?"Installato · da verificare":"Non disponibile"),
    row("Gemini Live",s.gemini?.ok?s.model+" · audio sintetico verificato":s.gemini?.status==="checking"?"Verifica audio in corso":s.key_configured?s.model+" · "+failureLabel(s.gemini?.reason):"Chiave non configurata"),
    row("Chiamate reali",s.live_call_verified?"Collaudate":"Da collaudare"));
  renderGoogle();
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
      const wrap=node("div",null,"voice-record");wrap.append(node("strong",callerName(o)),node("p",o.auto_in===null?"In attesa della tua risposta":"Ghost risponderà tra "+o.auto_in+" s","muted"));
      const buttons=node("div",null,"voice-live-actions");
      for(const [label,decision] of [["Rispondo io","manual"],["Fai rispondere Ghost","delegate"]]){
        const b=action(label,async()=>{await voiceCall("voice_incoming_decision",{call_id:o.id,decision});incomingSignature="";await refreshIncoming();if(decision==="delegate"){showPage("voice");await refreshVoice(false)}});buttons.append(b);
      }wrap.append(buttons);return wrap;
    }));
  }finally{incomingBusy=false}
}
function renderRouting(v){
  routing=v;$("voice-default-delay").value=v.default_delay;$("voice-unknown-delay").value=v.unknown_delay;
  $("voice-route-list").replaceChildren(...Object.entries(v.rules||{}).map(([id,rule])=>row(callerName({recipient:id}),rule==="manual"?"Solo io":"Ghost dopo "+rule+" s",action("Rimuovi",async()=>{const rules={...routing.rules};delete rules[id];renderRouting(await voiceCall("voice_route_save",{settings:{...routing,rules}}))}))));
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
  const phase={listening:"In ascolto",speaking:"Ghost sta parlando",thinking:"Ghost sta elaborando"}[d.live?.phase];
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
    transcript.replaceChildren(...groups.map(g=>{const line=node("div",null,"voice-turn "+(g.speaker==="assistant"?"assistant":"recipient"));line.append(node("small",g.speaker==="assistant"?"Ghost":"Interlocutore"),node("p",g.text));return line}));
    if(!groups.length)transcript.append(node("p",isActive(c)?"In attesa della prima frase…":"Nessuna trascrizione disponibile.","muted"));
    if(wasNearBottom)transcript.scrollTop=transcript.scrollHeight;
    const summary=$("voice-live-summary");summary.replaceChildren();
    if(d.metrics?.model)summary.append(node("p","Voce: "+d.metrics.model,"muted"));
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
// The server sends the newest thirty; older ones are asked for and stay below them.
let olderCalls=[];
$("voice-older").onclick=()=>manage($("voice-older"),async()=>{
  const shown=[...newestCalls,...olderCalls],before=Math.min(...shown.map(c=>c.created)),epoch=generation;
  const d=await voiceCall("voice_overview",{before});if(epoch!==generation||!authenticated)return;
  const fresh=(d.calls||[]).filter(c=>c.created<before&&!shown.some(x=>x.id===c.id));
  olderCalls=[...olderCalls,...fresh];liveHistorySignature="";renderCalls(newestCalls);
  if(!fresh.length){$("voice-older").hidden=true;notice("Non ci sono chiamate precedenti.")}
});
let newestCalls=[];
function renderCalls(latest){
  newestCalls=latest;const calls=[...latest,...olderCalls.filter(c=>!latest.some(x=>x.id===c.id))];$("voice-older").hidden=calls.length<30;
  const parent=$("voice-history");
  const signature=JSON.stringify(calls);if(signature===liveHistorySignature)return;liveHistorySignature=signature;
  const items=calls.map(c=>{
    const item=node("article",null,"voice-record call"),top=node("div",null,"voice-record-top"),meta=node("div");
    meta.append(node("strong",callerName(c)),node("small",(c.direction==="inbound"?"Entrata":"Uscita")+" · "+fmt(c.created)));
    const status=node("span",voiceLabels[c.state]||c.state,"voice-record-state"+(c.state==="completed"?" good":""));
    top.append(meta,status);item.append(top,node("p",c.objective||""));
    if(c.summary)item.append(node("p",c.summary,"voice-summary"));
    for(const proposal of c.proposed_actions||[]){
      const box=node("div",null,"attachment");box.append(node("strong","Proposta · da confermare"),node("p",proposal.title),node("small",[proposal.details,proposal.start,proposal.end,(proposal.participants||[]).join(", ")].filter(Boolean).join(" · ")));item.append(box);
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
  if(!g?.configured)return "Inserisci qui sotto il client Google.";
  if(!g.connected&&!g.mail)return "Da collegare. Ghost legge soltanto: non invia e non cancella email.";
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
// The call sheet: who, what, one press. The press is the authorization for that one call.
async function openCall(c){
  $("call-sheet").hidden=false;$("home-call").setAttribute("aria-expanded","true");
  if(c)selectCandidate(c);
  (c?$("voice-objective"):$("voice-recipient")).focus();await refreshVoice(true);
}
function closeCall(){$("call-sheet").hidden=true;$("home-call").setAttribute("aria-expanded","false")}
$("home-call").onclick=()=>manage(null,async()=>{if($("call-sheet").hidden)await openCall();else closeCall()});
$("call-close").onclick=()=>{closeCall();$("home-call").focus()};
function nameDial(name){$("voice-dial").textContent=name?"Chiama "+name:"Chiama"}
function selectCandidate(c){
  const name=c.name||c.whatsapp_name||c.chat_jid;
  voiceChosen=c.chat_jid;$("voice-recipient").value=name;$("voice-candidates").replaceChildren();nameDial(name);
}
function peopleNamed(text){
  const q=text.trim().toLocaleLowerCase("it");
  return q?(state?.contacts||[]).filter(c=>!c.jid.endsWith("@g.us")&&(c.name||"").toLocaleLowerCase("it").includes(q)).sort((a,b)=>lastSeen(b)-lastSeen(a)).slice(0,4):[];
}
// The people Ghost already knows appear while typing; the rest of the address book after the press.
function suggestPeople(){
  voiceChosen=null;nameDial("");
  $("voice-candidates").replaceChildren(...peopleNamed($("voice-recipient").value).map(c=>{const b=action("",()=>{selectCandidate({chat_jid:c.jid,name:c.name});$("voice-objective").focus()});b.className="contact";b.append(avatar(c.name),node("strong",c.name));return b}));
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
$("voice-recipient").addEventListener("input",suggestPeople);
submit("voice-call-form",async()=>{
  if(voiceBusy||!voiceReady(voiceSettings))return;
  voiceBusy=true;
  const args={recipient:voiceChosen||$("voice-recipient").value.trim(),objective:$("voice-objective").value.trim(),max_duration_seconds:Number($("voice-duration").value),confirmed:true};
  const fingerprint=JSON.stringify(args);
  if(voicePending&&voicePending.fingerprint!==fingerprint){voiceBusy=false;throw Error("L’esito della richiesta precedente è incerto. Controlla lo storico prima di modificare l’incarico.")}
  if(!voicePending)voicePending={fingerprint,id:crypto.randomUUID()};
  try{
    const d=await voiceCall("voice_start",{...args,request_id:voicePending.id});
    voicePending=null;
    if(d.status==="recipient_unresolved"){renderCandidates(d.candidates);voiceNotice("Nessuna chiamata avviata. Seleziona un contatto.");return}
    $("voice-objective").value=$("voice-recipient").value="";voiceChosen=null;nameDial("");$("voice-candidates").replaceChildren();closeCall();showPage("voice");
    voiceNotice("Ghost sta chiamando. La conversazione compare qui sotto.");
    await refreshVoice(false);
  }catch(e){
    // Owner-facing API validation is an explicit no-call outcome; a transport failure is uncertain.
    if(e.noCall){voicePending=null;voiceNotice(e.message);return}
    voiceNotice("Richiesta non confermata: "+e.message+". Controlla lo storico; un nuovo tentativo identico non duplica la richiesta.");
    const id=voicePending?.id;
    try{
      const data=await voiceCall("voice_overview");
      if(data.calls.some(c=>c.id===id))voicePending=null
      renderVoiceSettings(data.settings,false);renderCalls(data.calls);
    }catch{}
  }finally{voiceBusy=false;await refreshVoice(false).catch(()=>{})}
});

function renderIntegrations(b,c){
  $("bark-status").textContent=b.configured?(b.last_result?.provider_accepted?"Ultima richiesta accettata da Bark · consegna da verificare":"Pronto · prova consigliata"):"Collega prima Bark";
  $("bark-previews").checked=!!b.previews;$("bark-previews").disabled=!b.configured;$("bark-enabled").checked=!!b.enabled;$("bark-enabled").disabled=!b.configured;$("bark-test").disabled=!b.configured;
  $("icloud-contacts-status").textContent=c.syncing?"Sincronizzazione in corso…":!c.configured?"Collega prima iCloud":c.last_result?.ok===false?"Ultima sincronizzazione non riuscita":c.last_sync?c.count+" numeri · "+fmt(c.last_sync):"Pronto per la prima sincronizzazione";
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

const GEMINI_ROLES=[["text","Risposte automatiche e bozze"],["fallback","Riserva automatica"],["media","Foto, video e sticker"],["learning","Memoria e stile"],["reasoning","Consigli di Ghost e ragionamento nelle chiamate"],["search","Ricerca online"],["live","Voce Gemini Live"]];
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

let v18CostRevision=null;
function resetV18Costs(){v18CostRevision=null;$("v18-cost-save").disabled=true;$("v18-batch-save").disabled=true;$("v18-total").value="";$("v18-cost-status").textContent="";$("v18-batch-status").textContent="";$("v18-batch-enabled").checked=false;}
async function loadV18Costs(){const epoch=generation;const [c,b]=await Promise.all([call("v18_cost_status"),call("v18_memory_schedule")]);if(!authenticated||epoch!==generation)return;v18CostRevision=c.revision;const usd=n=>(n/1e6).toLocaleString("it-IT",{minimumFractionDigits:2,maximumFractionDigits:2})+" $";$("v18-total").value=c.configured?String(c.total/1e6):"";$("v18-cost-save").disabled=false;$("v18-cost-status").textContent="Questo mese Ghost ha speso circa "+usd(c.spent)+(c.configured?". Ne restano "+usd(c.remaining)+".":".");$("v18-batch-enabled").checked=b.scheduled===true;$("v18-batch-start").value=b.window?.start||"01:00";$("v18-batch-end").value=b.window?.end||"06:00";$("v18-batch-save").disabled=false;$("v18-batch-status").textContent=b.scheduled?"Ghost studia le chat passate solo nella fascia scelta.":"Ghost studia le chat passate quando è libera.";}
function microUSD(value){if(!/^\d+(?:\.\d{1,6})?$/.test(value))throw Error("Importo non valido.");const [a,b=""]=value.split(".");const n=Number(a)*1e6+Number(b.padEnd(6,"0"));if(!Number.isSafeInteger(n)||n>1e12)throw Error("Importo non valido.");return n;}
submit("v18-cost-form",async()=>{if(v18CostRevision===null)throw Error("Aggiorna la pagina e riprova.");await call("v18_cost_configure",{confirmed:true,total_micros:microUSD($("v18-total").value||"0"),expected_revision:v18CostRevision});await loadV18Costs();notice("Limite salvato.");});
submit("v18-batch-form",async()=>{const window=$("v18-batch-enabled").checked?{start:$("v18-batch-start").value,end:$("v18-batch-end").value,timezone:"Europe/Rome",days:[1,2,3,4,5,6,7]}:null;await call("v18_memory_schedule_save",{confirmed:true,window});await loadV18Costs();notice("Fascia salvata.");});

let v18ConnectionEpoch=0;
function cancelV18Credential(){
  for(const form of $("plugins-page").querySelectorAll(".connection-card-form"))form.reset();
}
function resetV18Connections(){resetV18CalendarSelection();v18ConnectionEpoch++;cancelV18Credential();apiSecret=chatgptRequest="";$("v18-connections-list").replaceChildren();$("plugins-list").replaceChildren();for(const id of PLUGIN_CARDS)$("plugin-"+id).querySelector(".plugin-top").replaceChildren();plugins=null;$("v18-connections-status").textContent="";}
const connectionMeta={
  GEMINI_API_KEY:{mark:"G",hint:"Decisioni e telefonate",url:"https://aistudio.google.com/apikey"},
  OPENROUTER_API_KEY:{mark:"O",hint:"Risposte, consigli, memoria, foto, vocali e ricerche",url:"https://openrouter.ai/settings/keys"},
  // The name of the saved key on the server, which does not change.
  WACOPILOT_BARK_DEVICE_KEY:{mark:"B",hint:"Notifiche sul tuo iPhone"},
  RESEND:{mark:"@",hint:"Email per scegliere una nuova password se la dimentichi",url:"https://resend.com/api-keys"},
  ICLOUD_CALENDAR:{mark:"C",hint:"Disponibilità e calendari"},
  ICLOUD_CONTACTS:{mark:"R",hint:"Rubrica in sola lettura"},
  GOOGLE_OAUTH:{mark:"G",hint:"Agenda e posta, in sola lettura",url:"https://console.cloud.google.com/auth/clients"},
  CLAUDE_GUARDIAN:{mark:"C",hint:"Svolge i compiti che gli affidi in chat e cerca la causa dei guasti che Ghost non ripara",url:"https://claude.ai/code/routines"},
  R2_ARCHIVE:{mark:"R",hint:"Copie cifrate dell’archivio fuori dal server: una al giorno, una a settimana, una al mese",url:"https://dash.cloudflare.com/?to=/:account/r2/api-tokens"}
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
    const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client ID":item.name==="RESEND"?"Email del tuo account Resend":item.name==="CLAUDE_GUARDIAN"?"Indirizzo della chiamata":item.name==="R2_ARCHIVE"?"Indirizzo S3 del bucket":"Account iCloud");
    account=node("input");account.type=["GOOGLE_OAUTH","CLAUDE_GUARDIAN","R2_ARCHIVE"].includes(item.name)?"text":"email";account.maxLength=320;account.required=true;account.autocomplete="off";account.autocapitalize="off";
    label.append(account);form.append(label);
  }
  // R2 needs one value more: the key's id travels with the address.
  let keyId=null;
  if(item.name==="R2_ARCHIVE"){
    const label=node("label","Access Key ID");keyId=node("input");keyId.type="text";keyId.maxLength=128;keyId.required=true;keyId.autocomplete="off";keyId.spellcheck=false;keyId.autocapitalize="off";
    label.append(keyId);form.append(label);
  }
  const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client Secret":item.name==="CLAUDE_GUARDIAN"?"Token":item.name==="R2_ARCHIVE"?"Secret Access Key":item.paired&&item.name!=="RESEND"?"Password specifica per l’app":item.name==="WACOPILOT_BARK_DEVICE_KEY"?"Chiave dispositivo":"Chiave API");
  const secret=node("input");secret.type="password";secret.maxLength=4096;secret.required=true;secret.autocomplete="off";secret.spellcheck=false;secret.autocapitalize="off";
  secret.placeholder=item.configured?"Inserisci una nuova chiave":"Incolla la chiave";
  label.append(secret);form.append(label);
  const feedback=node("p","","connection-feedback");feedback.setAttribute("role","status");
  const actions=node("div",null,"connection-card-actions"),save=node("button",item.configured?"Salva la nuova chiave":"Collega","primary");
  save.type="submit";save.disabled=!ready;actions.append(save);
  let busy=false;
  async function change(disable){
    if(busy||!ready||!authenticated)return;
    const epoch=generation,local=v18ConnectionEpoch;
    const payload={name:item.name,expected_revision:item.revision,disable,confirmed:true};
    if(!disable){payload.credential=secret.value.trim();if(account)payload.account=account.value.trim();if(keyId)payload.account+=" "+keyId.value.trim();}
    busy=true;save.disabled=true;if(off)off.disabled=true;
    form.reset();feedback.textContent=disable?"Disconnessione…":"Verifica della chiave…";
    try{
      const result=await call("v18_connections_save",payload,50000);
      if(!authenticated||epoch!==generation||local!==v18ConnectionEpoch)return;
      await loadV18Connections();
      notice(disable?"Connessione disattivata.":result.verification?.oauth_consent_required?"Client OAuth salvato. Completa il consenso Google Calendar.":result.verification?.email_sent?"Resend collegato. Ti ho mandato un'email di prova: guarda anche nello spam.":result.verification?.claude_called?"Claude collegato. Si è aperto un thread di prova nel progetto.":result.verification?.archive_ready?"Cloudflare R2 collegato. Le copie di oggi partono adesso, se mancano.":"Connessione salvata.");
    }catch(e){if(authenticated&&epoch===generation&&local===v18ConnectionEpoch){feedback.textContent=e.message;feedback.classList.add("warn");}}
    finally{if("credential" in payload)payload.credential="";if("account" in payload)payload.account="";busy=false;save.disabled=!ready;if(off)off.disabled=!ready;}
  }
  let off=null;
  if(item.configured||item.source==="dashboard"){
    off=node("button","Disconnetti","quiet");off.type="button";off.disabled=!ready;
    off.onclick=()=>{if(window.confirm("Disconnettere "+item.label+" da Ghost?"))void change(true)};actions.append(off);
  }
  if(meta.url){const link=node("a","Ottieni chiave");link.href=meta.url;link.target="_blank";link.rel="noopener noreferrer";actions.append(link);}
  form.append(actions,feedback);form.addEventListener("submit",e=>{e.preventDefault();void change(false)});
  if(!ready){secret.disabled=true;if(account)account.disabled=true;if(keyId)keyId.disabled=true;}
  if(!item.configured){card.append(form);return card}
  const edit=node("details");edit.append(node("summary","Cambia o disconnetti"),form);card.append(edit);return card;
}
// A plugin is what Ghost may use besides the chats. The server names it, its accounts and its
// permissions; this page draws them all the same way. A server without plugins still shows accounts.
const PLUGIN_CARDS=["calendar","gmail","contacts","notifications"];
const PLUGIN_STATE={on:"Attivo",off:"Spento",missing:"Da collegare",attention:"Da controllare"};
const PLAIN_PLUGINS=[["calendar","Calendario","La tua disponibilità, nelle chat e al telefono.",["ICLOUD_CALENDAR","GOOGLE_OAUTH"]],["gmail","Gmail","Ghost legge la posta. Non invia e non cancella.",["GOOGLE_OAUTH"]],["contacts","Rubrica","I nomi dei tuoi contatti, in sola lettura.",["ICLOUD_CONTACTS"]],["notifications","Notifiche","Avvisi sul tuo iPhone.",["WACOPILOT_BARK_DEVICE_KEY"]]];
let plugins=null;
function plainPlugins(items){
  return PLAIN_PLUGINS.map(([id,name,about,names])=>{
    const accounts=items.filter(i=>names.includes(i.name)).map(i=>({id:i.name,name:i.label,connection:i.name}));
    return {id,name,about,state:items.some(i=>names.includes(i.name)&&i.configured)?"on":"missing",accounts,permissions:[],people:null};
  });
}
async function loadV18Connections(){
 const epoch=generation,local=++v18ConnectionEpoch;cancelV18Credential();
 $("v18-connections-status").textContent="Caricamento…";
 try{
  const [data,described]=await Promise.all([call("v18_connections_status"),call("plugins").catch(e=>{if(e.status===401)throw e;return null})]);
  if(!authenticated||epoch!==generation||local!==v18ConnectionEpoch)return;
  const items=Array.isArray(data.services)?data.services:[],ready=data.vault_ready===true;
  plugins=Array.isArray(described?.plugins)?described.plugins:plainPlugins(items);
  $("v18-connections-status").textContent=ready?"":"Archivio cifrato non disponibile. Le modifiche sono bloccate.";
  $("plugins-intro").hidden=!Array.isArray(described?.plugins);
  for(const el of $("plugins-page").querySelectorAll(".own-switch"))el.hidden=Array.isArray(described?.plugins);
  $("plugins-list").replaceChildren();
  $("plugin-add").hidden=!Array.isArray(described?.plugins);
  for(const id of PLUGIN_CARDS)$("plugin-"+id).hidden=!plugins.some(p=>p.id===id);
  for(const p of plugins){
    let top=PLUGIN_CARDS.includes(p.id)?$("plugin-"+p.id).querySelector(".plugin-top"):null;
    if(!top){const card=node("section",null,"plugin");top=node("div",null,"plugin-top");card.append(top);$("plugins-list").append(card)}
    drawPlugin(top,p,items,ready);
  }
  const used=new Set(plugins.flatMap(p=>(p.accounts||[]).map(a=>a.connection)));
  $("v18-connections-list").replaceChildren(...items.filter(i=>!used.has(i.name)||["GEMINI_API_KEY","OPENROUTER_API_KEY"].includes(i.name)).map(item=>renderV18Connection(item,ready)));
  renderGoogle();
 }catch(e){if(epoch===generation&&local===v18ConnectionEpoch)$("v18-connections-status").textContent=e.message;}
}
async function loadPlugins(){await Promise.all([loadV18Connections(),refreshVoice(true)]);await refreshPair()}
function drawPlugin(top,p,items,ready){
  const head=node("div",null,"plugin-head"),name=node("div",null,"plugin-name"),state=node("span",PLUGIN_STATE[p.state]||"","plugin-state "+(p.state||""));
  name.append(node("h2",p.name),node("p",p.about||"","muted"));head.append(name,state);
  const save=async change=>{
    const d=await call("plugins_save",{id:p.id,...change}),fresh=d.plugins?.find(x=>x.id===p.id);
    if(!fresh)throw Error("Non salvato: ricarica la pagina.");
    plugins=d.plugins;drawPlugin(top,fresh,items,ready);renderGoogle();
  };
  const lines=node("div",null,"lines");
  for(const [n,perm] of (p.permissions||[]).entries()){
    const line=node("div",null,"line"),label=node("label",perm.label),pick=node("select");
    pick.id="permission-"+p.id+"-"+n;label.htmlFor=pick.id;
    pick.replaceChildren(...(perm.options||[]).map(o=>{const e=node("option",o.label);e.value=o.value;return e}));pick.value=perm.value;pick.disabled=p.state==="missing"&&!p.api&&!p.chatgpt;
    pick.onchange=()=>manage(pick,async()=>{try{await save({permissions:{[perm.key]:pick.value}})}catch(e){pick.value=perm.value;throw e}});
    line.append(label,pick);lines.append(line);
  }
  const parts=[head];
  if(lines.childElementCount)parts.push(lines);
  if(p.people)parts.push(pluginPeople(p,save));
  if(p.api)parts.push(...apiParts(p.api));
  if(Array.isArray(p.apps))parts.push(...appParts(p.apps,ready));
  if(p.chatgpt)parts.push(...chatgptParts(p.chatgpt));
  if(p.extension)parts.push(...extensionParts(p,p.extension,ready));
  for(const account of p.accounts||[]){
    const item=items.find(i=>i.name===account.connection);if(!item)continue;
    const box=node("details",null,"fold"),sum=node("summary",account.name);
    sum.append(node("span",account.state?PLUGIN_STATE[account.state]:item.configured?"Collegato":"Da collegare","plugin-state "+(account.state||(item.configured?"on":"missing"))));
    box.append(sum);
    if(item.name==="GOOGLE_OAUTH")box.append(node("div",null,"google-link"));
    box.append(renderV18Connection(item,ready));parts.push(box);
  }
  top.replaceChildren(...parts);
}
// Who the permissions hold for: everyone Ghost already writes to, or a list of names.
function pluginPeople(p,save){
  const box=node("div",null,"plugin-people"),chosen=Array.isArray(p.people.value)?p.people.value:null;
  if(p.people.can_be_known){
    const line=node("div",null,"line"),label=node("label","Con chi"),pick=node("select");pick.id="people-"+p.id;label.htmlFor=pick.id;
    for(const [value,text] of [["known","Tutti quelli a cui Ghost scrive"],["list","Solo chi scelgo"]]){const e=node("option",text);e.value=value;pick.append(e)}
    pick.value=chosen?"list":"known";pick.onchange=()=>manage(pick,()=>save({people:pick.value==="known"?"known":[]}));
    line.append(label,pick);box.append(line);
  }
  if(!chosen)return box;
  const names=node("div",null,"chips"),find=node("input"),found=node("div",null,"voice-candidates");
  names.append(...chosen.map(jid=>{const n=p.people.names?.[jid]||nameOf(jid),b=action(n+" ×",()=>save({people:chosen.filter(x=>x!==jid)}));b.setAttribute("aria-label","Togli "+n);return b}));
  if(!chosen.length)names.append(node("p","Nessuno: per ora il plugin vale solo per te.","muted"));
  find.placeholder="Aggiungi una persona";find.autocomplete="off";find.setAttribute("aria-label","Aggiungi una persona a "+p.name);
  find.oninput=()=>found.replaceChildren(...peopleNamed(find.value).filter(c=>!chosen.includes(c.jid)).map(c=>{const b=action("",()=>save({people:[...chosen,c.jid]}));b.className="contact";b.append(avatar(c.name),node("strong",c.name));return b}));
  box.append(names,find,found);return box;
}
// The apps the owner added by their MCP address. Address and key are never sent back here.
function appParts(apps,ready){
  const parts=[];
  for(const app of apps){
    const box=node("details",null,"fold"),sum=node("summary",app.name),buttons=node("div",null,"actions");
    sum.append(node("span","Collegata","plugin-state on"));
    const off=action("Togli",async()=>{if(!window.confirm("Ghost non userà più "+app.name+" e dimenticherà la chiave. Togliere l’app?"))return;await call("apps_remove",{id:app.id,confirmed:true});await loadV18Connections();notice("App tolta.")});
    off.className="quiet";off.disabled=!ready;off.setAttribute("aria-label","Togli "+app.name);buttons.append(off);
    box.append(sum,node("p",app.host+(app.actions===null?" · le app che colleghi nel tuo account Composio":" · "+(app.actions===1?"1 azione":app.actions+" azioni")),"muted"),buttons);parts.push(box);
  }
  const box=node("details",null,"fold"),form=node("form",null,"connection-card-form"),actions=node("div",null,"connection-card-actions"),save=node("button","Aggiungi","primary");
  const field=(text,type,max,hint)=>{const label=node("label",text),input=node("input");input.type=type;input.maxLength=max;input.placeholder=hint;input.autocomplete="off";input.spellcheck=false;input.autocapitalize="off";label.append(input);form.append(label);return input};
  const name=field("Nome","text",40,"Per esempio Todoist"),url=field("Indirizzo MCP","url",2048,"https://"),key=field("Chiave, se l’app la chiede","password",2000,"Incolla la chiave"),header=field("Intestazione della chiave","text",100,"Authorization");
  name.required=url.required=true;save.type="submit";
  actions.append(save,action("Compila per Composio",()=>{name.value="Composio";url.value="https://connect.composio.dev/mcp";header.value="x-consumer-api-key";key.focus()}));
  form.append(node("p","Indirizzo e chiave sono nelle istruzioni dell’app. Con Composio ne colleghi tante insieme dal suo sito, ma Composio può conservare fino a un anno i dati che passano. Per posta e calendario Ghost usa i suoi plugin.","muted"),actions);
  const feedback=node("p","","connection-feedback");feedback.setAttribute("role","status");form.append(feedback);
  if(!ready)for(const e of form.querySelectorAll("input,button"))e.disabled=true;
  // The key leaves the page at once; the rest stays, to correct what was wrong.
  form.addEventListener("submit",e=>{e.preventDefault();void manage(save,async()=>{
    const app={name:name.value.trim(),url:url.value.trim(),key:key.value.trim(),header:header.value.trim()};
    key.value="";feedback.classList.remove("warn");feedback.textContent="Chiedo all’app che cosa sa fare…";
    try{await call("apps_add",app,90000)}catch(e){feedback.textContent=e.message;feedback.classList.add("warn");return}finally{app.key=""}
    await loadV18Connections();notice("App aggiunta. Chiedi a Ghost di usarla, nella chat con te.");
  })});
  box.append(node("summary","Aggiungi MCP"),form);parts.push(box);return parts;
}
// A plugin with its own code: what it needs, what went wrong, what it does and how to take it away.
function extensionParts(p,x,ready){
  const parts=[],fold=name=>{const box=node("details",null,"fold");box.append(node("summary",name));parts.push(box);return box};
  if(x.missing)parts.push(node("p","Per funzionare gli manca un’impostazione.","muted warn"));
  if(x.error)parts.push(node("p",(x.stopped?"Si è fermato dopo troppi errori di fila: spegnilo e riaccendilo per farlo riprovare. ":"")+"Ultimo errore, "+fmt(x.error_at)+": "+(x.error.startsWith("stopped:")?"l’ho fermato, perché era troppo lento o usava troppa memoria":x.error),"muted warn"));
  if(x.waits)parts.push(node("p","Finché non può leggere i messaggi non parte da solo: scegli quali con «Legge i messaggi».","muted warn"));
  if(x.settings.length){
    const box=fold("Impostazioni"),form=node("form",null,"connection-card-form"),save=node("button","Salva","primary"),buttons=node("div",null,"connection-card-actions"),feedback=node("p","","connection-feedback"),fields=[];
    box.open=x.missing;feedback.setAttribute("role","status");save.type="submit";buttons.append(save);
    for(const s of x.settings){
      const label=node("label",s.label+(s.optional?", facoltativo":"")),field=node(s.type==="choice"?"select":"input");
      if(s.type==="choice"){field.append(...(s.value?[]:[""]).concat(s.options).map(o=>{const e=node("option",o||"Scegli");e.value=o;return e}));field.value=s.value||""}
      else if(s.type==="boolean"){field.type="checkbox";field.checked=s.value===true;label.className="check"}
      else{field.type=s.type==="secret"?"password":s.type==="number"?"number":"text";field.autocomplete="off";field.spellcheck=false;field.maxLength=2000;
        if(s.type==="number")field.step="any";if(s.type==="secret"){field.disabled=!ready;field.placeholder=s.configured?"Salvata: scrivi per cambiarla":"Incolla la chiave"}else field.value=s.value??""}
      if(s.type==="boolean")label.prepend(field," ");else label.append(field);
      form.append(label);if(s.help)form.append(node("p",s.help,"muted"));fields.push([s,field]);
    }
    form.append(buttons,feedback);box.append(form);
    form.addEventListener("submit",e=>{e.preventDefault();void manage(save,async()=>{
      const settings={},keys=[];
      for(const [s,field] of fields){
        if(s.type==="secret"){if(field.value.trim())keys.push([s,field.value.trim()]);field.value=""}
        else settings[s.key]=s.type==="boolean"?field.checked:field.value.trim()===""?null:s.type==="number"?Number(field.value):field.value.trim();
      }
      try{
        for(const [s,credential] of keys)await call("v18_connections_save",{name:s.connection,expected_revision:s.revision,disable:false,credential,confirmed:true},50000);
        await call("extension_settings",{id:p.id,settings});
      }catch(e){feedback.textContent=e.message;feedback.classList.add("warn");return}
      await loadV18Connections();notice("Impostazioni salvate.");
    })});
  }
  const about=fold("Informazioni"),buttons=node("div",null,"actions");
  for(const text of extensionFacts(x))about.append(node("p",text,"muted"));
  about.append(node("p","Versione "+x.version+(x.author?", di "+x.author:"")+(x.origin==="community"?", dalla community.":", da un file.")+(x.last_run?" Ultima volta: "+fmt(x.last_run)+".":""),"muted"));
  if(x.homepage){const a=node("a","Pagina del plugin");a.href=x.homepage;a.target="_blank";a.rel="noopener noreferrer";buttons.append(a)}
  const off=action("Togli",async()=>{if(!window.confirm("Ghost toglierà "+p.name+" con le sue impostazioni e i suoi dati. Continuare?"))return;await call("extension_remove",{id:p.id,confirmed:true});await loadV18Connections();notice("Plugin tolto.")});
  off.className="quiet";off.setAttribute("aria-label","Togli "+p.name);buttons.append(off);about.append(buttons);return parts;
}
function extensionFacts(x){
  const out=[];
  if(x.actions.length)out.push("Quando glielo chiedi: "+x.actions.map(a=>a.name+(a.changes?" (dopo il tuo «conferma»)":"")).join(", ")+".");
  if(x.starts.length)out.push("Da solo: "+x.starts.join(", ")+".");
  return out;
}
const extensionAsks=x=>x.asks.length?"Chiede: "+x.asks.map(a=>"«"+a+"»").join(", ")+".":"Non chiede nessun permesso.";
async function installExtension(x,payload){
  const r=await call("extension_install",{...payload,confirmed:true},60000);
  if(r.refused)throw Error("Il plugin non è valido: "+r.refused);
  await loadV18Connections();const mine=plugins.find(p=>p.id===x.id);
  notice(mine?.state==="off"?x.name+" è installato, ma spento: accendilo dalla sua scheda.":x.name+" è installato.");
}
const communityBox=$("plugin-community");
async function loadCommunity(){
  const list=$("plugin-community-list");list.replaceChildren(node("p","Caricamento…","muted"));
  try{
    const found=(await call("extension_catalog",{},60000)).plugins;
    list.replaceChildren(...found.map(x=>{
      const line=node("div",null,"line"),text=node("span",x.name),same=x.installed===x.version;
      for(const t of [x.about,...extensionFacts(x),extensionAsks(x),"Versione "+x.version+(x.author?", di "+x.author:"")])text.append(node("small",t));
      const add=action(same?"Installato":x.installed?"Aggiorna":"Installa",async()=>{await installExtension(x,{community:x.id,at:x.at});await loadCommunity()});
      add.disabled=same;add.setAttribute("aria-label",add.textContent+" "+x.name);line.append(text,add);return line;
    }));
    if(!found.length)list.append(node("p","Per ora non c’è nessun plugin.","muted"));
  }catch(e){list.replaceChildren(node("p",e.message,"muted warn"))}
}
communityBox.addEventListener("toggle",()=>{if(communityBox.open)void loadCommunity()});
$("plugin-files").onchange=async()=>{
  const out=$("plugin-file-check"),files=[...$("plugin-files").files],pick=name=>files.find(f=>f.name===name);
  const say=(text,bad)=>out.replaceChildren(node("p",text,bad?"muted warn":"muted"));
  if(!files.length)return out.replaceChildren();
  if(!pick("plugin.json")||!pick("index.js"))return say("Servono tutti e due i file: plugin.json e index.js.",true);
  if(files.some(f=>f.size>100000))return say("I file sono troppo grandi: il codice può arrivare a 100 KB.",true);
  try{
    const manifest=await pick("plugin.json").text(),code=await pick("index.js").text(),x=await call("extension_check",{manifest});
    if(x.refused)return say("Il plugin non è valido: "+x.refused,true);
    const add=action("Installa "+x.name,async()=>{await installExtension(x,{manifest,code});$("plugin-files").value="";out.replaceChildren()}),buttons=node("div",null,"actions");
    add.className="primary";buttons.append(add);
    out.replaceChildren(node("p",x.about),...[...extensionFacts(x),extensionAsks(x)].map(t=>node("p",t,"muted")),buttons);
  }catch(e){say(e.message,true)}
};
// Ghost for other programs: one key, shown once, and one address that receives what happens.
let apiSecret="";
function apiParts(api){
  const parts=[],create=async()=>{apiSecret=(await call("api_key_create",{confirmed:true})).secret;await loadV18Connections()};
  const fold=(name,state,cls)=>{const box=node("details",null,"fold"),sum=node("summary",name);if(state)sum.append(node("span",state,"plugin-state "+cls));box.append(sum);parts.push(box);return box};
  if(!api.key){const b=action("Crea la chiave",create);b.className="primary";const line=node("div",null,"actions");line.append(b);parts.push(node("p","Per collegare un programma serve una chiave. I permessi qui sopra puoi sceglierli anche prima.","muted"),line);return parts}
  const key=fold("Chiave","Attiva","on"),buttons=node("div",null,"actions");key.open=!!apiSecret;
  if(apiSecret){
    const label=node("label","Copiala ora: non sarà mostrata di nuovo"),field=node("input");field.readOnly=true;field.autocomplete="off";field.spellcheck=false;field.value=apiSecret;field.onfocus=()=>field.select();
    label.append(field);key.append(label);buttons.append(action("Copia",async()=>{await navigator.clipboard.writeText(field.value);notice("Chiave copiata.")}));
  }else key.append(node("p","Creata il "+fmt(api.created)+".","muted"));
  buttons.append(action("Crea una chiave nuova",async()=>{if(window.confirm("La chiave di adesso smette subito di funzionare. Continuare?"))await create()}));
  const off=action("Elimina",async()=>{if(!window.confirm("I programmi collegati non potranno più usare Ghost. Eliminare la chiave?"))return;await call("api_key_remove",{confirmed:true});apiSecret="";await loadV18Connections()});off.className="quiet";buttons.append(off);key.append(buttons);
  const last=api.last,news=fold("Avvisi",api.events_url?last?.ok===false?"Da controllare":"Attivi":"Da collegare",api.events_url?last?.ok===false?"attention":"on":"missing");
  const form=node("form",null,"connection-card-form"),label=node("label","Indirizzo che riceve gli avvisi"),url=node("input"),actions=node("div",null,"connection-card-actions"),save=node("button","Salva","primary");
  url.type="url";url.maxLength=2048;url.autocomplete="off";url.placeholder="https://";url.defaultValue=api.events_url||"";label.append(url);save.type="submit";actions.append(save);
  if(api.events_url)actions.append(action("Manda una prova",async()=>{const r=await call("api_events_test");await loadV18Connections();notice(r.last?.ok?"Avviso di prova ricevuto.":"L’indirizzo non ha accettato la prova.")}));
  form.append(label,node("p","Lo trovi nel nodo Webhook di n8n, Zapier o Make. Ghost avvisa quando arriva un messaggio, quando risponde, quando serve una tua decisione e quando finisce una sua telefonata.","muted"),actions);
  if(last)form.append(node("p",last.ok?"Ultimo esito: ricevuto, "+fmt(last.at)+".":"Ultimo esito, "+fmt(last.at)+": "+(last.status?"l’indirizzo ha risposto con l’errore "+last.status+".":"l’indirizzo non risponde.")+" Ghost riprova per un giorno.",last.ok?"muted":"muted warn"));
  form.addEventListener("submit",e=>{e.preventDefault();void manage(save,async()=>{const to=url.value.trim();await call("api_events_save",{url:to});await loadV18Connections();notice(to?"Indirizzo salvato.":"Avvisi spenti.")})});
  news.append(form);
  const how=fold("Come si usa"),base=window.location.origin+"/api/v1",lines=node("div",null,"lines");
  how.append(node("p","In ogni richiesta metti l’intestazione Authorization con valore Bearer, uno spazio e la chiave.","muted"));
  for(const [name,text] of [["Prova il collegamento","GET "+base],["Manda un messaggio","POST "+base+"/messages\n{\"to\":\"393331234567\",\"text\":\"Ciao\"}"],["Scrivi a te stesso","POST "+base+"/messages\n{\"to\":\"me\",\"text\":\"Fatto\"}"],["Leggi le chat","GET "+base+"/chats"],["Leggi una chat","GET "+base+"/messages?chat=393331234567"],["Leggi le memorie","GET "+base+"/memories"]])lines.append(apiExample(name,text));
  how.append(lines);return parts;
}
function apiExample(name,text){const box=node("div",null,"api-example");box.append(node("span",name),node("code",text));return box}
// ChatGPT sends the owner here with its request: the yes is given in the card, inside the session.
let chatgptRequest="";
function chatgptParts(link){
  const parts=[],buttons=node("div",null,"actions");
  if(chatgptRequest){
    const reply=allow=>async()=>{
      const request=chatgptRequest;chatgptRequest="";
      const to=new URL((await call("chatgpt_answer",{request,allow}).catch(async e=>{await loadV18Connections();throw e})).to);
      if(to.origin!=="https://chatgpt.com")throw Error("Indirizzo di ChatGPT non valido");
      window.location.assign(to.href);
    };
    const yes=action("Consenti",reply(true));yes.className="primary chatgpt-yes";buttons.append(yes,action("Rifiuta",reply(false)));
    return [node("p","ChatGPT chiede di usare Ghost. Consenti solo se hai appena premuto Collega in ChatGPT."),buttons];
  }
  if(link.linked){
    const off=action("Scollega",async()=>{if(!window.confirm("ChatGPT non potrà più usare Ghost. Scollegare?"))return;await call("chatgpt_forget",{confirmed:true});await loadV18Connections()});
    buttons.append(off);return [node("p","Collegato dal "+fmt(link.since)+".","muted"),buttons];
  }
  if(!link.address)return parts;
  const label=node("label","Indirizzo da incollare in ChatGPT"),field=node("input");field.readOnly=true;field.value=link.address;field.onfocus=()=>field.select();label.append(field);
  buttons.append(action("Copia",async()=>{await navigator.clipboard.writeText(link.address);notice("Indirizzo copiato.")}));
  const open=node("a","Apri ChatGPT");open.href="https://chatgpt.com/plugins";open.target="_blank";open.rel="noopener";buttons.className="connection-card-actions";buttons.append(open);
  parts.push(label,node("p","In ChatGPT sul web apri Plugin, premi + e aggiungi un server MCP con questo indirizzo e accesso OAuth. Poi torni qui a dare il consenso.","muted"),buttons);
  return parts;
}
// Google asks for its own consent after the client is saved.
function renderGoogle(){
  const g=voiceSettings?.google_calendar;
  for(const box of $("plugins-page").querySelectorAll(".google-link")){
    box.replaceChildren(node("p",googleSummary(g),"muted"));
    if(!g?.configured)continue;
    const linked=g.connected||g.mail,buttons=node("div",null,"actions");
    if(!(g.connected&&g.mail)||g.mail_failing)buttons.append(action(linked?"Collega di nuovo Google":"Collega Google",async()=>{
      const grant=await voiceCall("voice_google_connect");
      if(grant.status!=="consent_required")throw Error("Configura prima OAuth Google.");
      const url=new URL(grant.authorization_url);if(url.origin!=="https://accounts.google.com")throw Error("Indirizzo OAuth non valido");
      window.location.assign(url.href);
    }));
    if(linked)buttons.append(action("Scollega Google",async()=>{
      if(!window.confirm("Ghost non leggerà più disponibilità e posta. Scollegare?"))return;
      await voiceCall("voice_google_disconnect");await refreshVoice(false);
    }));
    box.append(buttons);
  }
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

let favorites=[];
async function loadFavorites(){const v=await call("favorites");favorites=Array.isArray(v)?v:[]}

const SETTING_AREAS=["ghost","voice","security","advanced"];
let selectedSetting="ghost";
async function showSettingsArea(area){
  const next=SETTING_AREAS.includes(area)?area:selectedSetting;
  selectedSetting=next;
  for(const name of SETTING_AREAS){
    const active=name===next;
    $("setting-"+name).hidden=!active;
    $("settings-"+name+"-open").classList.toggle("active",active);
    $("settings-"+name+"-open").setAttribute("aria-pressed",String(active));
  }
  if(next==="advanced")await loadModelSettings();
  if(next==="ghost"||next==="advanced")await refreshToday();
  if(next==="security")await loadAccountSettings();
  if(next==="voice")await refreshVoice(true);
}
for(const name of SETTING_AREAS)$("settings-"+name+"-open").onclick=()=>manage($("settings-"+name+"-open"),()=>showSettingsArea(name));
$("open-settings").onclick=()=>{showPage("settings",selectedSetting)};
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
for(const id of ["open-memory","learn-memory"])$(id).onclick=()=>manage($(id),async()=>{leavePerson();memoryGroup=null;memoryPage=0;showPage("memory");await loadMemory()});
document.addEventListener("keydown",e=>{
  if(!authenticated)return;
  if(e.key==="Escape"){if(!$("call-sheet").hidden)closeCall();else closePanel()}
  else if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==="k"){e.preventDefault();showPage("search");$("universal-query").focus()}
});
submit("universal-form",async()=>{
 const q=$("universal-query").value.trim();const d=await call("universal_search",{query:q});
 const root=$("universal-results");root.replaceChildren();
 const section=(title,rows)=>{if(rows.length)root.append(node("h3",title),...rows)};
 section("Contatti",(d.contacts||[]).map(c=>row(c.name,contactMatchLabel(c),action("Apri",()=>openPerson({...c,jid:c.preferred_chat_jid||c.jid})))));
 section("Messaggi",(d.messages||[]).map(m=>row(m.content||"Allegato",m.timestamp||"",action("Apri chat",()=>openPerson({jid:m.chat_jid,name:m.chat_jid})))));
 section("Trascrizioni",(d.transcripts||[]).map(t=>row(t.text,fmt(t.at_ms/1000),action("Apri telefonata",()=>openTranscript(t.call_id)))));
 section("Memorie",(d.memory||[]).map(m=>row(m.data?.text||"",m.data?.confirmed_by_user?"Confermata":"Da rivedere")));
 const media=d.media?.items||d.media?.results||d.media?.media||[];section("Allegati",Array.isArray(media)?media.map(m=>row(m.filename||m.caption||m.media_type||"Allegato",m.timestamp||"")):[]);
 if(!root.children.length)root.append(node("p","Nessun risultato per «"+q+"».","muted"));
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
     const body=node("span",null,"memory-card-copy");body.append(node("strong",g.name),node("small",g.key===""?"Memorie su di te":g.key.endsWith("@g.us")?"Gruppo":""),node("span",g.pending+" da confermare · "+g.confirmed+" confermate","memory-counts"),node("small","Aggiornata "+fmt(g.updated_ms/1000)));
     card.append(avatar(g.name),body);card.onclick=()=>manage(card,async()=>{const previous=memoryPage;memoryGroup=g;memoryGroupPage=previous;memoryPage=0;try{await loadMemory()}catch(e){memoryGroup=null;memoryPage=previous;throw e}});root.append(card);
   }
   if(!root.children.length)root.append(node("p","Nessun contatto in questa vista.","muted"));return;
 }
 for(const r of d.records||[]){
   const info=r.data||{},el=node("div",null,"voice-record memory-record"),direct=/^(?:[0-9]+@(lid|s\.whatsapp\.net)|[0-9]+(?:-[0-9]+)*@g\.us)$/.test(r.chat_jid||"");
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
       if(window.confirm("Confermi la memoria e autorizzi Ghost a usarla soltanto in questa chat?"))await review("confirm_use",true);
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
     if(!groupChat&&r.kind==="memory"&&info.subject==="owner"&&!info.owner_global)buttons.append(action("Tutte le chat",()=>setScope("global","Autorizzi Ghost a usare questo fatto personale anche con altri contatti e nei gruppi abilitati? Non scegliere questa opzione per informazioni riservate o relative a terzi.")));
   }
   el.append(buttons);root.append(el);
 }
 if(!root.children.length)root.append(node("p",memoryPage?"Nessun risultato in questa pagina.":"Nessuna memoria in questa vista.","muted"));
}
submit("memory-new",async()=>{await call("memory_review_save",{kind:"memory",decision:"save",text:$("memory-new-text").value});$("memory-new-text").value="";await loadMemory()});
let editingProposal=null;
async function executeProposal(p,root){
  editingProposal=p.action_id;
  root.replaceChildren(node("p","Controlla i dati proposti da Ghost. Solo la conferma finale esegue l’azione.","muted"),action("Annulla modifica",async()=>{editingProposal=null;await refreshToday()}));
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
function organizerSettings(v){const s=v?.settings||{};if(!$("only-when-called").disabled)$("only-when-called").checked=s.only_when_called===true;if(organizerDirty)return;$("organizer-reminders").checked=s.reminders_enabled===true;$("organizer-hour").value=s.digest_hour??"";$("organizer-zone").value=s.timezone||"Europe/Rome"}
$("only-when-called").onchange=e=>manage(e.target,async()=>{const on=e.target.checked;try{const d=await call("organizer_configure",{settings:{confirmed_by_user:true,only_when_called:on}});e.target.checked=d.settings.only_when_called===true;notice(on?"Ghost risponde solo se lo chiami.":"Ghost risponde a quello che gli scrivi.")}catch(x){e.target.checked=!on;throw x}});
$("work-cancel").onclick=resetWorkEditor;
submit("work-form",async()=>{const title=$("work-title").value.trim();if(!title)throw Error("Inserisci un titolo.");const stamp=id=>$(id).value?new Date($(id).value).toISOString():null;const args={changes:{title,due_at:stamp("work-due"),remind_at:stamp("work-remind")}};if(editingWork)args.record_id=editingWork;await call("organizer_work_save",args);resetWorkEditor();notice("Impegno salvato.");await refreshToday()});
for(const id of ["organizer-reminders","organizer-hour","organizer-zone"])$(id).addEventListener("input",()=>{organizerDirty=true});
submit("organizer-form",async()=>{const h=$("organizer-hour").value;const d=await call("organizer_configure",{settings:{confirmed_by_user:true,reminders_enabled:$("organizer-reminders").checked,digest_hour:h===""?null:Number(h),timezone:$("organizer-zone").value}});organizerDirty=false;organizerSettings(d);notice("Preferenze promemoria salvate.");await refreshToday()});
// The server writes the Guardian's verdict and its words; the page only shows them.
// An older server sends no summary: that is "unknown", never "all fine".
function guardianView(g){
  const v=g?.summary;if(!v)return {title:"Non disponibile",ok:null,repairs:null,problems:[],urgent:null};
  const problems=v.problems||[],ok=v.level==="ok"?true:["needs_owner","degraded"].includes(v.level)?false:null;
  return {title:v.title||"Stato non disponibile",ok,repairs:typeof v.self_repair==="boolean"?v.self_repair:null,problems,urgent:v.level==="needs_owner"?problems.find(p=>p.owner_must_act)||problems[0]||{title:v.title,text:""}:null};
}
function adaptiveSummary(s,f){
  if(!f||f.state!=="evaluated")return "Valutazione decisionale in attesa";
  return (f.samples||0)+" esiti valutati · "+(f.accuracy==null?"accuratezza non misurata":(100*f.accuracy).toFixed(1)+"% accuracy")+" · nessuna modifica automatica delle regole";
}
const decisionFeedbackLabels={correct:"Corretta",should_reply:"Doveva rispondere",should_skip:"Doveva tacere",should_review:"Doveva chiedermi"};
const decisionKey=r=>r.jid+" "+r.mid;
function personLink(jid,name){const b=action(name||"Conversazione",()=>openPerson({jid,name:name||"Conversazione"}));b.className="link";return b}
const nameOf=jid=>state?.contacts?.find(c=>c.jid===jid)?.name||"Conversazione";
const bodyOf=t=>t?t[0].toUpperCase()+t.slice(1):"";
function resetBoard(){feed=[];talks.clear();feedMore=false;feedFull=null;teaching=null;feedFilter="all";$("learn-more").hidden=true;lessons=null;lessonsShown=3;unsure.clear();$("lessons-panel").hidden=true}
// What Ghost prepared for a chat on "Propone": it is sent from the person's page, never by itself.
const unsure=new Map();
function renderDraft(){
  const box=$("person-draft"),x=selected&&(today?.ready||[]).find(r=>r.jid===selected.jid);
  if(box.querySelector("textarea[data-touched],textarea:focus"))return;
  box.hidden=!x;box.replaceChildren(...(x?[node("h3","Ghost propone"),draftRow(x)]:[]));
}
function draftRow(x){
  const key=decisionKey(x),maybe=unsure.get(key),el=node("div",null,"draft"),controls=node("div",null,"actions"),box=node("textarea");
  box.value=maybe||x.reply||"";box.readOnly=!!maybe;box.rows=2;box.maxLength=5000;box.setAttribute("aria-label","Risposta proposta");
  box.oninput=()=>{box.dataset.touched="1"};
  const send=action("Manda",async()=>{
    const text=box.value.trim();if(!text)throw Error("Scrivi la risposta.");
    const r=await call("reply_send",{jid:x.jid,mid:x.mid,text,confirmed:true},45000);
    // Not confirmed: the text stays readable, but nothing here can send it twice.
    if(!r.accepted)unsure.set(key,text);
    delete box.dataset.touched;el.replaceWith(...(r.accepted?[]:[draftRow(x)]));notice(r.accepted?"Inviato.":"Non so se è partito, quindi non lo rimando. Controlla la chat.");await refreshToday();
  });
  send.className="primary";
  const skip=action("Non serve",async()=>{await call("waiting_skip",{jid:x.jid,mid:x.mid});unsure.delete(key);el.remove();await refreshToday()});skip.className="quiet";
  controls.append(...(maybe?[node("small","Forse non è partito: controlla la chat","warn"),skip]:[send,skip]));
  el.append(bubble(x.incoming||"Allegato","theirs"),box,controls);return el;
}
const LOOP_KIND={unanswered:"Aspetta una tua risposta",silent:"Non ti ha risposto",owed:"Ti deve qualcosa",promise:"Hai detto che lo farai",due:"In scadenza",late:"Scaduto",reminder:"Promemoria",mail:"Email da leggere",birthday:"Compleanno",quiet:"Non vi sentite da un po’",conflict:"Da sistemare in calendario"};
// A thing to do: the circle closes it, the title opens it.
function taskRow({title,who,meta,late,done,open,extra=[],closes="Fatto"}){
  const el=node("div",null,"task"),check=action("",done),text=node("div",null,"task-text"),more=node("div",null,"task-more");
  check.className="task-check";check.title=closes;check.setAttribute("aria-label",closes+": "+title);
  if(open){const b=action(title,open);b.className="link";text.append(b)}else text.append(node("strong",title));
  text.append(node("small",[who,meta].filter(Boolean).join(" · "),late?"warn":""));
  more.append(...extra);el.append(check,text,more);return el;
}
function loopRow(x){
  return taskRow({title:x.title||LOOP_KIND[x.kind]||"Aperto",who:x.person,late:x.kind==="late",
    meta:[LOOP_KIND[x.kind],x.at?ago(new Date(x.at)/1000):"",x.state==="told"?"Ghost te ne ha parlato":""].filter(Boolean).join(" · "),
    done:async()=>{await call("open_loop_done",{key:x.key});await refreshToday()},
    open:x.chat_jid?()=>openPerson({jid:x.chat_jid,name:x.person}):null,
    extra:[action("Lascia perdere",async()=>{await call("open_loop_dismiss",{key:x.key});await refreshToday()})]});
}
function workRow(w){
  const at=v=>fmt(new Date(v)/1000),d=w.data||{},proposed=d.state==="proposed";
  const update=async state=>{await call("organizer_work_save",{record_id:w.record_id,changes:{state}});if(editingWork===w.record_id)resetWorkEditor();await refreshToday()};
  const el=taskRow({title:d.title||"Impegno",meta:[{waiting:"In attesa",snoozed:"Rinviato",proposed:"Ghost l’ha sentito in chat"}[d.state],d.due_at&&"Entro "+at(d.due_at),d.remind_at&&(d.repeat?"Si ripete, prossimo ":"Promemoria ")+at(d.remind_at)].filter(Boolean).join(" · "),
    late:!!d.due_at&&new Date(d.due_at)<new Date(),closes:d.repeat?"Non ripetere più":"Fatto",done:async()=>{await update("done");if(d.repeat)notice("Non te lo ricordo più.")},open:()=>editWork(w),
    extra:proposed?[action("Tieni",()=>update("open")),action("Scarta",()=>update("skip"))]:[]});
  return el;
}
function proposalRow(p){
  const el=row(p.proposal?.summary||"Proposta da esaminare",p.state==="approved"?"Approvata, non eseguita":p.state==="unknown"?"Esito da verificare, non ripetere":"In attesa");
  if(p.proposal?.evidence)el.append(node("small",p.proposal.evidence));
  if(p.state==="pending"||p.state==="approved"){const detail=node("div");el.append(action("Controlla e conferma",()=>executeProposal(p,detail)),detail);if(p.state==="pending")el.append(action("Rifiuta",async()=>{await call("today_proposal_review",{call_id:p.call_id,action_id:p.action_id,decision:"rejected"});await refreshToday()}));}
  return el;
}
// Ghost's state in one sentence, a few numbers, and the facts that say whether it is well.
function renderHealth(){
  const h=today?.autopilot_health,people=state?.contacts||[],alone=people.filter(c=>c.level==="risponde").length,asks=people.filter(c=>c.level==="propone").length;
  const chats=n=>n+(n===1?" chat":" chat");
  $("ghost-now").textContent=!state?"Un momento…":state.paused?"Ghost è in pausa":alone?"Ghost risponde da solo in "+chats(alone):asks?"Ghost propone le risposte in "+chats(asks):"Ghost osserva e impara";
  const week=(lessons?.weeks||[]).find(w=>w.weeks_ago===0&&w.sent>0);
  const stat=(value,name,go)=>{const b=action("",go);b.className="stat";b.append(node("strong",value),node("span",name));return b};
  $("ghost-stats").replaceChildren(stat(h?String(h.accepted):"—","messaggi in 24 ore",()=>showPage("learn")),stat(week?Math.round(100*week.corrected/week.sent)+"%":"—","corretti da te in 7 giorni",()=>showPage("learn")),stat(state?String(asks):"—","chat in cui propone",()=>showPage("people")));
  const line=(name,ok,text)=>{const el=node("p",null,ok===null?"":ok?"good":"warn");el.append(node("span",name),node("span",text));return el};
  const g=guardianView(today?.guardian),b=state?.backup,rows=[];
  if(state)rows.push(line("WhatsApp",!!state.whatsapp,state.whatsapp?"Connesso":"Non connesso"));
  const repairs=(today?.guardian?.runtime?.restarts||[]).slice().sort((a,b)=>b-a);
  if(today)rows.push(...g.problems.map(p=>node("small",[p.title,p.text].filter(Boolean).join(": "))),line("Si ripara da solo",g.repairs?true:g.repairs===false?false:null,g.repairs?"Attivo":g.repairs===false?"Spento":"Non disponibile"),line("Ultima riparazione",null,repairs.length?"Riavvio "+ago(repairs[0]):"Nessuna"));
  const cause=Object.entries(h?.reasons||{}).filter(([k])=>/^(provider_|media_(?!unavailable)|ingestion_not_observed$|document_extraction_failed$|persistent_queue_full$)/.test(k)).sort((a,b)=>b[1]-a[1])[0]?.[0];
  if(h)rows.push(line("Errori in 24 ore",!h.technical_failures,h.technical_failures?h.technical_failures+(cause?" · "+decisionReason(cause):""):"Nessuno"));
  if(state)rows.push(line("Ultimo backup",b?b.ok===true:null,b?.ok?ago(b.at):b?"Non riuscito":"Non ancora verificato"));
  if(b?.history)rows.push(line("Storico delle copie",b.history.at?b.history.fresh:null,b.history.at?b.history.place+" · "+ago(b.history.at):"Nessuna ancora"));
  const urgent=g.urgent||(state&&!state.whatsapp?{title:"WhatsApp non è connesso",text:"Ghost non riceve e non scrive finché non si ricollega."}:null);
  // The QR lives among the plugins: whoever reads that WhatsApp is off gets there in one tap.
  const link=action("Collega WhatsApp",()=>{showPage("plugins");const fold=$("voice-pair").closest("details");fold.open=true;fold.scrollIntoView({block:"center"})});
  $("today-alert").hidden=!urgent;$("today-alert").replaceChildren(...(urgent?[node("strong",urgent.title),node("p",urgent.text),...(state&&!state.whatsapp?[link]:[])]:[]));
  // The Guardian's verdict leads; without it only a real fault may speak, never "all fine".
  const down=!!state&&!state.whatsapp,bad=down||g.ok===false||(g.ok===null&&h?.technical_failures>0);
  const verdict=node("div",null,"verdict "+(bad?"warn":g.ok?"good":""));
  verdict.append(node("strong",down?"WhatsApp non è connesso":g.ok!==null?g.title:h?.technical_failures?"Qualche errore":"Controllo non disponibile"),node("small","Ghost adesso"));
  const more=action("Vedi i dettagli",()=>showPage("settings","advanced"));more.className="quiet";
  $("today-status").replaceChildren(verdict,...rows,more);
  const word=verdict.children[0].textContent;$("today-health").textContent=word;$("today-health").className=bad?"warn":"";
}
let todayBusy=false;
async function refreshToday(){
  if(todayBusy||!authenticated)return;todayBusy=true;
  const epoch=generation;
  try{
    const [d,open]=await Promise.all([voiceCall("today"),call("open_loops").catch(()=>null)]);
    if(epoch!==generation||!authenticated)return;
    today=d;
    await Promise.allSettled([loadFavorites(),loadLessons(),view==="learn"?loadFeed():null]);
    if(epoch!==generation||!authenticated)return;
    renderHealth();
    const fill=(id,rows,empty)=>$(id).replaceChildren(...(rows.length||!empty?rows:[node("p",empty,"muted")]));
    renderDraft();
    organizerSettings(d.organizer);
    const loops=(open?.loops||[]).filter(x=>x.state!=="dismissed"&&x.kind!=="unanswered"),inLoops=new Set(loops.map(x=>x.work_id));
    fill("open-loop-list",loops.map(loopRow));
    const work=(d.work||[]).filter(w=>!inLoops.has(w.record_id));
    fill("today-work",work.map(workRow),loops.length?"":open?"Niente in sospeso.":"Elenco non disponibile. Riprova tra poco.");
    fill("today-call-list",(d.calls||[]).map(c=>row(callerName(c),[c.direction==="inbound"?"Ti ha chiamato":"Chiamata da Ghost",voiceLabels[c.state]||c.state,ago(c.created)].join(" · "),action("Apri",()=>openTranscript(c.id)))),"Nessuna telefonata oggi.");
    const proposals=d.pending?.actions||[];
    if(!editingProposal){$("proposals-panel").hidden=!proposals.length;fill("today-proposals",proposals.map(proposalRow))}
    const meter=d.provider_usage?.provider_meter?.by_model_kind,sum=k=>meter.reduce((a,v)=>a+v[k],0).toLocaleString("it-IT");
    fill("today-integrations",[row("Guardian",guardianView(d.guardian).title+(d.guardian?.runtime?.restarts?.length?" · ultimo riavvio automatico "+fmt(Math.max(...d.guardian.runtime.restarts)):"")),row("Uso dell’AI",meter?`${sum("requests")} richieste · ${sum("input_tokens")} token letti · ${meter.reduce((a,v)=>a+v.output_tokens+v.thinking_tokens,0).toLocaleString("it-IT")} scritti · non è una fattura`:"Dati non disponibili"),row("Decisioni, ultimi 30 giorni",d.decision_usage?`${d.decision_usage.requests} richieste · ${Number(d.decision_usage.estimated_usd||0).toFixed(3)} USD stimati`:"Dati non disponibili"),row("Valutazioni",adaptiveSummary(d.system1,d.adaptive_feedback))]);
  }finally{todayBusy=false}
}
// What Ghost understood from the owner's corrections. The server calls its side `bea`. An older server does not know the
// action, so without an answer the block stays hidden.
let lessons=null,lessonsShown=3;
function lessonsTrend(weeks){
  const week=n=>(weeks||[]).find(w=>w.weeks_ago===n&&w.sent>0),share=w=>w.corrected+" su "+w.sent+" ("+Math.round(100*w.corrected/w.sent)+"%)",now=week(0),before=week(1);
  return [now&&"Messaggi di Ghost che hai corretto negli ultimi 7 giorni: "+share(now)+".",before&&"Nei 7 giorni prima: "+share(before)+"."].filter(Boolean).join(" ");
}
function lessonRow(x){
  const el=node("article",null,"entry"),head=node("div",null,"entry-head"),more=node("details"),t=x.lesson||"Hai corretto questo messaggio";
  head.append(personLink(x.jid,x.name),node("time",ago(x.at_ms/1000)));
  more.append(node("summary","Prima e dopo"));
  if(x.incoming)more.append(bubble(x.incoming,"theirs"));
  more.append(node("small",x.kind==="own_words"?"Ghost proponeva":"Ghost","who"),x.bea?bubble(x.bea,"mine"):node("p","Non aveva risposto","muted who"),node("small","Tu","who"),x.owner?bubble(x.owner,"mine"):node("p","Hai eliminato il messaggio","muted who"));
  const no=action("Non è così",async()=>{const r=await call("correction_forget",{jid:x.jid,id:x.id});await loadLessons();notice(r.forgotten?"Ghost non ne terrà più conto.":"Questa lezione non c’era già più.")});no.className="quiet";
  const line=node("div",null,"lesson");line.append(node("p",bodyOf(t)),no);
  el.append(head,line,more);return el;
}
function renderLessons(){
  const items=lessons?.items||[];
  $("lessons-panel").hidden=!lessons;$("lessons-trend").textContent=lessonsTrend(lessons?.weeks);
  $("lessons").replaceChildren(...(items.length?items.slice(0,lessonsShown).map(lessonRow):[node("p","Quando correggi un messaggio di Ghost, qui trovi cosa ha capito.","muted")]));
  $("lessons-more").hidden=items.length<=lessonsShown;
}
async function loadLessons(){
  const epoch=generation,d=await call("corrections").catch(()=>null);
  if(epoch!==generation||!authenticated)return;
  // Unchanged: leave the page alone, so an open "Prima e dopo" stays open.
  if(d&&JSON.stringify(d)===JSON.stringify(lessons))return;
  lessons=Array.isArray(d?.items)?d:null;renderLessons();
}
$("lessons-more").onclick=()=>{lessonsShown=Infinity;renderLessons()};
// The feed: what Ghost wrote, proposed or left unanswered. Two judgements each: was the choice
// right, and what would the owner have written. An older server knows only the first one.
let feed=[],feedMore=false,feedFull=null,feedFilter="all",teaching=null,feedBusy=false;
const FILTERS={all:"Tutto",wrote:"Ha scritto",silent:"Non ha scritto",taught:"Corretti da te"};
const wrote=x=>x.state==="accepted"||x.state==="sent";
const feedShows=x=>feedFilter==="wrote"?wrote(x):feedFilter==="silent"?!wrote(x):feedFilter==="taught"?!!x.taught||!!x.feedback&&x.feedback!=="correct":true;
function olderFeed(){
  const seen=new Map((today?.recent_decisions||[]).map(r=>[decisionKey(r),r]));
  const said=(today?.actual_auto_replies?.items||[]).map(r=>{const d=seen.get(decisionKey(r));seen.delete(decisionKey(r));return {...d,jid:r.jid,mid:r.mid,name:r.name,bea:r.kind==="sticker"?"Sticker":r.reply||"Reazione",state:"accepted",reason:d?.reason,at_ms:r.at*1000}});
  return [...said,...[...seen.values()].map(d=>({...d,bea:"",at_ms:d.at*1000}))].sort((a,b)=>b.at_ms-a.at_ms);
}
async function loadFeed(more=false){
  if(feedBusy||teaching&&!more)return;feedBusy=true;const epoch=generation;
  try{
    const last=feed.at(-1),args=more?{limit:30,before_ms:last?.event_updated_ms}:{limit:Math.min(100,Math.max(30,feed.length))};
    const d=await call("decisions",args).catch(e=>{if(e.status===401)throw e;return null});
    if(epoch!==generation||!authenticated)return;
    feedFull=Array.isArray(d?.items);
    $("learn-intro").textContent=feedFull?"Digli se ha scelto bene e come avresti risposto tu. Lo usa dalla risposta successiva.":"Digli se ha scelto bene.";
    if(feedFull){feed=more?[...feed,...d.items]:d.items;feedMore=!!d.more}else{feed=olderFeed();feedMore=false}
    if(!teaching||more)renderFeed();
  }finally{feedBusy=false}
}
function renderFeed(){
  paintCorrection();
  $("learn-filter").replaceChildren(...Object.entries(FILTERS).map(([key,name])=>{const b=node("button",name,feedFilter===key?"active":"");b.type="button";b.setAttribute("aria-pressed",String(feedFilter===key));b.onclick=()=>{feedFilter=key;teaching=null;renderFeed()};return b}));
  const list=feed.filter(feedShows);
  $("learn-feed").replaceChildren(...(list.length?list.map(feedRow):[node("p",feed.length?"Niente in questo elenco.":"Qui compare ogni messaggio che Ghost scrive o decide di non scrivere.","muted")]));
  $("learn-more").hidden=!feedMore;
}
function feedRow(x){
  const el=node("article",null,"said"),head=node("div",null,"entry-head"),body=node("div",null,"said-body"),name=x.name||nameOf(x.jid);
  head.append(personLink(x.jid,name));
  const how=x.reason==="started_by_bea"?"ha scritto per primo":x.state==="draft_ready"?"proposta, non inviata":"";if(how)head.append(node("small",how));
  head.append(node("time",ago(x.at_ms/1000)));
  const said=node("div",null,"talk");paintTalk(x,said);body.append(said);
  if(x.taught?.answer)body.append(node("small","Tu avresti risposto","who"),bubble(x.taught.answer,"mine yours"));
  if(x.taught?.note)body.append(node("small",(x.taught.everywhere?"Regola per tutti: ":"Regola per questa chat: ")+x.taught.note,"who"));
  if(teaching===decisionKey(x))body.append(teachForm(x));else if(x.reviewable||x.feedback||x.taught)body.append(judge(x));else if(LEARN_CLOSED[x.closed])body.append(closedNote(x));
  el.append(avatar(name),head,body);return el;
}
// The conversation around the decision: what came before, the message Ghost decided on with
// what it did, and how it went on. More of it is drawn in place, so nothing typed is lost.
const talks=new Map();
function paintTalk(x,box){
  const c=talks.get(decisionKey(x))||x.context,spot=node("div",null,"spot"),rows=[];
  const line=m=>{const mine=m.who!=="contact",el=bubble(messageWords(m),mine?"mine":"theirs");el.append(node("small",[{bea:"Ghost",asked:"Ghost, su tua richiesta",owner:"Tu"}[m.who],fmt(m.at_ms/1000)].filter(Boolean).join(" · ")));return el};
  const more=(name,side)=>{const b=action(name,async()=>{
    const d=await call("decision_context",{jid:x.jid,mid:x.mid,before:c.before.length+(side==="before"?10:0),after:c.after.length+(side==="after"?10:0)});
    talks.set(decisionKey(x),d);paintTalk(x,box);
  });b.className="quiet";return b};
  const target=[x.incoming||x.media?bubble(messageWords({text:x.incoming,media:x.media}),"theirs"):node("p","Messaggio non disponibile","muted who")];
  const did=x.bea?[node("small",wrote(x)?"Ghost ha risposto":"Ghost proponeva","who"),bubble(x.bea,"mine")]:[node("p",[wrote(x)?"":"Ghost non ha risposto",decisionReason(x.reason)].filter(Boolean).join(" · "),"muted who")];
  if(c){
    // Messages that arrived before Ghost's answer stay in front of it.
    const first=c.after.findIndex(m=>m.answer),waited=first<0?[]:c.after.slice(0,first),then=c.after.slice(first<0?0:first).filter(m=>!m.answer);
    if(c.earlier)rows.push(more("Mostra messaggi precedenti","before"));
    rows.push(...c.before.map(line));spot.append(node("small","Ghost ha deciso qui"),...target,...waited.map(line),...did);rows.push(spot,...then.map(line));
    if(c.later)rows.push(more("Mostra messaggi successivi","after"));
    if(!c.after.some(m=>!m.answer))rows.push(node("p","Dopo non c’è nessun altro messaggio.","muted who"));
  }else rows.push(...target,...did);
  box.replaceChildren(...rows);
}
async function saveChoice(x,label){
  await call("decision_feedback_save",{jid:x.jid,mid:x.mid,event_updated_ms:x.event_updated_ms,label});
  x.feedback=label==="remove"?null:label;
}
// Why a message has no buttons, and where to change it.
const LEARN_CLOSED={learning_off:"Non puoi correggerlo: in questa chat è spento «Impara il mio modo di scrivere qui».",suspended:"Non puoi correggerlo: in questa chat i permessi di Ghost sono sospesi."};
function closedNote(x){const el=node("div",null,"rate");el.append(node("small",LEARN_CLOSED[x.closed]),action("Apri la scheda",()=>openPerson({jid:x.jid,name:x.name||nameOf(x.jid)})));return el}
function judge(x){
  const el=node("div",null,"rate"),mark=(b,on)=>{b.classList.toggle("active",on);b.setAttribute("aria-pressed",String(on));return b};
  const right=x.feedback==="correct",wrong=!!x.feedback&&!right;
  el.append(mark(action("Giusto",async()=>{await saveChoice(x,right?"remove":"correct");renderFeed()}),right&&!x.taught?.answer),
    mark(action("Sbagliato",()=>{teaching=decisionKey(x);renderFeed()}),wrong||!!x.taught?.answer));
  if(feedFull)el.append(action(x.taught?"Modifica la tua risposta":"Io avrei risposto così",()=>{teaching=decisionKey(x);renderFeed()}));
  if(wrong)el.append(node("small",decisionFeedbackLabels[x.feedback]||""));
  return el;
}
function teachForm(x){
  const form=node("form",null,"teach"),chips=node("div",null,"chips"),write=node("div"),answer=node("textarea"),note=node("input"),all=node("input"),everywhere=node("label",null,"check");
  // The same words to the owner, the labels the server measures.
  const options=wrote(x)||x.state==="draft_ready"?[["correct","Rispondere, ma in un altro modo"],["should_skip","Non rispondere"],["should_review","Chiedere a me"]]:[["should_reply","Rispondere"],x.state==="skipped"?["should_review","Chiedere a me"]:["should_skip","Non rispondere"]];
  if(!feedFull&&options[0][0]==="correct")options.shift();
  let choice=options.some(([k])=>k===x.feedback)?x.feedback:options[0][0];
  const paint=()=>{chips.replaceChildren(...options.map(([key,name])=>{const b=node("button",name,choice===key?"active":"");b.type="button";b.setAttribute("aria-pressed",String(choice===key));b.onclick=()=>{choice=key;paint()};return b}));write.hidden=!feedFull||!["correct","should_reply"].includes(choice)};
  answer.value=x.taught?.answer||x.bea||"";answer.rows=3;answer.maxLength=1500;answer.setAttribute("aria-label","Io avrei risposto così");
  note.value=x.taught?.note||"";note.maxLength=400;note.placeholder="Es. non fissare mai un orario senza chiedermelo";note.setAttribute("aria-label","Regola o motivo");
  all.type="checkbox";all.checked=!!x.taught?.everywhere;everywhere.append(all,node("span","La regola vale con tutti"));
  write.append(node("label","Io avrei risposto così"),answer);
  const save=node("button","Insegna a Ghost","primary"),cancel=action("Annulla",()=>{teaching=null;renderFeed()}),buttons=node("div",null,"actions");cancel.className="quiet";buttons.append(save,cancel);
  form.append(node("strong","Che cosa doveva fare?"),chips,write);
  if(feedFull)form.append(node("label","Regola o motivo (facoltativo)"),note,everywhere);
  form.append(buttons);paint();
  form.onsubmit=e=>{e.preventDefault();manage(save,async()=>{
    const words=write.hidden||answer.value.trim()===(x.bea||"").trim()?"":answer.value.trim(),rule=note.value.trim();
    if(choice==="correct"&&!words&&!rule)throw Error("Scrivi come avresti risposto tu, oppure una regola.");
    // The decision moved on while the owner was writing: take the new one, keep the words.
    const again=async e=>{
      const d=feedFull&&e.status!==401?await call("decisions",{limit:100}).catch(()=>null):null,now=d?.items?.find(i=>decisionKey(i)===decisionKey(x));
      if(!now||now.event_updated_ms===x.event_updated_ms)throw e;
      Object.assign(x,now);throw Error("Ghost ha aggiornato questa decisione. Il tuo testo è rimasto: premi di nuovo Insegna a Ghost.");
    };
    if((x.reviewable||x.feedback)&&choice!==x.feedback)await saveChoice(x,choice).catch(again);
    let said="Segnato.";
    if(feedFull&&(words||rule||x.taught)){
      const r=await call("answer_teach",{jid:x.jid,mid:x.mid,event_updated_ms:x.event_updated_ms,answer:words,note:rule,everywhere:!!rule&&all.checked}).catch(again);
      x.taught=words||rule?{answer:words,note:rule,everywhere:!!r.everywhere}:null;
      said=rule&&all.checked&&!r.everywhere?"Ghost la usa solo in questa chat: la regola contiene nomi o numeri.":"Ghost lo usa dalla prossima risposta.";
    }
    teaching=null;renderFeed();notice(said);await loadLessons();
  })};
  return form;
}
$("learn-more").onclick=()=>manage($("learn-more"),()=>loadFeed(true));

$("nav-today").onclick=()=>manage(null,async()=>{showPage("today");await refreshToday()});
$("nav-learn").onclick=()=>showPage("learn");
$("nav-people").onclick=()=>{leavePerson();showPage("people");refresh().catch(e=>notice(e.message))};
$("nav-voice").onclick=()=>manage(null,async()=>{showPage("voice");await refreshVoice(true)});
$("nav-plugins").onclick=()=>showPage("plugins");
// Chat: read and write from here. The connection is the one Ghost already has; what is typed
// here counts as typed on the phone. Ghost's messages have their own colour and say why.
let chats=[],chatsMore=false,chatCount=50,chatBusy=false,chatAgain=false,chat=null,chatSending=Promise.resolve();
// By conversation: words not sent yet, and messages whose outcome is not known.
const chatWords=new Map(),chatOut=new Map();
function resetChat(){chats=[];chatsMore=false;chatCount=50;chat=null;chatWords.clear();chatOut.clear();$("chat-list").replaceChildren();$("chat-messages").replaceChildren();$("chat-query").value=$("chat-text").value="";showChat()}
const chatUnsent=()=>chatOut.size>0||[...chatWords.values()].some(Boolean);
const outOf=jid=>chatOut.get(jid)||[];
function setOut(jid,list){if(list.length)chatOut.set(jid,list);else chatOut.delete(jid)}
const chatClock=ms=>new Date(ms).toLocaleTimeString("it-IT",{...ROME,hour:"2-digit",minute:"2-digit"});
function chatDay(ms){
  const day=x=>new Date(x).toLocaleDateString("sv-SE",ROME),d=day(ms);
  if(d===day(Date.now()))return "Oggi";if(d===day(Date.now()-864e5))return "Ieri";
  return new Date(ms).toLocaleDateString("it-IT",{...ROME,weekday:"long",day:"numeric",month:"long",...(d.slice(0,4)===day(Date.now()).slice(0,4)?{}:{year:"numeric"})});
}
// On a phone the open conversation takes the whole screen, and keeps above the keyboard.
function showChat(){
  const open=!!chat&&view==="chat";
  $("app").classList.toggle("in-chat",open);$("chat-page").classList.toggle("has-person",!!chat);
  $("chat-open").hidden=!chat;$("chat-empty").hidden=!!chat;fitChat();
}
function fitChat(){
  const v=window.visualViewport;if(!v)return;
  const on=!!chat&&view==="chat"&&window.matchMedia("(max-width:759px)").matches,list=$("chat-messages"),end=atEnd();
  $("app").style.height=on?v.height+"px":"";$("app").classList.toggle("keyboard",on&&window.innerHeight-v.height>120);
  if(on){window.scrollTo(0,0);if(end)list.scrollTop=list.scrollHeight}
}
for(const e of ["resize","scroll"])window.visualViewport?.addEventListener(e,fitChat);
const atEnd=()=>{const l=$("chat-messages");return l.scrollHeight-l.scrollTop-l.clientHeight<80};
function leaveChat(){
  if(chat)chatWords.set(chat.jid,$("chat-text").value);
  endCorrection();chat=null;showChat();renderChats();
}
async function openChat(c){
  if(chat)leaveChat();
  chat={jid:c.jid,name:c.name||"Conversazione",messages:[],more:false,closed:null,loaded:false,fix:null};showPage("chat");
  $("chat-title").textContent=chat.name;$("chat-avatar").textContent=avatar(chat.name).textContent;
  $("chat-text").value=chatWords.get(c.jid)||"";growChat();renderChats();paintChat(true);
  const mine=chat;await loadChat();if(chat===mine)paintChat(true);
}
function chatPreview(m){
  if(!m)return "";
  return ({bea:"Ghost: ",asked:"Ghost: ",owner:"Tu: "}[m.who]||(m.sender?m.sender+": ":""))+messageWords(m);
}
function renderChats(){
  const query=$("chat-query").value.trim();
  $("chat-list").replaceChildren(...(chats.length?chats.map(c=>{
    const b=node("button",null,"contact"+(chat?.jid===c.jid?" selected":"")),info=node("span",null,"contact-text");b.type="button";
    if(chat?.jid===c.jid)b.setAttribute("aria-current","true");
    info.append(node("strong",c.name),node("small",chatPreview(c.last)));
    b.append(avatar(c.name),info,node("span",ago((c.last?.at_ms||0)/1000),"contact-time"));
    b.onclick=()=>manage(b,()=>openChat(c));return b;
  }):[node("p",query?"Nessuna chat con questo nome.":"Le chat compaiono qui appena arrivano i primi messaggi.","muted")]));
  $("chat-more").hidden=!chatsMore;
}
async function loadChats(){
  const query=$("chat-query").value.trim(),d=await call("chats",{query,count:chatCount});
  if(query!==$("chat-query").value.trim())return;
  chats=d.chats||[];chatsMore=!!d.more;renderChats();
}
async function loadChat(){
  const c=chat,d=await call("chat",{jid:c.jid,sent:outOf(c.jid).map(m=>m.id)});if(chat!==c)return;
  // The latest page replaces its own stretch; what was loaded before it stays, unless so much arrived that they no longer touch.
  const at=c.messages.findIndex(m=>m.id===d.messages[0]?.id);
  c.messages=[...(at>0?c.messages.slice(0,at):[]),...d.messages];if(at<=0)c.more=d.more;
  c.closed=d.closed;c.loaded=true;
  for(const m of outOf(c.jid)){const s=d.sent?.[m.id];if(s&&s!=="dispatching")settle(c.jid,m,s==="blocked_before_dispatch"?"not_sent":s)}
  paintChat();
}
// An event that arrives during a refresh asks for another one: none is lost.
async function refreshChat(){
  if(!authenticated||view!=="chat")return;
  if(chatBusy){chatAgain=true;return}
  chatBusy=true;
  try{do{chatAgain=false;await Promise.all([loadChats(),chat?loadChat():null])}while(chatAgain&&view==="chat")}finally{chatBusy=false}
}
const CLOSED={paused:"Ghost è in pausa e da qui non parte niente. Riattivalo per scrivere.",offline:"WhatsApp non è collegato. Potrai scrivere appena torna.",self:"Qui dai i comandi a Ghost: scrivili da WhatsApp.",unknown:"Qui non c’è ancora una conversazione: la prima volta scrivi da WhatsApp."};
// What Ghost did with a message, when it did not answer it.
const SILENT={skipped:"Ghost non ha risposto",needs_owner:"Ghost ha chiesto a te",draft_ready:"Ghost ti ha proposto una risposta",unknown_no_retry:"Ghost non sa se la risposta è partita",failed_no_retry:"Ghost non è riuscito a rispondere",blocked_before_dispatch:"Ghost si è fermato prima dell’invio",expired:"Ghost non ha risposto in tempo"};
function ghostNote(m){
  const d=m.decision;if(!d||m.who==="contact"&&!SILENT[d.state])return null;
  const why=decisionReason(d.reason),quote=d.to&&messageWords(d.to);
  const text=m.who==="contact"?[SILENT[d.state],why]:[quote?"Risponde a «"+quote+"»":"",why];
  const el=node("div",null,"rate chat-note"+(m.who==="contact"?"":" right"));el.append(node("small",text.filter(Boolean).join(" · ")||"Ha risposto Ghost"));
  if(!chat.jid.endsWith("@g.us")&&d.to&&(["accepted","draft_ready","needs_owner"].includes(d.state)||d.reason==="no_response_needed"))el.append(action("Correggi",()=>correct(d.mid)));
  return el;
}
// The same form as in Impara, under the message.
async function correct(mid){
  const c=chat,d=await call("decisions",{jid:c.jid,mid}),x=d.items?.[0];if(chat!==c)return;
  if(!x||!(x.reviewable||x.feedback||x.taught))throw Error(LEARN_CLOSED[x?.closed]||"Qui Ghost non può imparare. Controlla la scheda della persona.");
  feedFull=true;c.fix={mid,x,box:node("div",null,"chat-fix")};teaching=decisionKey(x);paintCorrection();paintChat();
  c.fix.box.scrollIntoView?.({block:"nearest"});
}
function paintCorrection(){const f=chat?.fix;if(!f)return;f.box.replaceChildren(teaching===decisionKey(f.x)?teachForm(f.x):judge(f.x));if(!teaching)refreshChat().catch(()=>{})}
function endCorrection(){if(chat?.fix){chat.fix=null;teaching=null}}
function paintChat(end=false){
  const c=chat;if(!c)return;
  const known=state?.contacts?.find(x=>x.jid===c.jid);$("chat-level").textContent=known?chatStatus(known):"";
  $("chat-closed").textContent=CLOSED[c.closed]||"";$("chat-closed").hidden=!c.closed;$("chat-form").hidden=!!c.closed&&!$("chat-text").value;$("chat-send").disabled=!!c.closed||!c.loaded;
  // While the owner is writing a correction, nothing moves under the words.
  if(c.fix?.box.contains(document.activeElement))return;
  const list=$("chat-messages"),stay=end||atEnd(),bottom=list.scrollHeight-list.scrollTop,rows=[];
  if(c.more)rows.push(earlier("Messaggi precedenti",async()=>{
    const d=await call("chat",{jid:c.jid,before:c.messages[0].id});if(chat!==c)return;
    c.messages=[...d.messages,...c.messages];c.more=d.more;const from=list.scrollHeight-list.scrollTop;paintChat();list.scrollTop=list.scrollHeight-from;
  }));
  else if(c.loaded&&!c.closed)rows.push(earlier("Chiedi a WhatsApp i messaggi più vecchi",async()=>notice(await askOlder(c.jid))));
  let day="";
  c.messages.forEach((m,i)=>{
    const next=c.messages[i+1],d=chatDay(m.at_ms);if(d!==day){day=d;rows.push(node("p",d,"chat-day muted"))}
    const el=bubble(messageWords(m),{contact:"theirs",owner:"own"}[m.who]||"mine");
    if(m.sender&&c.messages[i-1]?.sender!==m.sender)el.prepend(node("strong",m.sender));
    el.append(node("small",[{bea:"Ghost",asked:"Ghost, su tua richiesta"}[m.who],chatClock(m.at_ms)].filter(Boolean).join(" · ")));rows.push(el);
    // One answer in several messages gets one note, under the last.
    const note=m.decision&&(next?.who!=="bea"||next.decision?.mid!==m.decision.mid)?ghostNote(m):null;if(note)rows.push(note);
    if(note&&c.fix?.mid===m.decision.mid&&(m.who!=="contact"||m.decision.state!=="accepted"))rows.push(c.fix.box);
  });
  for(const m of outOf(c.jid)){
    const el=bubble(m.text,"own"+(m.state?" unsure":""));el.append(node("small",m.state?"Non so se è partito":"Invio…",m.state?"warn":""));rows.push(el);
    if(m.state){const line=node("div",null,"rate chat-note right"),off=action("Togli",()=>{setOut(c.jid,outOf(c.jid).filter(x=>x!==m));paintChat()});line.append(node("small","Guarda sul telefono prima di riscriverlo."),off);rows.push(line)}
  }
  if(!c.messages.length&&!outOf(c.jid).length)rows.push(node("p",c.loaded?"Nessun messaggio in archivio.":"Caricamento…","muted"));
  list.replaceChildren(...rows);list.scrollTop=stay?list.scrollHeight:list.scrollHeight-bottom;
}
function earlier(name,fn){const b=action(name,fn);b.className="quiet chat-earlier";return b}
// Certain that it did not leave: the words go back in the box. Not certain: they stay in view and are never sent again.
function settle(jid,m,result,why){
  if(result==="unknown_no_retry"){m.state=result;return}
  setOut(jid,outOf(jid).filter(x=>x!==m));
  if(result!=="not_sent")return;
  const open=chat?.jid===jid,rest=open?$("chat-text").value:chatWords.get(jid),text=[m.text,rest].filter(Boolean).join("\n");
  chatWords.set(jid,text);if(open){$("chat-text").value=text;growChat()}
  notice("Messaggio non inviato. "+(why||"Il testo è ancora nella casella."));
}
async function sendChat(jid,m){
  const epoch=generation;let d;
  // Without an answer from the server the message may have left; a refusal means it did not.
  try{d=await call("chat_send",{jid,text:m.text,request_id:m.id,confirmed:true},45000)}
  catch(e){if(epoch!==generation)return;d=e.status>=400&&e.status<500?{state:"not_sent",why:e.message}:{state:"unknown_no_retry"}}
  if(epoch!==generation||!outOf(jid).includes(m))return;
  settle(jid,m,d.state,CLOSED[d.closed]||d.why);if(chat?.jid===jid)paintChat();
  await refreshChat().catch(()=>{});
}
$("chat-form").onsubmit=e=>{
  e.preventDefault();const text=$("chat-text").value.trim(),c=chat;if(!c||!text||$("chat-send").disabled)return;
  if(new TextEncoder().encode(text).length>5000)return notice("Il messaggio è troppo lungo: dividilo in due.");
  // One id for one message, made here once: the server never sends it twice.
  const m={id:crypto.randomUUID(),text,state:null};setOut(c.jid,[...outOf(c.jid),m]);
  notice("");$("chat-text").value="";chatWords.delete(c.jid);growChat();paintChat(true);
  chatSending=chatSending.then(()=>sendChat(c.jid,m));
};
function growChat(){const t=$("chat-text");if(!t.style)return;t.style.height="auto";t.style.height=Math.min(t.scrollHeight+2,160)+"px"}
$("chat-text").oninput=growChat;
$("chat-text").onkeydown=e=>{if(e.key==="Enter"&&!e.shiftKey&&!e.isComposing&&window.matchMedia("(pointer:fine)").matches){e.preventDefault();$("chat-form").requestSubmit()}};
$("chat-find").onsubmit=e=>{e.preventDefault();manage(null,loadChats)};
let chatTyping=0;
$("chat-query").oninput=()=>{clearTimeout(chatTyping);chatTyping=setTimeout(()=>{chatCount=50;loadChats().catch(e=>notice(e.message))},200)};
$("chat-more").onclick=()=>manage($("chat-more"),async()=>{chatCount+=50;await loadChats()});
$("chat-back").onclick=leaveChat;
$("chat-person").onclick=()=>{const c=chat;if(c)manage($("chat-person"),()=>openPerson(state?.contacts?.find(x=>x.jid===c.jid)||{jid:c.jid,name:c.name}))};
$("person-chat").onclick=()=>{const c=selected;if(c)manage($("person-chat"),()=>openChat(c))};
$("nav-chat").onclick=()=>{leaveChat();showPage("chat")};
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
      if([...topics].some(t=>t!=="calls"&&t!=="incoming")){refresh().catch(()=>{});refreshToday().catch(()=>{});refreshChat().catch(()=>{});}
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

async function openNotificationRoute(){if(!authenticated)return;const route=window.location.hash.slice(1);if(route.startsWith("chatgpt=")){chatgptRequest=route.slice(8);history.replaceState(null,"",window.location.pathname);showPage("plugins");await loadPlugins();document.querySelector(".chatgpt-yes")?.scrollIntoView({block:"center"})}else if(route==="voice"){showPage("voice");await refreshVoice(true)}else if(route==="memory"){showPage("memory");await loadMemory()}else if(route==="native-notices"){showPage("today");await refreshToday();$("native-notices").open=true;$("native-notices").scrollIntoView?.()}else{showPage("today");await refreshToday()}}
window.addEventListener("hashchange",()=>{if(authenticated)openNotificationRoute().catch(e=>notice(e.message))});
let passwordConfigured=null,setupSession=false;
let enrollmentCode=/^#setup=([A-Za-z0-9_-]{43})$/.exec(window.location.hash)?.[1]||"";
// A one-time reset link opens the form where only the new password is missing.
let resetCode=/^#reset=([A-Za-z0-9_-]{43})$/.exec(window.location.hash)?.[1]||"";
if(enrollmentCode||resetCode)history.replaceState(null,"",window.location.pathname+window.location.search);
function renderLoginMode(configured,session=false,passkeyCount=0,passkeysEnabled=false,mail=false){
  $("recovery-mail").hidden=!mail;
  const usable=configured&&passkeysEnabled&&passkeyCount>0&&passkeySupported();
  $("passkey-login").hidden=!usable;
  $("passkey-recover").hidden=!usable;
  $("recovery-toggle").disabled=!configured;$("recovery-toggle").hidden=!configured;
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
  $("login-intro").textContent=configured?"":"Primo accesso: crea la tua password personale.";
  $("login-submit").textContent=configured?"Accedi":"Crea password e accedi";
  $("login-note").textContent=configured?"Resti collegato per 30 giorni su questo dispositivo.":requireCode?"Apri il link di attivazione personale oppure inserisci il codice di attivazione.":"Scegli almeno 4 caratteri: vale su tutti i tuoi dispositivi.";
}
async function refreshLoginMode(){const epoch=generation;try{const d=await call("account_status");if(epoch===generation)renderLoginMode(d.password_configured===true,d.authenticated===true,d.passkey_count||0,d.passkeys_enabled===true,d.mail_recovery===true)}catch(e){if(epoch===generation){$("login-intro").textContent="Ghost non è raggiungibile: il suo server è spento o senza rete. Riprova quando è di nuovo attivo.";}}}
async function enterSession(){
  const s=await call("session_status");authenticated=true;updatePrivacyShield();startEvents();$("login").hidden=true;$("app").hidden=false;forgetOldAccess();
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
  for(const id of ["login-form","login-alternatives","recovery-help","recovery-code-field"])$(id).hidden=false;
  await enterSession();notice("Fatto, sei dentro. La nuova password vale su tutti i dispositivi.");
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
  $("passkey-register-form").hidden=!(configured&&d.passkeys_enabled===true&&passkeySupported());
  $("passkey-status").textContent=!configured?"Imposta prima una password.":!passkeySupported()?"Il browser non supporta WebAuthn.":d.passkeys_enabled!==true?"Passkey non ancora abilitate sul server. Puoi continuare a usare la password.":`Passkey registrate: ${d.passkey_count||0}. Puoi usarle per recuperare una password dimenticata.`;
  $("current-password-field").hidden=!configured;$("current-password").required=configured;
  $("recovery-key-form").hidden=!configured;
  $("recovery-key-status").textContent=d.recovery_key_configured===true?"Chiave di recupero attiva. Puoi sostituirla se l’hai persa.":"Nessuna chiave di recupero attiva. Creane una e salvala.";
  $("recovery-mail-status").textContent=d.mail_recovery===true?"Pronto: lo chiedi dalla pagina di accesso.":"Per averlo collega Resend in Plugin.";
  $("account-status").textContent=configured?"Vale su tutti i tuoi dispositivi.":"Imposta una password personale.";
  $("account-save").textContent=configured?"Cambia password":"Crea password";
}
submit("account-form",async()=>{
  const password=$("new-password").value;if(password!==$("confirm-password").value)throw Error("Le password non coincidono.");
  if(password.length<4)throw Error("Usa almeno 4 caratteri.");
  const d=await call("account_status");
  await call(d.password_configured?"account_change":"account_setup",{password,current_password:$("current-password").value},20000);
  $("current-password").value=$("new-password").value=$("confirm-password").value="";
  $("password-change").open=false;stopEvents();startEvents();await loadAccountSettings();notice("Password salvata. Sugli altri dispositivi entra con quella nuova.");
});
async function restoreSession(){
  const attempt=generation;
  try{const d=await call("session_status");if(attempt!==generation)return;if(d.password_configured!==true){renderLoginMode(false,true);return}await enterSession()}
  catch(error){if(attempt!==generation)return;if(error.status!==401)notice(error.message);await refreshLoginMode()}
}
function updatePrivacyShield(){
  const enabled=$("privacy-shield").checked;
  document.documentElement.classList.toggle("privacy-shield-active",authenticated&&enabled&&(document.hidden||!document.hasFocus()));
}
// The key keeps its old name: it holds the choice saved in this browser.
try{$("privacy-shield").checked=localStorage.getItem("bea_privacy_shield")==="on"}catch{}
$("privacy-shield").onchange=()=>{try{localStorage.setItem("bea_privacy_shield",$("privacy-shield").checked?"on":"off")}catch{}updatePrivacyShield()};
window.addEventListener("blur",updatePrivacyShield);window.addEventListener("focus",updatePrivacyShield);document.addEventListener("visibilitychange",updatePrivacyShield);
// A page left open keeps its old code: when a newer one is online, take it, unless something is being written.
let codeTag=null;
const codeVersion=()=>fetch("/dashboard.js",{method:"HEAD",cache:"no-store"}).then(r=>r.ok?r.headers.get("etag"):null).catch(()=>null);
codeVersion().then(tag=>{codeTag=tag});
function busyWriting(){
  if(selected||teaching||chat||chatUnsent()||!$("call-sheet").hidden||["plugins","settings","memory","search"].includes(view))return true;
  return [...document.querySelectorAll("#app input:not([type=checkbox]),#app textarea")].some(e=>e===document.activeElement||e.dataset.touched||e.closest("details[open]")&&e.value!==e.defaultValue);
}
async function takeNewCode(){
  if(document.hidden||busyWriting())return;
  const tag=await codeVersion();if(tag&&codeTag&&tag!==codeTag&&!document.hidden&&!busyWriting())location.reload();
}
document.addEventListener("visibilitychange",()=>{takeNewCode()});setInterval(takeNewCode,300000);
restoreSession().finally(updatePrivacyShield);
setInterval(()=>{if(authenticated&&!$("app").hidden&&!document.hidden){refresh().catch(e=>notice(e.message));refreshToday().catch(e=>notice(e.message));refreshChat().catch(()=>{});refreshIncoming().catch(()=>{});refreshLive().catch(()=>{});}},30000);
document.addEventListener("visibilitychange",()=>{if(document.hidden){stopEvents();return}if(authenticated&&!$("app").hidden){startEvents();refresh().catch(e=>notice(e.message));refreshToday().catch(()=>{});refreshChat().catch(()=>{});refreshIncoming().catch(()=>{});refreshLive().catch(()=>{});}});

if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("/sw.js").catch(() => {});
}


