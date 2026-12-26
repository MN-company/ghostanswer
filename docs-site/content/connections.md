# Connections

Everything is in the dashboard, under **Impostazioni, Connessioni**. Keys are checked before they are saved, stored encrypted, and never shown again.

- **OpenRouter:** replies, photos, voice notes, search and memory.
- **Gemini:** calls, and some checks on automatic replies.
- **iCloud calendar:** your Apple ID and an app-specific password. Bea sees when you are free.
- **Google calendar and Gmail:** see below.
- **Bark:** notifications on iPhone.

## Google calendar and Gmail

1. In Google Cloud create an OAuth client of type Web application, with the Calendar and Gmail APIs enabled.
2. Add `https://YOUR-HOST/oauth/google/callback` as redirect address.
3. Set the consent screen to "In production". In "Testing" Google ends the access after 7 days.
4. Put the client ID and secret in the dashboard and choose **Collega Google**.

Bea reads free and busy times and unread mail. It never sends mail and never uses mail in replies to other people.
