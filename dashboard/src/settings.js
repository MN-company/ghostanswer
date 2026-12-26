let favorites=[];
async function loadFavorites(){const v=await call("favorites");favorites=Array.isArray(v)?v:[]}
const modeDescriptions={normal:"Rispetta tutte le regole per contatto.",manual:"Sospende tutte le risposte automatiche. Le azioni manuali restano disponibili."};
let modeDirty=false,currentMode=null;
const MODES={studio:"studio",meeting:"riunione",night:"notte",manual:"manuale",vacation:"vacanza"};
const modeText=m=>MODES[m?.mode]?"Modalità "+MODES[m.mode]+(m.until?" fino a "+fmt(m.until):""):"";
const ruleLabel=r=>r==="authorized"?"solo autorizzazioni esistenti":r==="selected"?"solo eccezioni selezionate":"sospese";
async function previewMode(){const mode=$("mode-select").value;$("mode-minutes").disabled=mode==="normal";if(modeDescriptions[mode]){$("mode-preview").textContent=modeDescriptions[mode];return}try{const p=await call("global_mode_profile",{mode});if($("mode-select").value===mode)$("mode-preview").textContent="Messaggi: "+ruleLabel(p.messages)+" · chiamate: "+ruleLabel(p.calls)}catch(e){if($("mode-select").value===mode)$("mode-preview").textContent=e.message}}
function renderMode(m){currentMode=m;$("mode-status").textContent=modeText(m)||"Modalità normale";renderHealth();if(!modeDirty&&$("mode-select").value!==m.mode){$("mode-select").value=m.mode;previewMode()}}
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
for(const id of ["nav-settings","open-settings"])$(id).onclick=()=>{showPage("settings",selectedSetting)};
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
