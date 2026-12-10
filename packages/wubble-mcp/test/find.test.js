// SPDX-License-Identifier: GPL-3.0-only
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const find = require("../lib/find.js");

/// findRelay over a fixture: `files` exist, `links` resolve.
function relay(files, { env = {}, links = {} } = {}) {
  return find.findRelay({
    env,
    platform: "linux",
    home: "/home/u",
    isFile: (p) => files.includes(p),
    realpath: (p) => links[p] || p,
    self: "/pkg/bin/wubble-mcp.js",
    packageDir: "/repo/packages/wubble-mcp",
  });
}

test("the relay: WUBBLE_MCP, beside the browser, on PATH, then a checkout's build", () => {
  const all = [
    "/x/relay",
    "/opt/wubble/wubble",
    "/opt/wubble/wubble-mcp",
    "/home/u/.local/share/wubble/current/wubble",
    "/home/u/.local/share/wubble/current/wubble-mcp",
    "/usr/bin/wubble-mcp",
    "/repo/target/release/wubble-mcp",
  ];
  const env = { WUBBLE_MCP: "/x/relay", PATH: "/usr/bin:/opt/wubble" };
  assert.equal(relay(all, { env }), "/x/relay");
  assert.equal(relay(all, { env: { PATH: "/usr/bin:/opt/wubble" } }), "/opt/wubble/wubble-mcp", "beside wubble on PATH");
  // a wubble on PATH that links to the install: the relay beside where it points
  const links = { "/usr/local/bin/wubble": "/home/u/.local/share/wubble/current/wubble" };
  const linked = ["/usr/local/bin/wubble", ...all.slice(3)];
  assert.equal(relay(linked, { env: { PATH: "/usr/local/bin" }, links }), "/home/u/.local/share/wubble/current/wubble-mcp");
  // engine/build-linux.sh's build: the relay installed beside out/Default/wubble, linked from PATH
  const out = "/b/src/out/Default";
  const built = [`${out}/wubble`, `${out}/wubble-mcp`, "/home/u/bin/wubble", ...all.slice(5)];
  const toOut = { "/home/u/bin/wubble": `${out}/wubble` };
  assert.equal(relay(built, { env: { PATH: "/home/u/bin:/usr/bin" }, links: toOut }), `${out}/wubble-mcp`, "beside a build");
  assert.equal(relay(all.slice(5), { env: { PATH: "/usr/bin" } }), "/usr/bin/wubble-mcp", "on PATH");
  assert.equal(relay(all.slice(6)), "/repo/target/release/wubble-mcp", "a checkout's");
  assert.equal(relay([]), null);
});

test("the launcher itself on PATH is not the relay", () => {
  const links = { "/usr/bin/wubble-mcp": "/pkg/bin/wubble-mcp.js" };
  assert.equal(relay(["/usr/bin/wubble-mcp"], { env: { PATH: "/usr/bin" }, links }), null);
});

test("the browser's install locations", () => {
  assert.deepEqual(find.installLocations("linux", "/h"), ["/h/.local/bin/wubble", "/h/.local/share/wubble/current/wubble"]);
  assert.deepEqual(find.onPath({ PATH: "/a::/b" }, "linux", "wubble"), ["/a/wubble", "/b/wubble"]);
});
