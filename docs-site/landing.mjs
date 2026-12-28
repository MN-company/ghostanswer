import {ghost, ghostEyes, ghostHem} from './ghost.mjs';

const copy = {
  it: {
    path: '/', other: '/en/', otherLang: 'en', otherLabel: 'English', guide: '/docs/quickstart-it/', guideLabel: 'Guida',
    title: 'GhostAnswer: smetti di ghostare',
    description: 'GhostAnswer risponde su WhatsApp come faresti tu, solo nelle chat che scegli. Gira sul tuo computer.',
    skip: 'Vai al contenuto', menu: 'Principale', home: 'GhostAnswer, pagina iniziale',
    h1: ['Smetti di', 'ghostare.'],
    sub: 'GhostAnswer risponde su WhatsApp come faresti tu. Solo nelle chat che scegli.',
    install: 'Installa', watch: 'Guarda la guida',
    control: 'Quanto può fare in questa chat?',
    levels: [
      ['osserva', 'Osserva', 'Legge e impara come scrivi. Qui non scrive mai.'],
      ['propone', 'Propone', 'Prepara la risposta e aspetta te. Prova a mandarla.'],
      ['risponde', 'Risponde', 'Risponde da solo. Se scrivi tu, ti lascia la chat.'],
    ],
    sent: 'Inviata, perché l’hai deciso tu.', again: 'Ricomincia',
    example: 'Esempio con persone e messaggi inventati.', scene: 'Chat di esempio con Giulia',
    friend: 'Giulia', messages: ['Ho passato l’esame!!', 'Con 30', 'Oh, ci sei?'], seen: 'visualizzato 3 giorni fa',
    draftLabel: 'Bozza di GhostAnswer', draft: 'Grandissima!! Scusa il silenzio. Te lo meriti tutto.',
    send: 'Invia', edit: 'Modifica', byGhost: 'scritto da Ghost', byYou: 'inviato da te', thanks: 'Finalmente!! Grazie',
    video: 'Video dimostrativo di GhostAnswer',
    learn: {
      h2: 'Impara da te.', intro: 'Correggilo e basta. Quando riscrivi, modifichi o cancelli un suo messaggio, cerca di capire cosa ha sbagliato.',
      beforeLabel: 'Lui voleva scrivere a Marco', before: 'Ciao Marco, ti confermo di aver ricevuto il documento. Buona giornata!',
      afterLabel: 'Tu l’hai cambiato così', after: 'arrivato, grazie mille',
      lessonLabel: 'La lezione che si tiene', lesson: 'Con Marco vai al sodo, senza formule di saluto.',
      lessonNote: 'Le lezioni sono tutte nella dashboard. Se una non ti convince, la rifiuti.',
      memoryH: 'Ogni ricordo ha un’origine.', memoryP: 'Accanto a quello che sa c’è il messaggio da cui l’ha imparato. Puoi confermarlo, correggerlo o cancellarlo.',
      source: 'comunque niente noci per me, sono allergica', sourceBy: 'Marta, nella vostra chat', fact: 'Marta è allergica alle noci.',
      apartH: 'Quello che sa di Marta non arriva a Marco.', apartP: 'Un fatto imparato in una chat non viene usato in un’altra.',
    },
    remember: {
      h2: 'Non dimentica.', intro: 'Scrivigli su WhatsApp, nella chat con te stesso. Ti dice chi aspetta una risposta, cosa hai promesso e cosa sta per scadere. Segnala i compleanni e imposta promemoria, anche “ogni lunedì alle 9”.',
      ask: 'cosa ho lasciato in sospeso?', you: 'Tu', scene: 'Esempio di conversazione con GhostAnswer',
      items: [['Luca aspetta una risposta', 'da ieri. Vuole il numero dell’idraulico.'], ['Hai promesso', 'a Nadia le foto del mare.'], ['Scade venerdì', 'l’iscrizione al corso di nuoto.']],
      then: 'prepara la risposta per Luca', reply: 'Pronta. Dimmi tu se mandarla.',
    },
    group: {
      h2: 'Nei gruppi, quando lo chiami.', intro: 'Scrivi @Ghost e chiedi. Risponde lì, usando solo i messaggi di quel gruppo e il web.', more: 'Se vuoi, risponde anche quando qualcuno ti menziona. Lo decidi gruppo per gruppo.',
      scene: 'Esempio di gruppo con GhostAnswer', nadia: 'Nadia', first: 'Io porto la torta', luca: 'Luca', second: 'Bibite prese. Il pane?', ask: '@Ghost chi porta cosa sabato?', reply: 'Ghost — Nadia la torta, Luca le bibite. Per il pane non si è offerto nessuno.',
      rows: [['Passagli un compito per Claude.', 'Scrivi “chiedi a Claude di...” e la risposta torna su WhatsApp. Serve un tuo abbonamento Claude.', '/docs/connections-it/', 'Come si prepara'], ['Leggi e scrivi dalla dashboard.', 'Nella pagina Chat i suoi messaggi hanno un altro colore, dicono perché ha risposto e si correggono sul posto.', '/docs/how-it-works-it/', 'Come funziona'], ['Collegalo ad altri programmi.', 'Un’API per n8n, Zapier, Make e i tuoi script, e un server MCP per ChatGPT e Claude.', '/docs/api-it/', 'Guida all’API']],
    },
    also: {
      h2: 'Non solo messaggi scritti.',
      lines: [['Telefona', 'per te o risponde a chi ti chiama, e si presenta come assistente AI.'], ['Ascolta', 'i vocali.'], ['Guarda', 'le foto.'], ['Legge', 'i documenti.'], ['Controlla', 'sul calendario quando sei libero, e sposta gli impegni dopo il tuo ok.'], ['Consulta', 'Gmail in sola lettura: non può inviare né cancellare niente.']],
      note: 'Le chiamate richiedono una chiave Gemini, e all’inizio non risponde al telefono. Calendario e posta li colleghi solo se vuoi, e gli impegni si spostano solo su iCloud.', link: 'Come si collegano', href: '/docs/connections-it/',
    },
    control5: {
      h2: 'Il controllo è tuo.', switchLabel: 'GhostAnswer attivo', on: 'Attivo', off: 'In pausa', switchNote: 'Un interruttore ferma tutto, in ogni chat.',
      points: [['Parte senza poter inviare.', 'Finché non accendi gli invii, legge e prepara soltanto. Poi scegli tu, chat per chat.'], ['I dati stanno da te.', 'Messaggi, ricordi e impostazioni sono in un database sul tuo computer.'], ['Prima di scrivere per primo, chiede.', 'Ti mostra il messaggio e aspetta il tuo ok. Può farlo da solo soltanto con chi scegli tu, se vi siete scritti nelle ultime tre settimane.'], ['Se scrivi tu, si ferma.', 'Appena rispondi in una chat, la lascia a te.']],
      limitsH: 'Prima di installarlo',
      limits: [
        'GhostAnswer si collega a WhatsApp con un client non ufficiale. **Il tuo account potrebbe subire restrizioni.**',
        'Per rispondere usa l’AI: **i testi necessari, le foto e i vocali vanno ai fornitori AI che configuri tu.**',
        'È un progetto personale in sviluppo attivo, quindi può avere difetti. Non è affiliato a WhatsApp o a Meta.',
      ],
      link: 'Leggi sicurezza e limiti', href: '/docs/security-it/',
    },
    setup: {
      h2: 'Installa.', needs: 'Servono Docker, Git e Python 3.10 o successivo, su Linux o macOS.',
      steps: [['Esegui questi comandi', ''], ['Apri il link che compare', 'È privato e vale un’ora. Scegli una password.'], ['Collega WhatsApp', 'Inquadra il codice QR da Dispositivi collegati. Poi aggiungi una chiave OpenRouter per l’AI.']],
      copy: 'Copia i comandi', agentH: 'Preferisci farlo fare a un agente AI?', agentP: 'Dagli questo testo.', copyAgent: 'Copia il testo',
      agent: base => `Leggi ${base}/docs/quickstart-it.md e installa GhostAnswer su questo computer. Lascia a me la password e il codice QR di WhatsApp. Controlla con ./ghostanswer status e non scrivere né chiamare nessuno per prova.`,
      links: ['Guida completa', 'Codice su GitHub', '95 strumenti MCP'],
    },
    footer: 'Progetto indipendente, non affiliato a WhatsApp o a Meta.', security: 'Sicurezza', asText: 'Guida in testo semplice', footerNav: 'Altri link',
  },
  en: {
    path: '/en/', other: '/', otherLang: 'it', otherLabel: 'Italiano', guide: '/docs/quickstart/', guideLabel: 'Guide',
    title: 'GhostAnswer: stop ghosting people',
    description: 'GhostAnswer replies on WhatsApp the way you would, only in the chats you choose. It runs on your computer.',
    skip: 'Skip to content', menu: 'Main', home: 'GhostAnswer home',
    h1: ['Stop', 'ghosting.'],
    sub: 'GhostAnswer replies on WhatsApp the way you would. Only in the chats you choose.',
    install: 'Install', watch: 'Read the guide',
    control: 'How much can it do in this chat?',
    levels: [
      ['osserva', 'Watch', 'It reads and learns how you write. It never writes here.'],
      ['propone', 'Suggest', 'It prepares the reply and waits for you. Try sending it.'],
      ['risponde', 'Reply', 'It replies by itself. If you write, it leaves the chat to you.'],
    ],
    sent: 'Sent, because you said so.', again: 'Start again',
    example: 'Example with invented people and messages.', scene: 'Example chat with Giulia',
    friend: 'Giulia', messages: ['I passed the exam!!', 'Top marks', 'Hey, you there?'], seen: 'seen 3 days ago',
    draftLabel: 'Draft by GhostAnswer', draft: 'You’re amazing!! Sorry I went quiet. You earned it.',
    send: 'Send', edit: 'Edit', byGhost: 'written by Ghost', byYou: 'sent by you', thanks: 'Finally!! Thank you',
    video: 'GhostAnswer demo video',
    learn: {
      h2: 'It learns from you.', intro: 'Just correct it. When you rewrite, edit or delete one of its messages, it tries to work out what it got wrong.',
      beforeLabel: 'What it wanted to tell Marco', before: 'Hi Marco, I confirm that I have received the document. Have a nice day!',
      afterLabel: 'What you changed it to', after: 'got it, thanks a lot',
      lessonLabel: 'The lesson it keeps', lesson: 'With Marco, get to the point. No formal greetings.',
      lessonNote: 'Every lesson is in the dashboard. If you disagree with one, refuse it.',
      memoryH: 'Every memory has a source.', memoryP: 'Next to each thing it knows is the message it learned it from. You can confirm, correct or delete it.',
      source: 'no walnuts for me though, I’m allergic', sourceBy: 'Marta, in your chat', fact: 'Marta is allergic to walnuts.',
      apartH: 'What it knows about Marta never reaches Marco.', apartP: 'A fact learned in one chat is not used in another.',
    },
    remember: {
      h2: 'It doesn’t forget.', intro: 'Write to it on WhatsApp, in your chat with yourself. It tells you who is waiting for an answer, what you promised and what is due. It points out birthdays and sets reminders, even “every Monday at 9”.',
      ask: 'what have I left hanging?', you: 'You', scene: 'Example conversation with GhostAnswer',
      items: [['Luca is waiting', 'since yesterday. He wants the plumber’s number.'], ['You promised', 'Nadia the beach photos.'], ['Due on Friday:', 'signing up for the swimming course.']],
      then: 'prepare the reply to Luca', reply: 'Ready. Tell me if I should send it.',
    },
    group: {
      h2: 'In groups, when you call it.', intro: 'Write @Ghost and ask. It answers there, using only that group’s messages and the web.', more: 'If you want, it also answers when somebody mentions you. You decide group by group.',
      scene: 'Example group with GhostAnswer', nadia: 'Nadia', first: 'I’m bringing the cake', luca: 'Luca', second: 'Got the drinks. Bread?', ask: '@Ghost who brings what on Saturday?', reply: 'Ghost — Nadia the cake, Luca the drinks. Nobody has offered to bring bread.',
      rows: [['Give it a job for Claude.', 'Write “ask Claude to...” and the answer comes back to WhatsApp. It needs your own Claude subscription.', '/docs/connections/', 'How to set it up'], ['Read and write from the dashboard.', 'On the Chat page its messages have another colour, say why it answered, and can be corrected on the spot.', '/docs/how-it-works/', 'How it works'], ['Connect it to other programs.', 'An API for n8n, Zapier, Make and your own scripts, and an MCP server for ChatGPT and Claude.', '/docs/api/', 'API guide']],
    },
    also: {
      h2: 'Not just written messages.',
      lines: [['It calls', 'for you or answers your phone, and introduces itself as an AI assistant.'], ['It listens', 'to voice notes.'], ['It looks', 'at photos.'], ['It reads', 'documents.'], ['It checks', 'your calendar to see when you’re free, and moves appointments after your OK.'], ['It consults', 'Gmail, read only: it can’t send or delete anything.']],
      note: 'Calls need a Gemini key, and at first it doesn’t answer the phone. You connect calendar and mail only if you want to, and appointments can be moved only on iCloud.', link: 'How to connect them', href: '/docs/connections/',
    },
    control5: {
      h2: 'You’re in control.', switchLabel: 'GhostAnswer active', on: 'Active', off: 'Paused', switchNote: 'One switch stops everything, in every chat.',
      points: [['It starts unable to send.', 'Until you turn sending on, it only reads and prepares. Then you choose, chat by chat.'], ['Your data stays with you.', 'Messages, memories and settings are in a database on your computer.'], ['Before writing first, it asks.', 'It shows you the message and waits for your OK. It can do it alone only with people you choose, if you both wrote in the last three weeks.'], ['If you write, it stops.', 'As soon as you reply in a chat, it leaves it to you.']],
      limitsH: 'Before you install it',
      limits: [
        'GhostAnswer connects to WhatsApp through an unofficial client. **Your account could be restricted.**',
        'It uses AI to reply: **the texts it needs, photos and voice notes go to the AI providers you configure.**',
        'It is a personal project in active development, so it can have defects. It is not affiliated with WhatsApp or Meta.',
      ],
      link: 'Read security and limits', href: '/docs/security/',
    },
    setup: {
      h2: 'Install it.', needs: 'You need Docker, Git and Python 3.10 or later, on Linux or macOS.',
      steps: [['Run these commands', ''], ['Open the link it prints', 'It is private and works for one hour. Choose a password.'], ['Connect WhatsApp', 'Scan the QR code from Linked devices. Then add an OpenRouter key for the AI.']],
      copy: 'Copy commands', agentH: 'Rather have an AI agent do it?', agentP: 'Give it this text.', copyAgent: 'Copy text',
      agent: base => `Read ${base}/docs/quickstart.md and install GhostAnswer on this computer. Leave the password and the WhatsApp QR code to me. Check it with ./ghostanswer status, and never message or call anyone as a test.`,
      links: ['Full guide', 'Code on GitHub', '95 MCP tools'],
    },
    footer: 'Independent project, not affiliated with WhatsApp or Meta.', security: 'Security', asText: 'Guide as plain text', footerNav: 'More links',
  },
};

const strong = text => text.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>');
const brand = t => `<a class="brand" href="${t.path}" aria-label="${t.home}">${ghost()}<span>GhostAnswer</span></a>`;

const header = (t, repo) => `
<header class="site-head"><nav class="shell" aria-label="${t.menu}">
  ${brand(t)}
  <div class="site-links"><a href="${t.guide}">${t.guideLabel}</a><a class="wide-only" href="${repo}">GitHub</a><a href="${t.other}" lang="${t.otherLang}" hreflang="${t.otherLang}">${t.otherLabel}</a></div>
</nav></header>`;

const hero = t => `
<section class="hero"><div class="shell hero-grid">
  <div class="hero-copy">
    <h1>${t.h1.map(line => `<span>${line}</span>`).join(' ')}</h1>
    <p class="hero-sub">${t.sub}</p>
    <p class="hero-actions"><a class="button" href="#install">${t.install}</a><a class="plain-link" href="${t.guide}">${t.watch}</a></p>
  </div>
  <div class="dial">
    <fieldset><legend>${t.control}</legend>
      <div class="dial-options">${t.levels.map(([id, label]) => `<span><input type="radio" name="level" id="level-${id}" value="${id}" autocomplete="off"${id === 'propone' ? ' checked' : ''}><label for="level-${id}">${label}</label></span>`).join('')}</div>
    </fieldset>
    <p class="dial-caption" aria-live="polite">${t.levels.map(([id, , text]) => `<span class="when-${id}">${text}</span>`).join('')}<span class="when-sent">${t.sent} <button type="button" class="link-button" data-again>${t.again}</button></span></p>
  </div>
  <div class="scene" role="group" aria-label="${t.scene}">
    <p class="scene-head"><strong>${t.friend}</strong><span>${t.example}</span></p>
    <div class="incoming">${t.messages.map(m => `<p class="bubble friend">${m}</p>`).join('')}</div>
    <p class="seen"><svg viewBox="0 0 26 14" aria-hidden="true"><path d="M1.5 7.5 6 12 16 2M12 10.5l1.5 1.5 10-10"/></svg>${t.seen}</p>
    <div class="reply"><p class="bubble mine" tabindex="-1" data-reply>${t.draft}</p><p class="reply-by"><span class="by-ghost">${t.byGhost}</span><span class="by-you">${t.byYou}</span></p><p class="bubble friend">${t.thanks}</p></div>
    <div class="hero-ghost"><div class="hero-ghost-in">
      ${ghost({belly: 22, eyes: 64})}
      <div class="draft"><p data-draft>${t.draft}</p><textarea data-editor aria-label="${t.draftLabel}" maxlength="70" hidden></textarea>
        <div class="draft-actions"><button type="button" class="button ink" data-send>${t.send}</button><button type="button" class="link-button" data-edit>${t.edit}</button></div></div>
    </div></div>
  </div>
</div></section>`;

const video = (t, {hasPoster}) => `
<section class="video"><div class="shell"><video controls muted playsinline preload="none"${hasPoster ? ' poster="/demo-poster.jpg"' : ''} aria-label="${t.video}"><source src="/demo.mp4" type="video/mp4"></video></div></section>`;

const learn = ({learn: t}) => `
<section class="learn"><div class="shell">
  <div class="learn-head"><h2>${t.h2}</h2><p>${t.intro}</p></div>
  <div class="fix">
    <figure class="fix-before"><figcaption>${t.beforeLabel}</figcaption><p class="bubble"><del>${t.before}</del></p></figure>
    <figure class="fix-after"><figcaption>${t.afterLabel}</figcaption><p class="bubble"><ins>${t.after}</ins></p></figure>
    <div class="fix-lesson">${ghost()}<div><p>${t.lessonLabel}</p><p class="lesson">${t.lesson}</p><p>${t.lessonNote}</p></div></div>
  </div>
  <div class="memory">
    <div class="memory-text"><h3>${t.memoryH}</h3><p>${t.memoryP}</p></div>
    <figure class="memory-proof"><blockquote class="bubble friend">${t.source}</blockquote><figcaption>${t.sourceBy}</figcaption><p class="fact">${t.fact}</p></figure>
  </div>
  <div class="apart"><h3>${t.apartH}</h3><p>${t.apartP}</p></div>
</div></section>`;

const remember = ({remember: t}) => `
<section class="remember"><div class="shell remember-grid">
  <div class="remember-text"><h2>${t.h2}</h2><p>${t.intro}</p></div>
  <div class="self-chat" role="group" aria-label="${t.scene}">
    <p class="bubble mine">${t.ask}</p>
    <div class="ghost-says">${ghostEyes}<ul>${t.items.map(([key, rest]) => `<li><mark>${key}</mark> ${rest}</li>`).join('')}</ul>${ghostHem}</div>
    <p class="bubble mine">${t.then}</p>
    <p class="bubble ghost-line">${t.reply}</p>
  </div>
</div></section>`;

const group = ({group: t}) => `
<section class="group"><div class="shell">
  <div class="group-grid">
    <div class="remember-text"><h2>${t.h2}</h2><div><p>${t.intro}</p><p>${t.more}</p></div></div>
    <div class="group-chat" role="group" aria-label="${t.scene}">
      <p class="who">${t.nadia}</p><p class="bubble friend">${t.first}</p>
      <p class="who">${t.luca}</p><p class="bubble friend">${t.second}</p>
      <p class="bubble mine">${t.ask}</p>
      <p class="bubble mine from-ghost">${t.reply}</p>
    </div>
  </div>
  ${t.rows.map(([head, text, link, label]) => `<div class="apart"><h3>${head}</h3><p>${text} <a href="${link}">${label}</a></p></div>`).join('')}
</div></section>`;

const also = ({also: t}) => `
<section class="also"><div class="shell">
  <h2>${t.h2}</h2>
  <p class="also-lines">${t.lines.map(([verb, rest]) => `<span><strong>${verb}</strong> ${rest}</span>`).join(' ')}</p>
  <p class="also-note">${t.note} <a href="${t.href}">${t.link}</a></p>
</div></section>`;

const control = ({control5: t}) => `
<section class="control">
  <div class="control-split">
    <div class="control-switch"><div>
      <input type="checkbox" role="switch" id="power" aria-label="${t.switchLabel}" autocomplete="off" checked>
      ${ghost()}
      <label for="power"><span class="knob"></span></label>
      <p class="power-state" aria-hidden="true"><span class="is-on">${t.on}</span><span class="is-off">${t.off}</span></p>
      <p>${t.switchNote}</p>
    </div></div>
    <div class="control-text"><h2>${t.h2}</h2>${t.points.map(([head, rest]) => `<p><strong>${head}</strong> ${rest}</p>`).join('')}</div>
  </div>
  <div class="shell limits"><h3>${t.limitsH}</h3><div>${t.limits.map(p => `<p>${strong(p)}</p>`).join('')}<p><a href="${t.href}">${t.link}</a></p></div></div>
</section>`;

const setup = (t, {repo, base}) => {
  const s = t.setup, commands = `git clone ${repo}.git\ncd ghostanswer\n./ghostanswer install`;
  const block = (id, text, label) => `<div class="code"><pre id="${id}" tabindex="0"><code>${text}</code></pre><button type="button" class="button" data-copy="${id}">${label}</button><span class="copy-status" role="status"></span></div>`;
  return `
<section class="setup" id="install"><div class="shell">
  <div class="setup-head"><h2>${s.h2}</h2><p>${s.needs}</p></div>
  <ol class="steps">${s.steps.map(([head, text], i) => `<li><h3>${head}</h3>${i ? `<p>${text}</p>` : block('install-commands', commands, s.copy)}</li>`).join('')}</ol>
  <div class="agent"><div><h3>${s.agentH}</h3><p>${s.agentP}</p></div>${block('agent-prompt', s.agent(base), s.copyAgent)}</div>
  <p class="setup-links"><a href="${t.guide}">${s.links[0]}</a><a href="${repo}">${s.links[1]}</a><a href="/docs/tools/">${s.links[2]}</a></p>
</div></section>`;
};

const footer = (t, {version}) => `
<footer class="site-foot"><div class="shell">
  <div>${brand(t)}<p>${t.footer}</p></div>
  <nav aria-label="${t.footerNav}"><a href="${t.guide}">${t.guideLabel}</a><a href="${t.control5.href}">${t.security}</a><a href="/llms.txt">${t.asText}</a><a href="${t.other}" lang="${t.otherLang}" hreflang="${t.otherLang}">${t.otherLabel}</a></nav>
  <p>v${version}</p>
</div></footer>`;

/** The whole public page in one language. `site` is {base, repo, version, hasVideo, hasPoster}. */
export function landing(lang, site) {
  const t = copy[lang];
  return `<!doctype html>
<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="theme-color" content="#2F4BFF">
<title>${t.title}</title><meta name="description" content="${t.description}">
<meta property="og:type" content="website"><meta property="og:title" content="${t.title}"><meta property="og:description" content="${t.description}"><meta property="og:url" content="${site.base}${t.path}">
<link rel="canonical" href="${site.base}${t.path}"><link rel="alternate" hreflang="it" href="${site.base}/"><link rel="alternate" hreflang="en" href="${site.base}/en/"><link rel="alternate" hreflang="x-default" href="${site.base}/">
<link rel="icon" href="/mark.svg" type="image/svg+xml"><link rel="preload" href="/geist.woff2" as="font" type="font/woff2" crossorigin><link rel="stylesheet" href="/styles.css"><link rel="describedby" href="/llms.txt" type="text/plain"></head>
<body class="landing"><a class="skip" href="#main">${t.skip}</a>${header(t, site.repo)}
<main id="main">${hero(t)}${site.hasVideo ? video(t, site) : ''}${learn(t)}${remember(t)}${group(t)}${also(t)}${control(t)}${setup(t, site)}</main>${footer(t, site)}
<script src="/site.js" defer></script></body></html>
`;
}
