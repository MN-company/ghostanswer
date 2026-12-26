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
// The server writes the Guardian's verdict and its words; the page only shows them.
// An older server sends no summary: that is "unknown", never "all fine".
function guardianView(g){
  const v=g?.summary;if(!v)return {title:"Non disponibile",ok:null,problems:[],urgent:null};
  const problems=v.problems||[],ok=v.level==="ok"?true:["needs_owner","degraded"].includes(v.level)?false:null;
  return {title:v.title||"Stato non disponibile",ok,problems,urgent:v.level==="needs_owner"?problems.find(p=>p.owner_must_act)||problems[0]||{title:v.title,text:""}:null};
}
function adaptiveSummary(s,f){
  if(!f||f.state!=="evaluated")return "Valutazione decisionale in attesa";
  return (f.samples||0)+" esiti valutati · "+(f.accuracy==null?"accuratezza non misurata":(100*f.accuracy).toFixed(1)+"% accuracy")+" · nessuna modifica automatica delle regole";
}
const decisionFeedbackLabels={correct:"Corretta",should_reply:"Doveva rispondere",should_skip:"Doveva tacere",should_review:"Doveva chiedermi"};
const decisionKey=r=>r.jid+" "+r.mid;
let rating=null,repliesShown=8;
// One tap says whether Bea decided well; the reason is asked only when she did not.
function rateControls(r){
  if(!r||!(r.reviewable||r.feedback))return null;
  const el=node("div",null,"rate"),save=async value=>{await call("decision_feedback_save",{jid:r.jid,mid:r.mid,event_updated_ms:r.event_updated_ms,label:value});rating=null;await refreshToday()};
  if(r.feedback){const undo=action("Rimuovi valutazione",()=>save("remove"));el.append(node("small","Per te: "+(decisionFeedbackLabels[r.feedback]||"registrata").toLowerCase()),undo);return el}
  if(rating!==decisionKey(r)){el.append(action("Giusto",()=>save("correct")),action("Sbagliato",()=>{rating=decisionKey(r);renderReplies();renderDecisions()}));return el}
  for(const [value,name] of Object.entries(decisionFeedbackLabels))if(value!=="correct"&&!(r.state==="accepted"&&value==="should_reply")&&!(r.state==="skipped"&&value==="should_skip"))el.append(action(name,()=>save(value)));
  el.append(action("Annulla",()=>{rating=null;renderReplies();renderDecisions()}));return el;
}
function personLink(jid,name){const b=action(name||"Conversazione",()=>openPerson({jid,name:name||"Conversazione"}));b.className="link";return b}
const nameOf=jid=>state?.contacts?.find(c=>c.jid===jid)?.name||"Conversazione";
function decisionFeedbackRow(r){
  const el=node("article",null,"entry"),head=node("div",null,"entry-head");
  head.append(personLink(r.jid,nameOf(r.jid)),node("time",ago(r.at)));
  el.append(head,node("p",[r.state==="draft_ready"?"Bozza pronta":label(r.state==="skipped"?"no_reply":r.state),decisionReason(r.reason)].filter((x,i,a)=>x&&a.indexOf(x)===i).join(" · "),"muted"));
  const rate=rateControls(r);if(rate)el.append(rate);return el;
}
function renderDecisions(){
  const rows=(today?.recent_decisions||[]).filter(r=>r.state!=="accepted");
  $("today-decisions").replaceChildren(...(rows.length?rows.map(decisionFeedbackRow):[node("p","Nessun caso recente.","muted")]));
}
// A chat that waits for the owner: their message, then the answer to send, written by Bea or by hand.
const unsure=new Map();
function resetBoard(){repliesShown=8;rating=null;lessons=null;lessonsShown=3;unsure.clear();$("lessons-panel").hidden=true}
function waitingRow(x){
  const key=decisionKey(x),maybe=unsure.get(key);
  const el=node("article",null,"entry waiting"),head=node("div",null,"entry-head"),controls=node("div",null,"actions"),box=node("textarea");
  head.append(personLink(x.jid,x.name),node("time",ago(x.at)));
  box.value=x.reply||"";box.rows=x.reply?Math.min(6,Math.max(1,Math.ceil(x.reply.length/60))):1;box.maxLength=5000;box.className="bubble mine";box.placeholder="Scrivi la risposta";box.setAttribute("aria-label","Risposta per "+(x.name||"questa chat"));
  const send=action("Manda",async()=>{
    const text=box.value.trim();if(!text)throw Error("Scrivi la risposta.");
    const r=await call("reply_send",{jid:x.jid,mid:x.mid,text,confirmed:true},45000);
    // Not confirmed: the text stays readable, but nothing here can send it twice.
    if(!r.accepted)unsure.set(key,text);
    el.replaceWith(...(r.accepted?[]:[waitingRow(x)]));notice(r.accepted?"Inviato a "+(x.name||"questa chat")+".":"Non so se è partito, quindi non lo rimando. Controlla la chat.");await refreshToday();
  });
  send.className="primary";
  const prepare=action("Falla scrivere a Bea",async()=>{const r=await call("recovery_draft",{jid:x.jid,mid:x.mid},90000);if(!r.draft)throw Error("Qui serve una tua decisione: scrivi tu la risposta.");box.value=r.draft;box.rows=Math.min(6,Math.ceil(r.draft.length/60));touch()});
  el.dataset.jid=x.jid;
  const sync=()=>{send.hidden=!box.value.trim();prepare.hidden=!send.hidden};
  const touch=()=>{if(box.value.trim())box.dataset.touched="1";else delete box.dataset.touched;sync()};
  box.oninput=touch;sync();
  const skip=action("Non serve",async()=>{await call("waiting_skip",{jid:x.jid,mid:x.mid});unsure.delete(key);el.remove();await refreshToday()});skip.className="quiet";
  if(maybe){box.value=maybe;box.readOnly=true;controls.append(node("small","Forse non è partito: controlla la chat","warn"),skip)}else controls.append(skip,prepare,send);
  el.append(head,bubble(x.incoming||"Allegato","theirs"),box,controls);
  return el;
}
const LOOP_KIND={unanswered:"Aspetta una tua risposta",silent:"Non ti ha risposto",owed:"Ti deve qualcosa",promise:"Hai detto che lo farai",due:"In scadenza",late:"Scaduto",reminder:"Promemoria",mail:"Email da leggere"};
// A thing to do: the circle closes it, the title opens it.
function taskRow({title,who,meta,late,done,open,extra=[]}){
  const el=node("div",null,"task"),check=action("",done),text=node("div",null,"task-text"),more=node("div",null,"task-more");
  check.className="task-check";check.title="Fatto";check.setAttribute("aria-label","Fatto: "+title);
  if(open){const b=action(title,open);b.className="link";text.append(b)}else text.append(node("strong",title));
  text.append(node("small",[who,meta].filter(Boolean).join(" · "),late?"warn":""));
  more.append(...extra);el.append(check,text,more);return el;
}
function loopRow(x){
  return taskRow({title:x.title||LOOP_KIND[x.kind]||"Aperto",who:x.person,late:x.kind==="late",
    meta:[LOOP_KIND[x.kind],x.at?ago(new Date(x.at)/1000):"",x.state==="told"?"Bea te ne ha parlato":""].filter(Boolean).join(" · "),
    done:async()=>{await call("open_loop_done",{key:x.key});await refreshToday()},
    open:x.chat_jid?()=>openPerson({jid:x.chat_jid,name:x.person}):null,
    extra:[action("Lascia perdere",async()=>{await call("open_loop_dismiss",{key:x.key});await refreshToday()})]});
}
function workRow(w){
  const at=v=>fmt(new Date(v)/1000),d=w.data||{},proposed=d.state==="proposed";
  const update=async state=>{await call("organizer_work_save",{record_id:w.record_id,changes:{state}});if(editingWork===w.record_id)resetWorkEditor();await refreshToday()};
  const el=taskRow({title:d.title||"Impegno",meta:[{waiting:"In attesa",snoozed:"Rinviato",proposed:"Bea l’ha sentito in chat"}[d.state],d.due_at&&"Entro "+at(d.due_at),d.remind_at&&"Promemoria "+at(d.remind_at)].filter(Boolean).join(" · "),
    late:!!d.due_at&&new Date(d.due_at)<new Date(),done:()=>update("done"),open:()=>editWork(w),
    extra:proposed?[action("Tieni",()=>update("open")),action("Scarta",()=>update("skip"))]:[]});
  return el;
}
function proposalRow(p){
  const el=row(p.proposal?.summary||"Proposta da esaminare",p.state==="approved"?"Approvata, non eseguita":p.state==="unknown"?"Esito da verificare, non ripetere":"In attesa");
  if(p.proposal?.evidence)el.append(node("small",p.proposal.evidence));
  if(p.state==="pending"||p.state==="approved"){const detail=node("div");el.append(action("Controlla e conferma",()=>executeProposal(p,detail)),detail);if(p.state==="pending")el.append(action("Rifiuta",async()=>{await call("today_proposal_review",{call_id:p.call_id,action_id:p.action_id,decision:"rejected"});await refreshToday()}));}
  return el;
}
// The sentence next to the switch, and the few facts that say whether Bea is well.
function renderHealth(){
  const h=today?.autopilot_health,alone=(state?.contacts||[]).filter(c=>c.level==="risponde").length;
  $("today-health").textContent=[modeText(currentMode),alone?"Risponde da sola in "+alone+(alone===1?" chat":" chat"):"",h?h.accepted+(h.accepted===1?" messaggio":" messaggi")+" in 24 ore":""].filter(Boolean).join(" · ");
  const line=(name,ok,text)=>{const el=node("p",null,ok===null?"":ok?"good":"warn");el.append(node("span",name),node("span",text));return el};
  const g=guardianView(today?.guardian),b=state?.backup,rows=[];
  if(state)rows.push(line("WhatsApp",!!state.whatsapp,state.whatsapp?"Connesso":"Non connesso"));
  if(today)rows.push(line("Guardian",g.ok,g.title),...g.problems.map(p=>node("small",[p.title,p.text].filter(Boolean).join(": "))));
  const cause=Object.entries(h?.reasons||{}).filter(([k])=>/^(provider_|media_(?!unavailable)|ingestion_not_observed$|document_extraction_failed$|persistent_queue_full$)/.test(k)).sort((a,b)=>b[1]-a[1])[0]?.[0];
  if(h)rows.push(line("Errori in 24 ore",!h.technical_failures,h.technical_failures?h.technical_failures+(cause?" · "+decisionReason(cause):""):"Nessuno"));
  if(state)rows.push(line("Ultimo backup",b?b.ok===true:null,b?.ok?ago(b.at):b?"Non riuscito":"Non ancora verificato"));
  const urgent=g.urgent||(state&&!state.whatsapp?{title:"WhatsApp non è connesso",text:"Bea non riceve e non scrive finché non si ricollega."}:null);
  $("today-alert").hidden=!urgent;$("today-alert").replaceChildren(...(urgent?[node("strong",urgent.title),node("p",urgent.text)]:[]));
  const more=action("Vedi i dettagli",()=>showPage("settings","advanced"));more.className="quiet";
  $("today-status").replaceChildren(...rows,more);
}
let todayBusy=false;
async function refreshToday(){
  if(todayBusy||!authenticated)return;todayBusy=true;
  const epoch=generation;
  try{
    const [d,open]=await Promise.all([voiceCall("today"),call("open_loops").catch(()=>null)]);
    if(epoch!==generation||!authenticated)return;
    today=d;
    await Promise.allSettled([loadFavorites(),call("global_mode").then(renderMode),loadBrain(),loadLessons()]);
    if(epoch!==generation||!authenticated)return;
    renderHealth();
    const fill=(id,rows,empty)=>$(id).replaceChildren(...(rows.length||!empty?rows:[node("p",empty,"muted")]));
    const chat=x=>{const c=x.chat||{};return {jid:c.jid,mid:c.last_message_id,name:c.name,incoming:c.last_message,at:c.last_message_time?Date.parse(c.last_message_time)/1000:0}};
    const ready=d.ready||[],known=new Set(ready.map(x=>x.jid)),waiting=[...ready,...(d.attention?.reply||[]).map(chat).filter(x=>!known.has(x.jid))];
    const shown=new Set(waiting.map(x=>x.jid));
    $("waiting-count").textContent=String(waiting.length);$("waiting-count").hidden=!waiting.length;document.title=(waiting.length?"("+waiting.length+") ":"")+"Bea";
    // Never throw away a reply the owner is editing: then only chats not on screen are added.
    const list=$("today-waiting");
    if(list.querySelector("textarea[data-touched],textarea:focus")){const there=new Set([...list.children].map(el=>el.dataset.jid));list.append(...waiting.filter(x=>!there.has(x.jid)).map(waitingRow))}
    else fill("today-waiting",waiting.map(waitingRow),"Nessuno aspetta una tua risposta.");
    const review=(d.attention?.review||[]).map(chat).filter(x=>!shown.has(x.jid));
    $("home-review").hidden=!review.length;fill("today-review",review.map(x=>{const el=node("article",null,"entry"),head=node("div",null,"entry-head");head.append(personLink(x.jid,x.name),node("time",ago(x.at)));el.append(head,node("p",x.incoming||"Allegato","muted clamp"));return el}));
    organizerSettings(d.organizer);
    const loops=(open?.loops||[]).filter(x=>x.state!=="dismissed"&&!(x.kind==="unanswered"&&shown.has(x.chat_jid))),inLoops=new Set(loops.map(x=>x.work_id));
    fill("open-loop-list",loops.map(loopRow));
    const work=(d.work||[]).filter(w=>!inLoops.has(w.record_id));
    fill("today-work",work.map(workRow),loops.length?"":open?"Niente in sospeso.":"Elenco non disponibile. Riprova tra poco.");
    renderReplies();renderDecisions();
    fill("today-call-list",(d.calls||[]).map(c=>row(callerName(c),[c.direction==="inbound"?"Ti ha chiamato":"Chiamata da Bea",voiceLabels[c.state]||c.state,ago(c.created)].join(" · "),action("Apri",()=>openTranscript(c.id)))),"Nessuna telefonata oggi.");
    const proposals=d.pending?.actions||[];
    if(!editingProposal){$("proposals-panel").hidden=!proposals.length;fill("today-proposals",proposals.map(proposalRow))}
    const meter=d.provider_usage?.provider_meter?.by_model_kind,sum=k=>meter.reduce((a,v)=>a+v[k],0).toLocaleString("it-IT");
    fill("today-integrations",[row("Guardian",guardianView(d.guardian).title+(d.guardian?.runtime?.restarts?.length?" · ultimo riavvio automatico "+fmt(Math.max(...d.guardian.runtime.restarts)):"")),row("Uso dell’AI",meter?`${sum("requests")} richieste · ${sum("input_tokens")} token letti · ${meter.reduce((a,v)=>a+v.output_tokens+v.thinking_tokens,0).toLocaleString("it-IT")} scritti · non è una fattura`:"Dati non disponibili"),row("Decisioni, ultimi 30 giorni",d.decision_usage?`${d.decision_usage.requests} richieste · ${Number(d.decision_usage.estimated_usd||0).toFixed(3)} USD stimati`:"Dati non disponibili"),row("Valutazioni",adaptiveSummary(d.system1,d.adaptive_feedback))]);
  }finally{todayBusy=false}
}
// What Bea understood from the owner's corrections. An older server does not know the
// action, so without an answer the block stays hidden.
let lessons=null,lessonsShown=3;
function lessonsTrend(weeks){
  const week=n=>(weeks||[]).find(w=>w.weeks_ago===n&&w.sent>0),share=w=>w.corrected+" su "+w.sent+" ("+Math.round(100*w.corrected/w.sent)+"%)",now=week(0),before=week(1);
  return [now&&"Messaggi di Bea che hai corretto negli ultimi 7 giorni: "+share(now)+".",before&&"Nei 7 giorni prima: "+share(before)+"."].filter(Boolean).join(" ");
}
function lessonRow(x){
  const el=node("article",null,"entry"),head=node("div",null,"entry-head"),more=node("details"),t=x.lesson||"Hai corretto questo messaggio";
  head.append(personLink(x.jid,x.name),node("time",ago(x.at_ms/1000)));
  more.append(node("summary","Prima e dopo"));
  if(x.incoming)more.append(bubble(x.incoming,"theirs"));
  more.append(node("small",x.kind==="own_words"?"Bea proponeva":"Bea","who"),x.bea?bubble(x.bea,"mine"):node("p","Non aveva risposto","muted who"),node("small","Tu","who"),x.owner?bubble(x.owner,"mine"):node("p","Hai eliminato il messaggio","muted who"));
  const no=action("Non è così",async()=>{const r=await call("correction_forget",{jid:x.jid,id:x.id});await loadLessons();notice(r.forgotten?"Bea non ne terrà più conto.":"Questa lezione non c’era già più.")});no.className="quiet";
  const line=node("div",null,"lesson");line.append(node("p",t[0].toUpperCase()+t.slice(1)),no);
  el.append(head,line,more);return el;
}
function renderLessons(){
  const items=lessons?.items||[];
  $("lessons-panel").hidden=!lessons;$("lessons-trend").textContent=lessonsTrend(lessons?.weeks);
  $("lessons").replaceChildren(...(items.length?items.slice(0,lessonsShown).map(lessonRow):[node("p","Quando correggi un messaggio di Bea, qui trovi cosa ha capito.","muted")]));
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
function renderReplies(){renderActualReplies((today?.actual_auto_replies?.items||[]).slice(0,repliesShown))}
function renderActualReplies(items){
  const decisions=new Map((today?.recent_decisions||[]).map(r=>[decisionKey(r),r]));
  const rows=items.map(r=>{
    const decision=decisions.get(decisionKey(r)),el=node("article",null,"entry"),head=node("div",null,"entry-head");
    const time=node("time",ago(r.at)),receipt=node("span",r.delivery_verified?"✓✓":"✓","receipt");
    time.title=[fmt(r.at),r.model].filter(Boolean).join(" · ");receipt.title=r.delivery_verified?"Consegnato":"Inviato, consegna non ancora confermata";receipt.setAttribute("aria-label",receipt.title);
    head.append(personLink(r.jid,r.name||"Contatto WhatsApp"));
    if(decision?.reason==="started_by_bea")head.append(node("small","ha scritto per prima"));
    head.append(time,receipt);
    el.append(head,bubble(r.kind==="sticker"?"Sticker":r.reply||"Reazione","mine"));
    const rate=rateControls(decision);if(rate)el.append(rate);return el;
  });
  $("today-real-replies").replaceChildren(...(rows.length?rows:[node("p","Bea non ha ancora scritto a nessuno.","muted")]));
  $("today-more-replies").hidden=repliesShown>8||(today?.actual_auto_replies?.items||[]).length<=8;
}
$("today-more-replies").onclick=()=>manage($("today-more-replies"),async()=>{repliesShown=100;const d=await call("actual_auto_replies");if(today)today.actual_auto_replies=d;renderActualReplies(d.items||[])});

$("nav-today").onclick=()=>manage($("nav-today"),async()=>{showPage("today");await refreshToday()});
$("nav-people").onclick=()=>{showPage("people");refresh().catch(e=>notice(e.message))};
$("home-call").onclick=()=>manage($("home-call"),async()=>{leavePerson();showPage("voice");await refreshVoice(true);$("voice-recipient").focus()});
$("today-calls").onclick=()=>manage($("today-calls"),async()=>{leavePerson();showPage("voice");await refreshVoice(true)});
