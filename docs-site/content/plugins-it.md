# Scrivere un plugin

Un plugin è un piccolo programma JavaScript che Ghost esegue per il suo proprietario. Può fare qualcosa quando glielo chiedi, reagire a un messaggio, o partire a una certa ora. Bastano due file: `plugin.json` dice cosa fa e cosa chiede, `index.js` è il codice.

Serve Node 22.13 o successivo. Non serve avere Ghost in funzione.

~~~
git clone https://github.com/MN-company/ghostanswer.git
cd ghostanswer
node plugins/plugin.mjs new mio-plugin
node plugins/plugin.mjs run plugins/community/mio-plugin latest_release
~~~

`new` crea un plugin che funziona già: cambialo finché diventa il tuo. Aggiungi `--ts` per scriverlo in TypeScript, e poi usa `build` dopo ogni modifica.

## La descrizione

~~~
{
  "ghost": 1,
  "id": "spesa",
  "name": "Spesa",
  "about": "La tua lista della spesa.",
  "version": "1.0.0",
  "permissions": { "network": { "hosts": ["api.example.com"], "write": true } },
  "settings": [{ "key": "token", "label": "Chiave", "type": "secret" }],
  "actions": [{
    "id": "add_item",
    "name": "Aggiungi alla lista",
    "about": "Aggiunge una cosa alla lista della spesa",
    "changes": true,
    "input": { "type": "object", "required": ["item"], "properties": { "item": { "type": "string" } } }
  }]
}
~~~

- `actions`: cosa si può chiedere a Ghost. `about` spiega al modello quando usarla, `input` è uno schema JSON. Con `"changes": true` Ghost mostra prima cosa sta per fare, e lo fa solo dopo che scrivi "conferma". Con `false` il codice può solo leggere: una richiesta diversa da GET viene rifiutata.
- `on`: gli eventi che lo fanno partire, tra `message`, `replied`, `needs_you` e `call_ended`.
- `schedule`: `{"at": "07:30"}` ogni giorno, oppure `{"every_minutes": 60}`, almeno 5.
- `settings`: quello che compila il proprietario, di tipo `text`, `number`, `boolean`, `choice` con le sue `options`, oppure `secret`. Aggiungi `"optional": true` se può restare vuoto. I segreti sono conservati cifrati e mai più mostrati.
- `permissions`: `network` con gli `hosts` esatti, e `write` se lì cambia qualcosa; `messages` per ricevere gli eventi; `tell` per scrivere al proprietario; `draft` per proporre un messaggio per qualcuno.

## Il codice

~~~
export default {
  actions: {
    async add_item(input, ghost) {
      const r = await ghost.fetch("https://api.example.com/list", {
        method: "POST",
        headers: { authorization: `Bearer ${ghost.settings.token}` },
        body: { item: input.item },
      });
      if (!r.ok) throw new Error(`La lista ha risposto ${r.status}`);
      return r.json();
    },
  },
};
~~~

Quello che un'azione restituisce, Ghost lo racconta con parole sue. Gli eventi vanno in `on`, per esempio `on: { async message(event, ghost) { ... } }`, e l'orario in `schedule(ghost)`.

`ghost` è tutto quello che un plugin ha a disposizione:

- `ghost.settings`, `ghost.now`, `ghost.timezone`
- `ghost.fetch(url, options)`: come quello del browser, con in più `query`. Un oggetto in `body` parte come JSON
- `ghost.tell(text)`: scrive al proprietario, nella sua chat con se stesso
- `ghost.draft(chat, text, why)`: propone un messaggio, che parte solo se il proprietario scrive "invia"
- `ghost.store`: `get`, `set`, `delete` e `keys`, per quello che deve ricordare, fino a 1 MB

L'elenco completo, con i tipi, è in `plugins/ghost.d.ts`. Non ci sono file, timer o pacchetti: se ti serve una libreria, includila in `index.js`, che può arrivare a 100 KB.

## Cosa protegge il proprietario

Ogni esecuzione è un processo separato, senza file né rete, che viene fermato se impiega troppo tempo o troppa memoria. Un plugin che sbaglia o non finisce mai non ferma Ghost. Ogni richiesta passa da Ghost, che controlla cosa il plugin ha dichiarato e cosa il proprietario ha permesso.

Un plugin nuovo è spento, e non legge nessun messaggio finché non scegli quali chat. Se un aggiornamento chiede di più, torna spento.

Un plugin che legge i messaggi e usa la rete potrebbe mandarli a quell'indirizzo: Ghost lo scrive accanto al permesso. Installa solo quello di cui ti fidi.

## Provarlo e condividerlo

`node plugins/plugin.mjs check` legge la descrizione e il codice, e dice cosa non va. `run` prova un'azione, un evento (`run <cartella> message "testo"`) o `schedule`, con le impostazioni di `settings.local.json`.

Per provarlo in Ghost apri **Plugin**, **Aggiungi un plugin**, **Da un file**, e scegli i due file.

Per condividerlo apri una pull request con la tua cartella in `plugins/community`. Lì parte lo stesso controllo, e una persona legge il codice. Una volta accettato compare nella dashboard di tutti, sotto **Dalla community**. Alza `version` a ogni aggiornamento: ognuno decide quando installarlo.
