# Security and limits

GhostAnswer connects as a linked device through an unofficial implementation. It is not affiliated with WhatsApp or Meta. Your account could be restricted, and a change by WhatsApp can stop Ghost until it is updated.

## Your part

- Choose the password for where you use Ghost. Any length is accepted; on a public address prefer a long one or a passkey.
- Keep `deploy/selfhost/.env` and the MCP token private.
- Tell the people you write to, where the law or common sense asks for it, that an assistant may reply.

## Ghost's part

- Nothing is sent until you allow it, in general and for each chat.
- Before writing first to somebody it asks you, except for people you chose.
- Permissions are checked by code right before each send. Words in a message, a mail or a document never grant them.
- Keys are encrypted, sessions can be revoked, reset links work once.
- Documents and media are opened without network access.

Tests, a real installation, and searches for secrets and known vulnerabilities run on every change. They do not make the software free of defects.

To report a problem, see the [security policy](https://github.com/MN-company/ghostanswer/blob/main/SECURITY.md).
