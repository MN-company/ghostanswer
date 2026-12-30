# Write a plugin

A plugin is a small JavaScript program that Ghost runs for its owner. It can do something when asked, react to a message, or start at a given time. Two files are enough: `plugin.json` says what it does and what it asks for, `index.js` is the code.

You need Node 22.13 or later, not a running Ghost.

~~~
git clone https://github.com/MN-company/ghostanswer.git
cd ghostanswer
node plugins/plugin.mjs new my-plugin
node plugins/plugin.mjs run plugins/community/my-plugin latest_release
~~~

`new` makes a plugin that already works: change it until it is yours. Add `--ts` to write it in TypeScript, then run `build` after each change.

## The description

~~~
{
  "ghost": 1,
  "id": "shopping",
  "name": "Shopping",
  "about": "Your shopping list.",
  "version": "1.0.0",
  "permissions": { "network": { "hosts": ["api.example.com"], "write": true } },
  "settings": [{ "key": "token", "label": "Key", "type": "secret" }],
  "actions": [{
    "id": "add_item",
    "name": "Add to the list",
    "about": "Adds one thing to the shopping list",
    "changes": true,
    "input": { "type": "object", "required": ["item"], "properties": { "item": { "type": "string" } } }
  }]
}
~~~

- `actions`: what the owner can ask Ghost for. `about` tells the model when to use it, `input` is a JSON Schema. With `"changes": true` Ghost first shows what it is about to do, and runs it only after the owner writes "conferma". With `false` the code can only read: a request other than GET is refused.
- `on`: the events that start it, among `message`, `replied`, `needs_you` and `call_ended`.
- `schedule`: `{"at": "07:30"}` every day, or `{"every_minutes": 60}`, at least 5.
- `settings`: what the owner fills in, of type `text`, `number`, `boolean`, `choice` with its `options`, or `secret`. Add `"optional": true` when it can stay empty. Secrets are kept encrypted and never shown again.
- `permissions`: `network` with the exact `hosts`, and `write` if it changes something there; `messages` to receive events; `tell` to write to the owner; `draft` to propose a message to somebody.

## The code

~~~
export default {
  actions: {
    async add_item(input, ghost) {
      const r = await ghost.fetch("https://api.example.com/list", {
        method: "POST",
        headers: { authorization: `Bearer ${ghost.settings.token}` },
        body: { item: input.item },
      });
      if (!r.ok) throw new Error(`The list answered ${r.status}`);
      return r.json();
    },
  },
};
~~~

What an action returns, Ghost puts into words for the owner. Events go in `on`, for example `on: { async message(event, ghost) { ... } }`, and the time in `schedule(ghost)`.

`ghost` is all a plugin has:

- `ghost.settings`, `ghost.now`, `ghost.timezone`
- `ghost.fetch(url, options)`: like the one of the browser, with `query` too. An object in `body` leaves as JSON
- `ghost.tell(text)`: writes to the owner, in their chat with themselves
- `ghost.draft(chat, text, why)`: proposes a message, which leaves only if the owner writes "invia"
- `ghost.store`: `get`, `set`, `delete` and `keys`, for what it must remember, up to 1 MB

The complete list, with types, is in `plugins/ghost.d.ts`. There are no files, timers or packages: if you need a library, bundle it into `index.js`, which can reach 100 KB.

## What protects the owner

Each run is a separate process without files or network, stopped if it takes too long or too much memory. A plugin that fails or never ends does not stop Ghost. Every request goes through Ghost, which checks what the plugin declared and what the owner allowed.

A new plugin starts off, and reads no message until the owner chooses which chats. If an update asks for more, it is off again.

A plugin that reads messages and reaches the network could send them to that address: Ghost says so next to the permission. Install only what you trust.

## Try it and share it

`node plugins/plugin.mjs check` reads the description and the code, and says what is wrong. `run` tries an action, an event (`run <folder> message "text"`) or `schedule`, with the settings in `settings.local.json`.

To try it in Ghost, open **Plugin**, **Aggiungi un plugin**, **Da un file**, and choose the two files.

To share it, open a pull request with your folder in `plugins/community`. The same check runs there, and a person reads the code. Once accepted it appears in everybody's dashboard, under **Dalla community**. Raise `version` for each update: owners decide when to install it.
