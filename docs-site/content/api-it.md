# L'API

Per n8n, Zapier, Make o i tuoi script. I client AI come Claude e ChatGPT usano invece [MCP](/docs/mcp-it/).

Crea la chiave nella dashboard, pagina Plugin, API. Viene mostrata una volta sola. Nello stesso riquadro scegli cosa può fare e trovi gli indirizzi esatti. Manda la chiave a ogni richiesta:

~~~
Authorization: Bearer ghost_...
~~~

L'indirizzo di base è quello della dashboard, seguito da `/api/v1`.

- `GET /api/v1`: dice se WhatsApp è connesso, se Ghost è in pausa e cosa può fare la chiave
- `POST /api/v1/messages`: invia `{"to", "text", "request_id"}`
- `GET /api/v1/chats`: elenca le chat: `q`, `limit` (al massimo 100), `page`
- `GET /api/v1/messages?chat=`: legge una chat, dal messaggio più recente: `q`, `after`, `before` (con fuso orario), `limit` (al massimo 100), `page`
- `GET /api/v1/memories`: quello che Ghost ricorda: `chat`, `q`, `limit` (al massimo 500)

`to` e `chat` accettano un numero con il prefisso del paese, l'id di una chat, o `me` per la chat con te stesso.

## Inviare

Un messaggio va a te, oppure alle persone al livello "Risponde" e nei loro orari. Per tutti gli altri la risposta è `chat_not_authorised`, e per i gruppi sempre. Il testo può avere al massimo 5000 byte.

`request_id` è facoltativo. Con lo stesso valore, una richiesta ripetuta non invia due volte: usa l'id dell'esecuzione se il tuo flusso riprova.

Un `202` con `"state":"unknown"` vuol dire che non si sa se il messaggio è partito. Guarda la chat prima di rimandarlo.

## Leggere

"Chat di Ghost" apre solo le chat in cui Ghost risponde o propone; "Tutte" le apre tutte. I messaggi che sembrano contenere una password o un codice arrivano come `[contenuto riservato]`, e i ricordi di quel tipo non compaiono.

## Eventi

Salva nello stesso riquadro un indirizzo `https://`, per esempio quello di un nodo Webhook. Ghost manda un oggetto JSON per ogni evento, solo per le chat che la chiave può leggere:

- `message`: qualcuno ha scritto, con `message`
- `bea_replied`: Ghost ha risposto da solo, con `incoming`, `reply`
- `needs_you`: Ghost ha preparato una bozza o lascia a te la decisione, con `incoming`, `reply` (null senza bozza)
- `call_ended`: è finita una chiamata gestita da Ghost, con `call`
- `test`: hai premuto il pulsante di prova

Tutti hanno `id` e `at`, e tutti tranne `test` hanno `chat`. Qualsiasi risposta `2xx` vale come ricevuto. Altrimenti Ghost riprova per un giorno, in ordine; lo stesso `id` può arrivare due volte se una risposta si è persa.

`X-Ghost-Signature` è l'HMAC-SHA256 esadecimale del contenuto. Il suo segreto è lo SHA-256 esadecimale della chiave. `X-Bea-Signature` porta lo stesso valore, per chi era collegato prima del nuovo nome; le chiavi che iniziano con `bea_` restano valide.

## Errori

Gli errori hanno `error`, un codice fisso, e `message`, una spiegazione in italiano: `invalid_key` (401), `permission_off`, `chat_not_authorised`, `outside_hours`, `chat_not_readable`, `paused` (403), `invalid_chat`, `invalid_request` (400), `request_id_used` (409), `whatsapp_offline` (503).
