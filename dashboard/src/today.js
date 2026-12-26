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
function guardianSummary(g){
  if(!g||g.state==="unavailable")return "Stato non disponibile";
  if(g.state==="checking")return "Controllo iniziale in corso";
  const names={runtime:"WhatsApp e Bea",style_training:"Apprendimento stile",backup_local:"Backup locale",backup_external:"Backup esterno",semantic_index:"Memoria semantica",calendar_availability:"Calendario iCloud",system1_metrics:"Motore decisionale",adaptive_feedback:"Apprendimento decisioni"};
  const labels={autopilot_queue_expired:"Messaggi scaduti",autopilot_job_errors:"Errori automazione",autopilot_jobs_dropped:"Attività perse",autopilot_local_finalization_pending:"Finalizzazione locale",provider_circuit_degraded:"Provider AI",whatsapp_disconnected:"WhatsApp offline",client_stopped:"Client arrestato",autopilot_worker_unavailable:"Autopilot non disponibile",live_gate_not_ready:"Ricezione in attesa",queue_read_failed:"Coda non leggibile",resource_pressure:"Risorse insufficienti"};
  const r=g.runtime||{},p=r.provider_probe||{};
  const faults=Object.entries(g.workers||{}).filter(([,w])=>w.consecutive_failures>0||["degraded","stalled","heartbeat_overdue","retry_budget_exhausted"].includes(w.state)).map(([k])=>names[k]||k);
  for(const key of (Array.isArray(r.faults)?r.faults:[]))faults.push(labels[key]||"Anomalia operativa");
  const mode=g.mode==="bounded_local_recovery"?(p.enabled===true?"Recupero autonomo attivo":"Recupero locale attivo"):"Solo monitoraggio";
  const details=[];
  if(g.state==="needs_attention"||faults.length)details.push(faults.length?[...new Set(faults)].join(", ")+" da controllare":"Anomalia rilevata");
  else if(r.functional_sample_complete===false)details.push("Verifica funzionale incompleta");
  else details.push("nessun guasto rilevato nei controlli coperti");
  if((r.queue?.chats_near_deadline||0)>0)details.push(r.queue.chats_near_deadline+" chat a rischio di scadenza");
  if(p.verified===true)details.push("Ripristino provider verificato");
  else if(p.attempted===true)details.push("Tentativo provider non verificato");
  else if(p.reason==="persistent_probe_budget")details.push("Recupero provider in attesa del limite di sicurezza");
  return mode+" · "+details.join(" · ");
}
function adaptiveSummary(s,f){
  if(!f||f.state!=="evaluated")return "Valutazione decisionale in attesa";
  return (f.samples||0)+" esiti valutati · "+(f.accuracy==null?"accuratezza non misurata":(100*f.accuracy).toFixed(1)+"% accuracy")+" · nessuna modifica automatica delle regole";
}
const decisionFeedbackLabels={correct:"Corretta",should_reply:"Doveva rispondere",should_skip:"Doveva tacere",should_review:"Doveva chiedermi"};
function decisionFeedbackRow(r){
  const el=row(r.state==="accepted"?"Invio accettato da WhatsApp":r.state==="draft_ready"?"Bozza pronta":label(r.state),[state?.contacts?.find(c=>c.jid===r.jid)?.name||"Conversazione",fmt(r.at),decisionReason(r.reason),r.feedback?"Valutazione: "+(decisionFeedbackLabels[r.feedback]||"Registrata"):""].filter(Boolean).join(" · "),action("Apri",()=>openPerson({jid:r.jid,name:state?.contacts?.find(c=>c.jid===r.jid)?.name||"Conversazione"})));
  if(r.reviewable||r.feedback){
    const panel=node("div",null,"actions");panel.hidden=true;
    const save=async value=>{await call("decision_feedback_save",{jid:r.jid,mid:r.mid,event_updated_ms:r.event_updated_ms,label:value});await refreshToday()};
    if(r.reviewable)for(const [value,name] of Object.entries(decisionFeedbackLabels))panel.append(action(name,()=>save(value)));
    if(r.feedback)panel.append(action("Rimuovi valutazione",()=>save("remove")));
    el.append(action("Valuta",async()=>{panel.hidden=!panel.hidden}),panel);
  }
  return el;
}
// A chat that waits for the owner, with Bea's reply when there is one.
function waitingRow(x){
  const el=node("article",null,"waiting"),head=node("div",null,"section-head"),field=node("div"),controls=node("div",null,"actions");
  head.append(node("strong",x.name||"Conversazione"),node("small",x.at?fmt(x.at):""));
  const editor=text=>{
    const box=node("textarea");box.value=text;box.rows=Math.min(6,Math.max(2,Math.ceil(text.length/60)));box.maxLength=5000;box.setAttribute("aria-label","Risposta per "+(x.name||"questa chat"));box.oninput=()=>{box.dataset.touched="1"};
    field.replaceChildren(box);
    send.hidden=false;prepare.hidden=true;return box;
  };
  const send=action("Manda",async()=>{
    const text=field.querySelector("textarea").value.trim();if(!text)throw Error("Scrivi la risposta.");
    const r=await call("reply_send",{jid:x.jid,mid:x.mid,text,confirmed:true},45000);
    el.remove();notice(r.accepted?"Inviato a "+(x.name||"questa chat")+".":"Non so se è partito, quindi non lo rimando. Controlla la chat.");await refreshToday();
  });
  send.className="primary";send.hidden=true;
  const prepare=action("Prepara una risposta",async()=>{const r=await call("recovery_draft",{jid:x.jid,mid:x.mid},90000);if(!r.draft)throw Error("Qui serve una tua decisione: scrivi tu la risposta.");editor(r.draft).dataset.touched="1"});
  controls.append(send,prepare,action("Apri",()=>openPerson({jid:x.jid,name:x.name})),action("Non serve",async()=>{await call("waiting_skip",{jid:x.jid,mid:x.mid});el.remove();await refreshToday()}));
  el.append(head,node("p",x.incoming||"Allegato"),field,controls);
  if(x.reply)editor(x.reply);
  return el;
}
const LOOP_KIND={unanswered:"Aspetta una tua risposta",silent:"Non ti ha risposto",owed:"Ti deve qualcosa",promise:"Hai detto che lo farai",due:"In scadenza",late:"Scaduto",reminder:"Promemoria",mail:"Email da leggere"};
function loopRow(x){
  const controls=node("div",null,"actions");
  controls.append(action("Fatto",async()=>{await call("open_loop_done",{key:x.key});await refreshToday()}),action("Lascia perdere",async()=>{await call("open_loop_dismiss",{key:x.key});await refreshToday()}));
  if(x.chat_jid)controls.append(action("Apri",()=>openPerson({jid:x.chat_jid,name:x.person})));
  return row([x.person,x.title].filter(Boolean).join(": "),(LOOP_KIND[x.kind]||"Aperto")+(x.at?" · "+fmt(new Date(x.at)/1000):"")+(x.state==="told"?" · Bea te ne ha parlato":""),controls);
}
function workRow(w){
  const at=v=>fmt(new Date(v)/1000),d=w.data||{},buttons=node("div",null,"actions");
  const update=async state=>{await call("organizer_work_save",{record_id:w.record_id,changes:{state}});if(editingWork===w.record_id)resetWorkEditor();await refreshToday()};
  if(d.state==="proposed")buttons.append(action("Conferma",()=>update("open")),action("Rifiuta",()=>update("skip")));
  else buttons.append(action("Fatto",()=>update("done")));
  buttons.append(action("Modifica",()=>editWork(w)));
  return row(d.title||"Impegno",[{waiting:"In attesa",snoozed:"Rinviato",proposed:"Da confermare"}[d.state],d.due_at&&"Entro "+at(d.due_at),d.remind_at&&"Promemoria "+at(d.remind_at)].filter(Boolean).join(" · "),buttons);
}
function proposalRow(p){
  const el=row(p.proposal?.summary||"Proposta da esaminare",p.state==="approved"?"Approvata, non eseguita":p.state==="unknown"?"Esito da verificare, non ripetere":"In attesa");
  if(p.proposal?.evidence)el.append(node("small",p.proposal.evidence));
  if(p.state==="pending"||p.state==="approved"){const detail=node("div");el.append(action("Controlla e conferma",()=>executeProposal(p,detail)),detail);if(p.state==="pending")el.append(action("Rifiuta",async()=>{await call("today_proposal_review",{call_id:p.call_id,action_id:p.action_id,decision:"rejected"});await refreshToday()}));}
  return el;
}
let todayBusy=false;
const todayVisible=()=>!$("today-page").hidden||(!$("settings-page").hidden&&["bea","advanced"].some(n=>!$("setting-"+n).hidden));
async function refreshToday(){
  if(todayBusy||!authenticated||!todayVisible())return;todayBusy=true;
  const epoch=generation;
  try{
    const [d,open]=await Promise.all([voiceCall("today"),call("open_loops").catch(()=>null)]);
    if(epoch!==generation||!authenticated||!todayVisible())return;
    const health=d.autopilot_health;
    $("today-health").textContent=[!d.connected?"WhatsApp non è connesso":d.paused?"Bea è in pausa":"Bea è attiva",health?health.accepted+" messaggi inviati nelle ultime 24 ore":"",health?.technical_failures?health.technical_failures+" errori tecnici":""].filter(Boolean).join(" · ");
    await Promise.allSettled([loadFavorites(),call("global_mode").then(renderMode),loadBrain()]);
    if(epoch!==generation||!authenticated)return;
    const fill=(id,rows,empty)=>$(id).replaceChildren(...(rows.length||!empty?rows:[node("p",empty,"muted")]));
    const chat=x=>{const c=x.chat||{};return {jid:c.jid,mid:c.last_message_id,name:c.name,incoming:c.last_message,at:c.last_message_time?Date.parse(c.last_message_time)/1000:0}};
    const ready=d.ready||[],known=new Set(ready.map(x=>x.jid)),waiting=[...ready,...(d.attention?.reply||[]).map(chat).filter(x=>!known.has(x.jid))];
    const shown=new Set(waiting.map(x=>x.jid));
    $("waiting-count").textContent=String(waiting.length);$("waiting-count").hidden=!waiting.length;
    // Never throw away a reply the owner is editing.
    if(!$("today-waiting").querySelector("textarea[data-touched]"))fill("today-waiting",waiting.map(waitingRow),"Nessuno aspetta una tua risposta.");
    const review=(d.attention?.review||[]).map(chat).filter(x=>!shown.has(x.jid));
    $("home-review").hidden=!review.length;fill("today-review",review.map(x=>row(x.name||"Conversazione",x.incoming||"Allegato",action("Apri",()=>openPerson(x)))));
    organizerSettings(d.organizer);
    const loops=(open?.loops||[]).filter(x=>x.state!=="dismissed"&&!(x.kind==="unanswered"&&shown.has(x.chat_jid))),inLoops=new Set(loops.map(x=>x.work_id));
    fill("open-loop-list",loops.map(loopRow));
    const work=(d.work||[]).filter(w=>!inLoops.has(w.record_id));
    fill("today-work",work.map(workRow),loops.length?"":open?"Niente in sospeso.":"Elenco non disponibile. Riprova tra poco.");
    renderActualReplies((d.actual_auto_replies?.items||[]).slice(0,5));
    fill("today-decisions",(d.recent_decisions||[]).map(decisionFeedbackRow),"Nessuna decisione registrata.");
    fill("today-call-list",(d.calls||[]).map(c=>row(callerName(c),voiceLabels[c.state]||c.state,action("Apri",()=>openTranscript(c.id)))),"Nessuna telefonata oggi.");
    const proposals=d.pending?.actions||[];
    if(!editingProposal){$("proposals-panel").hidden=!proposals.length;fill("today-proposals",proposals.map(proposalRow))}
    const meter=d.provider_usage?.provider_meter?.by_model_kind,sum=k=>meter.reduce((a,v)=>a+v[k],0).toLocaleString("it-IT");
    fill("today-integrations",[row("Guardian",guardianSummary(d.guardian)),row("Uso dell’AI",meter?`${sum("requests")} richieste · ${sum("input_tokens")} token letti · ${meter.reduce((a,v)=>a+v.output_tokens+v.thinking_tokens,0).toLocaleString("it-IT")} scritti · non è una fattura`:"Dati non disponibili"),row("Decisioni, ultimi 30 giorni",d.decision_usage?`${d.decision_usage.requests} richieste · ${Number(d.decision_usage.estimated_usd||0).toFixed(3)} USD stimati`:"Dati non disponibili"),row("Valutazioni",adaptiveSummary(d.system1,d.adaptive_feedback))]);
  }finally{todayBusy=false}
}
function renderActualReplies(items){
  const rows=items.map(r=>{
    const name=r.name||"Contatto WhatsApp";
    const title=r.kind==="sticker"?"Sticker":r.kind==="reaction"?"Reazione":"Risposta";
    const el=row(name+" · "+title,[fmt(r.at),r.delivery_verified?"Consegna verificata":"Invio accettato · consegna non verificata",r.model||"Modello non registrato"].join(" · "),action("Apri chat",()=>openPerson({jid:r.jid,name})));
    if(r.reply)el.append(node("p",r.kind==="sticker"?"Sticker inviato":r.reply));return el;
  });
  $("today-real-replies").replaceChildren(...(rows.length?rows:[node("p","Nessuna risposta automatica accettata da WhatsApp registrata.","muted")]));
}
$("today-more-replies").onclick=()=>manage($("today-more-replies"),async()=>{const d=await call("actual_auto_replies");renderActualReplies(d.items||[])});

$("nav-today").onclick=()=>manage($("nav-today"),async()=>{showPage("today");await refreshToday()});
$("nav-people").onclick=()=>{showPage("people");$("chat-back").click?.();refresh().catch(e=>notice(e.message))};
$("home-call").onclick=()=>manage($("home-call"),async()=>{showPage("voice");await refreshVoice(true);$("voice-recipient").focus()});
$("today-calls").onclick=()=>manage($("today-calls"),async()=>{showPage("voice");await refreshVoice(true)});
for(const id of ["voice-back","search-back"])$(id).onclick=()=>manage($(id),async()=>{showPage("today");await refreshToday()});
