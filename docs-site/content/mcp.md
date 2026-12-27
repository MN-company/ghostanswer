# Connect ChatGPT, Claude or another client

GhostAnswer is also an MCP server, with 95 tools to read, search and act on your WhatsApp.

- **Address:** `https://YOUR-HOST/mcp`
- **Authentication:** bearer token, the value of `GHOSTANSWER_MCP_TOKEN` in `deploy/selfhost/.env` (`COPILOT_MCP_TOKEN` in older installations)

The client must reach the address, so a cloud client needs an installation with a public hostname, not `localhost`. The token gives access to your messages: treat it like a password.

## Fewer tools at once

- `/mcp/full` lists all 95 tools.
- `/mcp/adaptive` lists 23 and finds the others with `tool_search`. Better for models that get lost in long lists.

A tool in the list is not a permission: sending still depends on `./ghostanswer sending on`, on the pause and on the recipient.

[All the tools](/docs/tools/) · [as JSON](/tools.json) · [as text](/docs/tools.md)
