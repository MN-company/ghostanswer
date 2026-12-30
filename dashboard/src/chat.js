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
