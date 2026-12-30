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

