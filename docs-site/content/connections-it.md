# Collegamenti

Si fa tutto dalla dashboard, nella pagina **Plugin**. Le chiavi vengono controllate prima di essere salvate, conservate cifrate e mai più mostrate.

- **OpenRouter:** risposte, foto, vocali, ricerca e memoria.
- **Gemini:** chiamate e alcuni controlli sulle risposte automatiche.
- **iCloud:** il tuo account Apple e una password specifica per le app. Ghost legge il calendario e può cambiarlo con il tuo ok. Può anche prendere i nomi delle persone dalla rubrica.
- **Google:** Gmail in sola lettura, e quando sei libero sul calendario. Quel calendario non può cambiarlo. Vedi sotto.
- **Bark:** notifiche su iPhone.
- **Resend:** un'email con un link quando dimentichi la password.
- **Claude:** facoltativo. Il guardiano può chiamare una tua routine di Claude Code quando le sue riparazioni non bastano; manda codici, durate e conteggi, mai nomi o messaggi. Puoi anche affidargli un compito: vedi sotto.
- **API:** per n8n, Zapier, Make o i tuoi script. Vedi [l'API](/docs/api-it/).

## Cosa può fare ogni plugin

Per il calendario e Gmail scegli dove Ghost può usarli: con te, nelle chat, al telefono, e con chi. All'inizio il calendario dice agli altri solo se sei libero, e la posta è solo per te. Sul calendario iCloud Ghost aggiunge, sposta o elimina un impegno solo se lo permetti, e ogni volta solo dopo che scrivi "aggiungi", "sposta" o "elimina". Non tocca gli eventi che si ripetono e quelli con invitati.

La ricerca web è accesa, per te e nelle telefonate. Ghost cerca informazioni pubbliche, senza nomi né dati privati.

## Calendario Google e Gmail

1. In Google Cloud crea un client OAuth di tipo Applicazione web, con le API di Calendar e Gmail attive.
2. Aggiungi `https://IL-TUO-HOST/oauth/google/callback` come indirizzo di reindirizzamento.
3. Metti la schermata di consenso su "In produzione". Su "Test" Google chiude l'accesso dopo 7 giorni.
4. Inserisci ID client e segreto nella dashboard e scegli **Collega Google**.

Gmail è in sola lettura: Ghost non può inviare, cancellare o segnare come letto.

## Affidare un compito a Claude

Nella chat con te stesso scrivi "chiedi a Claude di..." e quello che ti serve. Ghost avvia la tua routine di Claude Code con le tue parole esatte, e la risposta torna nella stessa chat. Puoi farlo solo tu, mai un contatto o un gruppo. Usa il tuo abbonamento Claude.

1. Crea una [routine](https://code.claude.com/docs/en/routines), aggiungi un trigger API e genera il suo token.
2. Nelle istruzioni della routine scrivi che, quando il testo inizia con `kind: owner_task`, deve svolgere la richiesta sotto la riga di separazione e poi mandare la risposta: una `POST` all'indirizzo nella riga `return`, con `Authorization: Bearer` e la chiave di quella riga, e `{"text": "..."}` come contenuto.
3. Inserisci indirizzo e token della routine nella dashboard, sotto Claude.

Claude deve raggiungere il tuo indirizzo, quindi serve un'installazione con un nome pubblico, permesso nell'ambiente della routine. La chiave vale solo per quel compito, dura sette giorni e può scrivere solo a te.
