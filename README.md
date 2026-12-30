# GhostAnswer

**A personal assistant that lives in your WhatsApp.** GhostAnswer (Ghost for short) reads the chats you choose, learns how you write, prepares or sends replies in your style, reminds you what you left open, and answers calls. It runs on your own machine, for one person.

[Website and guide](https://ghostanswer.vercel.app/) · [Guida in italiano](https://ghostanswer.vercel.app/docs/quickstart-it/)

## Install

You need [Docker](https://docs.docker.com/get-docker/) and Python 3.10 or later, on Linux or macOS.

```sh
git clone https://github.com/MN-company/ghostanswer.git
cd ghostanswer
./ghostanswer install
```

Press Enter to use Ghost only on this computer, or type a hostname that points to your server. Then open the link it prints, choose a password and scan the QR code with WhatsApp, Linked devices.

Ghost sends nothing until you run `./ghostanswer sending on`, and even then only in the chats you allow.

| Command | What it does |
| --- | --- |
| `./ghostanswer status` | Says whether Ghost answers, and where |
| `./ghostanswer update` | Installs the newest version and keeps your data |
| `./ghostanswer reset-password` | Prints a link to choose a new password |
| `./ghostanswer sending on` / `off` | Lets Ghost send, or stops it |
| `./ghostanswer logs` | Follows the log |

`./bea` still works for existing installations.

For the AI features, add an [OpenRouter](https://openrouter.ai/settings/keys) key in the dashboard, in the Plugin page. A Gemini key is needed only for calls and for some checks on automatic replies. The dashboard is in Italian.

## What it does

- **Replies.** Each chat has a level: Ghost only observes, proposes a draft, or replies by itself. Before writing first to somebody it asks you, unless you trust it with that person. It stops when you step in.
- **Memory.** It learns facts from your conversations and keeps the message each one came from. A fact learned in one chat is not used in another.
- **Corrections.** When you rewrite or delete what it sent, it learns why, and shows you the lesson so you can refuse it.
- **Initiative.** In your chat with yourself it points out open questions, promises and deadlines, sets reminders and does what you ask it there.
- **Groups.** Call it with `@Ghost` in any group. It can also answer when somebody mentions you, only in the groups you choose.
- **Chat page.** Read and write your chats from the dashboard, see why Ghost answered, and correct it on the spot.
- **Calls, voice notes, photos and documents.** It can answer or place calls, and understand what people send you.
- **Calendar and mail.** iCloud or Google calendar, and Gmail read only. On iCloud it adds, moves or deletes an appointment only after you say so. You choose what Ghost may tell, where and to whom.
- **Self-repair.** A guardian restarts what stops, and tells you only when something lasts or needs you.
- **Claude.** Write "chiedi a Claude di..." and your own Claude Code routine does the job and answers in the same chat.
- **API.** A small one for n8n, Zapier or your scripts, with a [short guide](https://ghostanswer.vercel.app/docs/api/).
- **Plugins.** Add one from the community, or [write your own](https://ghostanswer.vercel.app/docs/plugins/) in JavaScript.
- **MCP.** 95 tools for ChatGPT, Claude or any MCP client, at `/mcp` on your own address.

## How it is made

| Folder | Content |
| --- | --- |
| `native/` | One Rust process: WhatsApp session, SQLite, memory, decisions, voice, MCP |
| `dashboard/` | The owner's dashboard, static files without a framework |
| `deploy/selfhost/` | Docker Compose, with automatic HTTPS |
| `plugins/` | The community's plugins, and the command to write one |
| `docs-site/` | The website and the guide |

A language model proposes; code decides. Who can receive a message, whether Ghost is paused and whether you have already replied are checked in Rust right before every send, never by a prompt.

## Before you use it

GhostAnswer connects as a linked device through an unofficial implementation. It is not affiliated with WhatsApp or Meta, and your account could be restricted. Text given to the AI features goes to the providers you configure. This is a personal project in active development: tests run on every change, but they cannot prove how your account, calls or phone will behave.

Released under the [MIT license](LICENSE); the fonts keep their own open license, next to each file. See also [Security](SECURITY.md).
