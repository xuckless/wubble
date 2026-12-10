// SPDX-License-Identifier: GPL-3.0-only
//
// Finding wubble's relay, `wubble-mcp` (crates/wubble-mcp, built by Cargo), on this computer,
// without starting anything and without the network. Pure: every function takes what it reads
// (environment, platform, file checks) as arguments, so the tests run them on fixtures.
//
// The order: $WUBBLE_MCP; beside the browser (`wubble` on PATH, links followed, or in its install
// locations); `wubble-mcp` on PATH that is not this launcher; a checkout's `target/release`.

"use strict";

const path = require("node:path");

/// Where an install puts the browser (docs/release.md "Install layout"), in the order to try.
function installLocations(platform, home, env = {}) {
  if (platform === "darwin") {
    // the app bundle as BRANDING names it (Wubble.app, its executable Wubble); the relay is installed beside it
    const app = "Wubble.app/Contents/MacOS/Wubble";
    return [path.join("/Applications", app), path.join(home, "Applications", app)];
  }
  if (platform === "win32") {
    // the user-level install: Chrome's layout, `chrome.exe` kept (the relay is installed beside it)
    const local = env.LOCALAPPDATA || path.join(home, "AppData", "Local");
    return [path.join(local, "Wubble", "Application", "chrome.exe")];
  }
  return [path.join(home, ".local/bin/wubble"), path.join(home, ".local/share/wubble/current/wubble")];
}

const exe = (platform, name) => (platform === "win32" ? `${name}.exe` : name);

/// `name` in each directory of PATH, as `which -a` lists them.
function onPath(env, platform, name) {
  const sep = platform === "win32" ? ";" : ":";
  return (env.PATH || "")
    .split(sep)
    .filter(Boolean)
    .map((dir) => path.join(dir, exe(platform, name)));
}

/// The relay to run, or null. `realpath` resolves links (identity when it cannot); `self` is
/// this launcher's own file, which PATH may list as `wubble-mcp` too; `packageDir` is this
/// package's directory (a checkout's is `packages/wubble-mcp`).
function findRelay({ env, platform, home, isFile, realpath, self, packageDir }) {
  const relay = exe(platform, "wubble-mcp");
  const browsers = [...onPath(env, platform, "wubble"), ...installLocations(platform, home, env)].filter(isFile);
  const candidates = [
    ...(env.WUBBLE_MCP ? [env.WUBBLE_MCP] : []),
    ...browsers.map((b) => path.join(path.dirname(realpath(b)), relay)),
    ...onPath(env, platform, "wubble-mcp"),
    path.join(packageDir, "..", "..", "target", "release", relay),
  ];
  const me = realpath(self);
  return candidates.find((c) => isFile(c) && realpath(c) !== me) || null;
}

module.exports = { installLocations, onPath, findRelay };
