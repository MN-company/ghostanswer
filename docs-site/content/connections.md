# Connections

Everything is in the dashboard, in the **Plugin** page. Keys are checked before they are saved, stored encrypted, and never shown again.

- **OpenRouter:** replies, photos, voice notes, search and memory.
- **Gemini:** calls, and some checks on automatic replies.
- **iCloud:** your Apple ID and an app-specific password. Ghost reads your calendar and can change it with your OK. It can also take people's names from your address book.
- **Google:** Gmail, read only, and when you are free on your calendar. It cannot change that calendar. See below.
- **Bark:** notifications on iPhone.
- **Resend:** an email with a link when you forget the password.
- **Claude:** optional. The guardian can call a Claude Code routine of yours when its own repairs are not enough; it sends codes, durations and counts, never names or messages. You can also hand it a job: see below.
- **API:** for n8n, Zapier, Make or your own scripts. See [the API](/docs/api/).

## What each plugin may do

For the calendar and Gmail you choose where Ghost may use them: with you, in chats, on calls, and with whom. At first the calendar tells people only whether you are free, and mail is for you alone. On the iCloud calendar Ghost adds, moves or deletes an appointment only if you allow it, and each time only after you write "aggiungi", "sposta" or "elimina". It leaves alone repeating events and those with guests.

Web search is on, for you and on calls. Ghost searches public information, without private names or data.

## Google calendar and Gmail

1. In Google Cloud create an OAuth client of type Web application, with the Calendar and Gmail APIs enabled.
2. Add `https://YOUR-HOST/oauth/google/callback` as redirect address.
3. Set the consent screen to "In production". In "Testing" Google ends the access after 7 days.
4. Put the client ID and secret in the dashboard and choose **Collega Google**.

Gmail is read only: Ghost cannot send, delete or mark as read.

## Hand a job to Claude

In your chat with yourself write "chiedi a Claude di..." and what you need. Ghost starts your Claude Code routine with your exact words, and the answer comes back to the same chat. Only you can do this, never a contact or a group. It uses your Claude subscription.

1. Create a [routine](https://code.claude.com/docs/en/routines), add an API trigger and make its token.
2. In the routine's prompt write that, when the text starts with `kind: owner_task`, it must do the request below the marker and then send the answer: a `POST` to the address in the `return` line, with `Authorization: Bearer` and the key in that line, and `{"text": "..."}` as body.
3. Put the routine's address and token in the dashboard, under Claude.

Claude must reach your address, so this needs an installation with a public hostname, allowed in the routine's environment. The key works for that job only, lasts seven days and can write only to you.
