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
