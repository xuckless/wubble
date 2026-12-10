// SPDX-License-Identifier: GPL-3.0-only
//
// The command line and the errors that teach. Pure: no process, no files.

"use strict";

const USAGE = `wubble-mcp: Wubble's MCP server for agent apps (Claude Code, Codex, Gemini CLI, ...).

Usage: wubble-mcp [--profile DIR]

Runs Wubble's relay, \`wubble-mcp\` (installed beside the browser), which speaks MCP on stdio and
connects to the running browser's private socket. It never starts the browser, never edits a
configuration and makes no network request. Turn hosting on in Wubble: Settings > Agents (MCP).
The first connection waits for you to allow it in Wubble, so the first call (start_session) can
block for minutes: give the server a long tool timeout.

  --profile DIR   the browser's user-data directory, when not the default (~/.config/wubble; macOS:
                  ~/Library/Application Support/Wubble; Windows: %LOCALAPPDATA%\\Wubble\\User Data)
  -h, --help      this text
  -v, --version   this package's version

The environment variable WUBBLE_MCP names the relay to run instead of looking for it.
`;

/// What the arguments ask for: `{help}`, `{version}`, `{error}`, or `{args}` to pass on.
function parseArgs(argv) {
  const args = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "-h" || a === "--help") return { help: true };
    if (a === "-v" || a === "--version") return { version: true };
    if (a === "--profile") {
      const dir = argv[i + 1];
      if (!dir || dir.startsWith("-")) return { error: "--profile needs a directory" };
      args.push(a, dir);
      i++;
    } else if (a.startsWith("--profile=")) {
      const dir = a.slice("--profile=".length);
      if (!dir) return { error: "--profile needs a directory" };
      args.push("--profile", dir);
    } else {
      return { error: `unknown argument: ${a}` };
    }
  }
  return { args };
}

const ERRORS = {
  notInstalled: () =>
    "Wubble's relay (wubble-mcp) is not installed: not in WUBBLE_MCP, beside a wubble on PATH or " +
    "in its install locations, or on PATH. Install Wubble from https://github.com/xuckless/wubble, " +
    "start it, and turn hosting on in Settings > Agents (MCP)",
  cannotRun: (bin, why) => `cannot run ${bin}: ${why}`,
};

/// The JSON-RPC error answer to one line of a client's input, or null for a notification or
/// a line that is not a request.
function errorReply(line, message) {
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return null;
  }
  if (!msg || typeof msg !== "object" || msg.id === undefined || msg.id === null || !msg.method) {
    return null;
  }
  return JSON.stringify({ jsonrpc: "2.0", id: msg.id, error: { code: -32000, message } });
}

module.exports = { USAGE, parseArgs, ERRORS, errorReply };
