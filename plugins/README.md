# Plugins

Small JavaScript programs that Ghost runs for its owner, each in a process of its own and only with the permissions the owner gives.

```sh
node plugins/plugin.mjs new my-plugin   # makes one that already works
node plugins/plugin.mjs run plugins/community/my-plugin latest_release
node plugins/plugin.mjs check           # says what is wrong
```

The guide: [English](https://ghostanswer.vercel.app/docs/plugins/) · [italiano](https://ghostanswer.vercel.app/docs/plugins-it/). Everything a plugin can use is in [`ghost.d.ts`](ghost.d.ts).

## The community's plugins

Each folder in [`community/`](community) is one plugin, and appears in the dashboard of every Ghost, under Plugin, Dalla community.

- [`meteo`](community/meteo): the forecast, when asked and in the morning. An action, a time, the network.
- [`parole-chiave`](community/parole-chiave): tells you when somebody writes a word you care about. An event and a memory.

To add yours, open a pull request with one folder. It is accepted when `check` passes, the code can be read (no minified files), it asks only for what it uses, and it does what `about` says. Do not put keys or personal data in it: what changes from person to person goes in `settings`. Yours stays yours: write your name in `author`. By opening the pull request you publish it under the [license](../LICENSE) of this repository.
