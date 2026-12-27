# How GhostAnswer works

## Three levels for each chat

- **Osserva:** GhostAnswer reads and learns, and never writes.
- **Propone:** Ghost prepares a reply and waits for you.
- **Risponde:** Ghost replies by itself. It may also write first when there is a reason, for example after a long silence, and never twice without an answer.

You choose the level in the dashboard, chat by chat. If you write in a chat yourself, Ghost leaves it to you. The switch at the top of the dashboard pauses everything at once.

## How a reply is made

1. Code checks the chat, its level, the pause and whether you already replied.
2. Ghost collects the recent messages, confirmed memories of that chat and examples of how you write there.
3. A language model writes the reply, or says that it is better to ask you.
4. Ghost asks you when the reply would make a commitment or lacks evidence. Delicate topics get one more check.
5. Right before sending, code repeats the checks of step 1.

If someone sincerely asks whether they are talking to a bot, Ghost does not deny it: it stops and leaves the chat to you.

## Learning from your corrections

When you rewrite, edit or delete a message Ghost sent, change a draft, or answer where Ghost stayed silent, Ghost looks at what it got wrong and keeps a short lesson for that chat. Lessons about the way of writing, without names or facts, can apply everywhere. The dashboard shows them and lets you refuse each one.

## Memory

Ghost turns messages into short facts and keeps a link to the message each came from. You can confirm, correct or delete them. A fact learned in one chat is not used in another. Learning from old conversations is off until you turn it on, because it sends whole past chats to the AI provider.

## Talking to you

Write to Ghost in your WhatsApp chat with yourself. It tells you who is waiting for an answer, what you promised and what is due, and it can search, remember or prepare a message for you.

## Calls

Ghost can place a call you ask for, with a goal, and can answer incoming calls. Answering is off at first. On a call it introduces itself as an AI assistant. Calls need a Gemini key.

## Where your data goes

Messages, memories and settings stay in a database on your machine. The parts needed for a reply, a photo or a voice note go to the AI provider. Requests through OpenRouter go only to hosts that keep nothing and do not train on them. Online searches also send the question to a search service with its own rules.
