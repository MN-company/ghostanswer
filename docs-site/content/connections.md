# Connections

Everything is in the dashboard, in the **Plugin** page. Keys are checked before they are saved, stored encrypted, and never shown again.

- **OpenRouter:** replies, photos, voice notes, search and memory.
- **Gemini:** calls, and some checks on automatic replies.
- **iCloud calendar:** your Apple ID and an app-specific password. GhostAnswer sees when you are free.
- **Google calendar and Gmail:** see below.
- **Bark:** notifications on iPhone.
- **Resend:** an email with a link when you forget the password.
- **Claude:** optional. The guardian can call a Claude Code routine of yours when its own repairs are not enough; it sends codes, durations and counts, never names or messages.

## What each plugin may do

For the calendar and Gmail you choose where Ghost may use them: with you, in chats, on calls, and with whom. At first the calendar tells people only whether you are free, and mail is for you alone. Ghost adds an event only if you allow it, and then only after your approval.

## Google calendar and Gmail

1. In Google Cloud create an OAuth client of type Web application, with the Calendar and Gmail APIs enabled.
2. Add `https://YOUR-HOST/oauth/google/callback` as redirect address.
3. Set the consent screen to "In production". In "Testing" Google ends the access after 7 days.
4. Put the client ID and secret in the dashboard and choose **Collega Google**.

Gmail is read only: Ghost cannot send, delete or mark as read.
