# wubble-mcp

Let an AI agent (Claude Code, Codex, Gemini CLI, Cursor, opencode, Zed, ...) use the
[wubble](https://github.com/xuckless/wubble) browser on your computer, over the Model Context Protocol (MCP).

This package is a small launcher. It finds wubble's relay, `wubble-mcp` (installed beside the browser), and runs
it. The relay speaks MCP on stdio and connects to the running browser over a socket only your user can open
(`~/.config/wubble/mcp.sock`; on macOS `~/Library/Application Support/Wubble/mcp.sock`; on Windows
`%LOCALAPPDATA%\Wubble\User Data\mcp.sock`), never a network port. The launcher has no dependencies, makes no network request,
never starts the browser and never edits any app's configuration.

## Before you start

1. Install wubble and start it.
2. In wubble, open **Settings > Agents (MCP)** and turn on **Host Wubble's MCP server**. It is off by default;
   while it is off, nothing listens and no agent can reach wubble.

## Add it to your agent app

Any app that takes an MCP server as a command:

```json
{
  "mcpServers": {
    "wubble": { "command": "npx", "args": ["-y", "wubble-mcp"] }
  }
}
```

| App | How |
|---|---|
| Claude Code | `claude mcp add wubble -- npx -y wubble-mcp` |
| Codex | `codex mcp add wubble -- npx -y wubble-mcp`, and in `~/.codex/config.toml` under `[mcp_servers.wubble]`: `tool_timeout_sec = 3600` |
| Gemini CLI | `gemini mcp add -s user wubble npx -y wubble-mcp`, then `"timeout": 3600000` on its entry in `~/.gemini/settings.json` |
| Cursor | the JSON above in `~/.cursor/mcp.json` |
| Claude desktop app | the JSON above in `claude_desktop_config.json` |
| Antigravity | the JSON above in `~/.gemini/config/mcp_config.json` |
| opencode | in `opencode.json`: `"mcp": { "wubble": { "type": "local", "command": ["npx", "-y", "wubble-mcp"] } }` |
| Zed | in `settings.json`: `"context_servers": { "wubble": { "command": "npx", "args": ["-y", "wubble-mcp"] } }` |
| VS Code | in `mcp.json`: `"servers": { "wubble": { "type": "stdio", "command": "npx", "args": ["-y", "wubble-mcp"] } }` |

Using another user-data directory (`--user-data-dir`)? Add `--profile DIR` to the arguments. `WUBBLE_MCP=/path`
runs that relay instead of looking for one.

## You allow each connection

When an agent first starts a session, wubble asks you on screen: **Let an agent use Wubble?**, naming the agent
app as it named itself. Nothing happens
until you press Allow, so the agent's first call (`start_session`) can wait for minutes. Give the server a long
tool timeout (the table shows how where the default is short). While an agent is connected, its tabs carry
the agent mark (pressing it stops every agent); turning the setting off ends every connection.

Allowing is real access: a connection you allow can do what DevTools can, in every tab and profile of that
wubble (its cookies and logins too). The relay shows an agent only the tabs it opened, in the **Agent** space of
the sidebar, but that is the relay's rule, not the browser's. Allow only the apps you trust.

## Troubleshooting

The agent sees these as tool errors or MCP errors; the launcher's also go to stderr.

| Message | What to do |
|---|---|
| wubble's relay (wubble-mcp) is not installed | Install wubble, put `wubble` on your PATH, or set `WUBBLE_MCP`. |
| wubble is not hosting agent sessions | Start wubble and turn hosting on in Settings > Agents (MCP); another user-data directory needs `--profile DIR`. |
| the browser's owner refused the connection | Press Allow when wubble asks. |
| a call times out while you decide | Raise the app's tool timeout (see the table above). |

## Licence

GPL-3.0-only, as wubble.
