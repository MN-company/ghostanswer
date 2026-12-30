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


