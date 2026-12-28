# How GhostAnswer works

## Three levels for each chat

- **Osserva:** GhostAnswer reads and learns, and never writes.
- **Propone:** Ghost prepares a reply and waits for you.
- **Risponde:** Ghost replies by itself.

You choose the level in the dashboard, chat by chat. If you write in a chat yourself, Ghost leaves it to you. The switch at the top of the dashboard pauses everything at once.

## When Ghost writes first

At level **Risponde**, Ghost may suggest a first message when there is a reason, for example an open question. It shows you the text in your chat with yourself and sends it only after you write "invia". Without an answer, the proposal expires after 12 hours.

On a person's page you can turn on **Può scrivere per primo senza chiedermi**. Ghost then writes first to that person by itself, only if you both wrote in the last three weeks, and never twice without an answer. In every other case it still asks you.

## How a reply is made

1. Code checks the chat, its level, the pause and whether you already replied.
2. Ghost collects the recent messages, confirmed memories of that chat and examples of how you write there.
3. A language model writes the reply, or says that it is better to ask you.
4. Ghost asks you when the reply would make a commitment or lacks evidence. Delicate topics get one more check.
5. Right before sending, code repeats the checks of step 1.

If someone sincerely asks whether they are talking to a bot, Ghost does not deny it: it stops and leaves the chat to you.

In a chat with disappearing messages Ghost reads and keeps what people write, and what it sends disappears with the chat's own timer. It never reads view-once messages.

## Groups

A group starts from **Osserva** and has the same three levels. With **Risponde**, Ghost writes in your name only when somebody mentions you or replies to you. It uses only the messages of that group, and when a second check does not say yes it asks you instead.

You can also call it in any group: write `@Ghost` and your request. The answer arrives in the group, marked as Ghost's, or in your chat with yourself if you add "in privato" or if it takes private data. Nobody else can call it, unless you turn on **Tutti possono chiamare Ghost** on the group's page. These checks need a Gemini key.

## Learning from your corrections

When you rewrite, edit or delete a message Ghost sent, change a draft, or answer where Ghost stayed silent, Ghost looks at what it got wrong and keeps a short lesson for that chat. Lessons about the way of writing, without names or facts, can apply everywhere. The dashboard shows them and lets you refuse each one.

## Memory

Ghost turns messages into short facts and keeps a link to the message each came from. You can confirm, correct or delete them. A fact learned in one chat is not used in another. Learning from old conversations is off until you turn it on, because it sends whole past chats to the AI provider.

## Talking to you

Write to Ghost in your WhatsApp chat with yourself, in plain words. It tells you who is waiting for an answer, what you promised and what is due. It can search, remember, prepare a message, and set reminders that repeat, such as "every Monday at 9".

Ghost also speaks first there, for example about a birthday, two appointments at the same time, somebody you have not heard from for longer than usual, or a message that WhatsApp shows only on your phone, often a verification code. In the settings you can choose an hour for a summary of the day.

To be left alone in that chat, turn on **Rispondi solo se ti chiamo**: Ghost then answers only when you start with "Ghost" or write `@Ghost`. For bigger jobs, you can [hand them to Claude](/docs/connections/).

## The Chat page

The dashboard has a page to read and write your chats. Ghost's messages have their own colour and say why it answered, and you can correct them on the spot. What you type there counts as written by you.

## Calls

Ghost can place a call you ask for, with a goal, and can answer incoming calls. Answering is off at first. On a call it introduces itself as an AI assistant. Calls need a Gemini key.

## Where your data goes

Messages, memories and settings stay in a database on your machine. The parts needed for a reply, a photo or a voice note go to the AI provider. Requests through OpenRouter go only to hosts that keep nothing and do not train on them. Online searches also send the question to a search service with its own rules.
