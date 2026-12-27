# Security

Report a vulnerability through [GitHub private reporting](https://github.com/MN-company/whatsapp-copilot/security/advisories/new). Do not open a public issue, and do not attach tokens, chats or phone numbers.

Only the latest version on `main` gets fixes.

## What protects an installation

- `./ghostanswer install` makes separate random keys for each installation, in a file only you can read (`deploy/selfhost/.env`).
- Only Caddy is reachable from outside, over HTTPS. The backend has no public port.
- The dashboard needs your password or a passkey. Sessions can be revoked, and reset links work once and expire after an hour.
- Service keys added in the dashboard are encrypted and never shown again.
- Permissions, pause and human takeover are checked in code right before each send. Text in messages, mail and documents never counts as permission.
- Documents and media are opened in a sandbox without network access.

Choose a password that suits where you use GhostAnswer: any length is accepted, so on a public address prefer a long one or a passkey.

## What is checked on every change

Rust and dashboard tests, a real installation in Docker, known vulnerabilities in the libraries and in the image, and a search for secrets in the files and in the whole Git history.
