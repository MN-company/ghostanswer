# Come funziona GhostAnswer

## Tre livelli per ogni chat

- **Osserva:** GhostAnswer legge e impara, e non scrive mai.
- **Propone:** Ghost prepara una risposta e aspetta te.
- **Risponde:** Ghost risponde da solo.

Il livello lo scegli dalla dashboard, chat per chat. Se in una chat scrivi tu, Ghost la lascia a te. L'interruttore in alto nella dashboard mette in pausa tutto.

## Quando Ghost scrive per primo

Al livello **Risponde**, Ghost può proporre un primo messaggio quando c'è un motivo, per esempio una domanda rimasta aperta. Ti mostra il testo nella chat con te stesso e lo manda solo se scrivi "invia". Senza risposta, la proposta scade dopo 12 ore.

Nella pagina di una persona puoi accendere **Può scrivere per primo senza chiedermi**. Allora Ghost le scrive per primo da solo, ma solo se vi siete scritti entrambi nelle ultime tre settimane, e mai due volte senza risposta. In tutti gli altri casi continua a chiedere.

## Come nasce una risposta

1. Il codice controlla la chat, il suo livello, la pausa e se hai già risposto tu.
2. Ghost raccoglie i messaggi recenti, i ricordi confermati di quella chat ed esempi di come scrivi lì.
3. Un modello linguistico scrive la risposta, oppure dice che è meglio chiedere a te.
4. Ghost ti chiede quando la risposta prenderebbe un impegno o mancano le prove. Gli argomenti delicati hanno un controllo in più.
5. Subito prima dell'invio il codice ripete i controlli del punto 1.

Se qualcuno chiede sinceramente se sta parlando con un bot, Ghost non lo nega: si ferma e lascia la chat a te.

Nelle chat con i messaggi effimeri Ghost legge e conserva quello che scrivono gli altri, e i suoi messaggi spariscono con il timer della chat. I messaggi visualizzabili una volta non li legge mai.

## Gruppi

Un gruppo parte da **Osserva** e ha gli stessi tre livelli. Con **Risponde**, Ghost scrive a nome tuo solo quando qualcuno ti menziona o risponde a te. Usa solo i messaggi di quel gruppo, e se un secondo controllo non dà l'ok chiede a te.

Puoi anche chiamarlo in qualsiasi gruppo: scrivi `@Ghost` e la tua richiesta. La risposta arriva nel gruppo, indicata come sua, oppure nella chat con te stesso se aggiungi "in privato" o se servono dati privati. Nessun altro può chiamarlo, a meno che tu non accenda **Tutti possono chiamare Ghost** nella pagina del gruppo. Per questi controlli serve una chiave Gemini.

## Impara dalle correzioni

Quando riscrivi, modifichi o cancelli un messaggio di Ghost, cambi una bozza o rispondi dove Ghost era rimasto zitto, Ghost cerca di capire cosa ha sbagliato e tiene una breve lezione per quella chat. Le lezioni sul modo di scrivere, senza nomi né fatti, possono valere ovunque. Nella dashboard le vedi tutte e puoi rifiutarle una per una.

## Memoria

Ghost trasforma i messaggi in fatti brevi e tiene il collegamento al messaggio da cui viene ciascuno. Puoi confermarli, correggerli o cancellarli. Un fatto imparato in una chat non viene usato in un'altra. Imparare dalle vecchie conversazioni è spento finché non lo accendi, perché manda intere chat passate al fornitore AI.

## Parla con te

Scrivi a Ghost nella chat WhatsApp con te stesso, con parole normali. Ti dice chi aspetta una risposta, cosa hai promesso e cosa sta per scadere. Sa cercare, ricordare, preparare un messaggio e impostare promemoria che si ripetono, come "ogni lunedì alle 9".

Lì Ghost scrive anche per primo, per esempio per un compleanno, due impegni alla stessa ora, una persona che non senti da più del solito, o un messaggio che WhatsApp mostra solo sul telefono, spesso un codice di verifica. Nelle impostazioni puoi scegliere un'ora per il riepilogo della giornata.

Se in quella chat vuoi stare tranquillo, accendi **Rispondi solo se ti chiamo**: Ghost risponde solo se inizi con "Ghost" o scrivi `@Ghost`. I lavori più grossi puoi [passarli a Claude](/docs/connections-it/).

## La pagina Chat

La dashboard ha una pagina per leggere e scrivere nelle tue chat. I messaggi di Ghost hanno un colore proprio e dicono perché ha risposto, e puoi correggerli sul posto. Quello che scrivi lì conta come scritto da te.

## Chiamate

Ghost può fare una telefonata che gli chiedi, con uno scopo, e può rispondere a chi ti chiama. All'inizio la risposta alle chiamate è spenta. Al telefono si presenta come assistente AI. Serve una chiave Gemini.

## Dove vanno i tuoi dati

Messaggi, ricordi e impostazioni restano in un database sul tuo computer. Le parti che servono per una risposta, una foto o un vocale vanno al fornitore AI. Le richieste tramite OpenRouter vanno solo a servizi che non conservano niente e non le usano per l'addestramento. Le ricerche online mandano la domanda anche a un servizio di ricerca, che ha regole sue.
