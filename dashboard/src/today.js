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
