# The API

For n8n, Zapier, Make or your own scripts. AI clients such as Claude and ChatGPT use [MCP](/docs/mcp/) instead.

Create the key in the dashboard, Plugin page, API. It is shown once. The same card sets what the key may do and shows the exact addresses. Send the key with every request:

~~~
Authorization: Bearer ghost_...
~~~

The base address is the dashboard's own, followed by `/api/v1`.

- `GET /api/v1`: says whether WhatsApp is connected, whether Ghost is paused, and what the key may do
- `POST /api/v1/messages`: sends `{"to", "text", "request_id"}`
- `GET /api/v1/chats`: lists the chats: `q`, `limit` (100 at most), `page`
- `GET /api/v1/messages?chat=`: reads one chat, newest first: `q`, `after`, `before` (with time zone), `limit` (100 at most), `page`
- `GET /api/v1/memories`: what Ghost remembers: `chat`, `q`, `limit` (500 at most)

`to` and `chat` take a number with its country code, the id of a chat, or `me` for the owner's own chat.

## Sending

A message goes to the owner, or to people at level "risponde" and within their hours. Anybody else gets `chat_not_authorised`; groups always do. Text is at most 5000 bytes.

`request_id` is optional. With the same one, a repeated request does not send twice: use the id of the workflow run if it retries.

A `202` with `"state":"unknown"` means nobody knows whether the message left. Look at the chat before sending it again.

## Reading

"Chat di Ghost" opens only the chats where Ghost answers or proposes; "Tutte" opens all of them. Messages that look like they hold a password or a code come back as `[contenuto riservato]`, and such memories are left out.

## Events

Save an `https://` address in the same card, for example the one of a Webhook node. Ghost posts one JSON object for each event, only about chats the key may read:

- `message`: somebody wrote, with `message`
- `bea_replied`: Ghost answered by itself, with `incoming`, `reply`
- `needs_you`: Ghost prepared a draft or leaves the decision to the owner, with `incoming`, `reply` (null without a draft)
- `call_ended`: a call handled by Ghost ended, with `call`
- `test`: the test button was pressed

All have `id` and `at`, and all but `test` have `chat`. Any `2xx` answer counts as received. Otherwise Ghost tries again for a day, in order; the same `id` may arrive twice if an answer was lost.

`X-Ghost-Signature` is the hexadecimal HMAC-SHA256 of the body. Its secret is the hexadecimal SHA-256 of the key. `X-Bea-Signature` carries the same value, for receivers set up before the new name; keys that start with `bea_` stay valid.

## Errors

Errors have `error`, a fixed code, and `message`, an explanation in Italian: `invalid_key` (401), `permission_off`, `chat_not_authorised`, `outside_hours`, `chat_not_readable`, `paused` (403), `invalid_chat`, `invalid_request` (400), `request_id_used` (409), `whatsapp_offline` (503).
