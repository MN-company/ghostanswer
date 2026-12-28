# Collegare ChatGPT, Claude o un altro client

GhostAnswer è anche un server MCP, con 95 strumenti per leggere, cercare e agire sul tuo WhatsApp.

- **Indirizzo:** `https://IL-TUO-HOST/mcp`
- **Autenticazione:** token bearer, il valore di `GHOSTANSWER_MCP_TOKEN` in `deploy/selfhost/.env` (`COPILOT_MCP_TOKEN` nelle installazioni più vecchie)

Il client deve raggiungere l'indirizzo: per un client nel cloud serve un'installazione con un nome pubblico, non `localhost`. Il token dà accesso ai tuoi messaggi: trattalo come una password.

## Meno strumenti insieme

- `/mcp/full` elenca tutti i 95 strumenti.
- `/mcp/adaptive` ne elenca 23 e trova gli altri con `tool_search`. È meglio per i modelli che si perdono nelle liste lunghe.

Uno strumento in elenco non è un permesso: l'invio dipende sempre da `./ghostanswer sending on`, dalla pausa e dal destinatario.

[Tutti gli strumenti](/docs/tools/) · [in JSON](/tools.json) · [come testo](/docs/tools.md) (in inglese)
