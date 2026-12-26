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
  for(const form of $("plugins-page").querySelectorAll(".connection-card-form"))form.reset();
}
function resetV18Connections(){resetV18CalendarSelection();v18ConnectionEpoch++;cancelV18Credential();$("v18-connections-list").replaceChildren();$("plugins-list").replaceChildren();for(const id of PLUGIN_CARDS)$("plugin-"+id).querySelector(".plugin-top").replaceChildren();plugins=null;$("v18-connections-status").textContent="";}
const connectionMeta={
  GEMINI_API_KEY:{mark:"G",hint:"Decisioni e telefonate",url:"https://aistudio.google.com/apikey"},
  OPENROUTER_API_KEY:{mark:"O",hint:"Risposte, consigli, memoria, foto, vocali e ricerche",url:"https://openrouter.ai/settings/keys"},
  WACOPILOT_BARK_DEVICE_KEY:{mark:"B",hint:"Notifiche sul tuo iPhone"},
  RESEND:{mark:"@",hint:"Email per scegliere una nuova password se la dimentichi",url:"https://resend.com/api-keys"},
  ICLOUD_CALENDAR:{mark:"C",hint:"Disponibilità e calendari"},
  ICLOUD_CONTACTS:{mark:"R",hint:"Rubrica in sola lettura"},
  GOOGLE_OAUTH:{mark:"G",hint:"Agenda e posta, in sola lettura",url:"https://console.cloud.google.com/auth/clients"},
  CLAUDE_GUARDIAN:{mark:"C",hint:"Il guardian lo chiama solo quando non riesce a riparare da solo",url:"https://claude.ai/code/routines"}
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
    const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client ID":item.name==="RESEND"?"Email del tuo account Resend":item.name==="CLAUDE_GUARDIAN"?"Indirizzo della chiamata":"Account iCloud");
    account=node("input");account.type=["GOOGLE_OAUTH","CLAUDE_GUARDIAN"].includes(item.name)?"text":"email";account.maxLength=320;account.required=true;account.autocomplete="off";
    label.append(account);form.append(label);
  }
  const label=node("label",item.name==="GOOGLE_OAUTH"?"OAuth Client Secret":item.name==="CLAUDE_GUARDIAN"?"Token":item.paired&&item.name!=="RESEND"?"Password specifica per l’app":item.name==="WACOPILOT_BARK_DEVICE_KEY"?"Chiave dispositivo":"Chiave API");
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
    if(!disable){payload.credential=secret.value.trim();if(account)payload.account=account.value.trim();}
    busy=true;save.disabled=true;if(off)off.disabled=true;
    form.reset();feedback.textContent=disable?"Disconnessione…":"Verifica della chiave…";
    try{
      const result=await call("v18_connections_save",payload,50000);
      if(!authenticated||epoch!==generation||local!==v18ConnectionEpoch)return;
      await loadV18Connections();
      notice(disable?"Connessione disattivata.":result.verification?.oauth_consent_required?"Client OAuth salvato. Completa il consenso Google Calendar.":result.verification?.email_sent?"Resend collegato. Ti ho mandato un'email di prova: guarda anche nello spam.":result.verification?.claude_called?"Claude collegato. Si è aperto un thread di prova nel progetto.":"Connessione salvata.");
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
  if(!item.configured){card.append(form);return card}
  const edit=node("details");edit.append(node("summary","Cambia o disconnetti"),form);card.append(edit);return card;
}
// A plugin is what Bea may use besides the chats. The server names it, its accounts and its
// permissions; this page draws them all the same way. A server without plugins still shows accounts.
const PLUGIN_CARDS=["calendar","gmail","contacts","notifications"];
const PLUGIN_STATE={on:"Attivo",off:"Spento",missing:"Da collegare",attention:"Da controllare"};
const PLAIN_PLUGINS=[["calendar","Calendario","La tua disponibilità, nelle chat e al telefono.",["ICLOUD_CALENDAR","GOOGLE_OAUTH"]],["gmail","Gmail","Bea legge la posta. Non invia e non cancella.",["GOOGLE_OAUTH"]],["contacts","Rubrica","I nomi dei tuoi contatti, in sola lettura.",["ICLOUD_CONTACTS"]],["notifications","Notifiche","Avvisi sul tuo iPhone.",["WACOPILOT_BARK_DEVICE_KEY"]]];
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
    pick.replaceChildren(...(perm.options||[]).map(o=>{const e=node("option",o.label);e.value=o.value;return e}));pick.value=perm.value;pick.disabled=p.state==="missing";
    pick.onchange=()=>manage(pick,async()=>{try{await save({permissions:{[perm.key]:pick.value}})}catch(e){pick.value=perm.value;throw e}});
    line.append(label,pick);lines.append(line);
  }
  const parts=[head];
  if(lines.childElementCount)parts.push(lines);
  if(p.people)parts.push(pluginPeople(p,save));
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
// Who the permissions hold for: everyone Bea already writes to, or a list of names.
function pluginPeople(p,save){
  const box=node("div",null,"plugin-people"),chosen=Array.isArray(p.people.value)?p.people.value:null;
  if(p.people.can_be_known){
    const line=node("div",null,"line"),label=node("label","Con chi"),pick=node("select");pick.id="people-"+p.id;label.htmlFor=pick.id;
    for(const [value,text] of [["known","Tutti quelli a cui Bea scrive"],["list","Solo chi scelgo"]]){const e=node("option",text);e.value=value;pick.append(e)}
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
      if(!window.confirm("Bea non leggerà più disponibilità e posta. Scollegare?"))return;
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
