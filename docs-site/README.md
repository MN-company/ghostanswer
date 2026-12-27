# GhostAnswer: website and guide

`npm test` builds the site into `dist/` and checks it. No dependencies.

- `landing.mjs`: the public page, in Italian at `/` and English at `/en/`. All its copy is at the top of the file.
- `ghost.mjs`: the character, drawn once and used everywhere, including `mark.svg`.
- `content/`: the guide. The version and the tool list are read from `native/`, so they cannot go out of date.
- `assets/demo.mp4`: the demo video, shown after the opening only when the file exists. `assets/demo-poster.jpg` is its cover.
