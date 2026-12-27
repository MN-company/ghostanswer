let favorites=[];
async function loadFavorites(){const v=await call("favorites");favorites=Array.isArray(v)?v:[]}
$("brain-engine").onchange=e=>manage(e.target,async()=>{const v=await call("brain_configure",{confirmed_by_user:true,engine:e.target.value});e.target.value=v.engine;notice(v.engine==="single"?"Ghost usa il nuovo cervello.":"Ghost usa il cervello attuale.")});
async function loadBrain(){const v=await call("brain");$("brain-engine").value=v.engine}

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
