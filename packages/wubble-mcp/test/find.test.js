// SPDX-License-Identifier: GPL-3.0-only
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const find = require("../lib/find.js");

/// findRelay over a fixture: `files` exist, `links` resolve.
function relay(files, { env = {}, links = {}, platform = "linux", home = "/home/u" } = {}) {
  return find.findRelay({
    env,
    platform,
    home,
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

test("macOS: the relay beside the app bundle's executable", () => {
  const app = "Wubble.app/Contents/MacOS";
  assert.deepEqual(find.installLocations("darwin", "/Users/u"), [`/Applications/${app}/Wubble`, `/Users/u/Applications/${app}/Wubble`]);
  assert.equal(relay([`/Applications/${app}/Wubble`, `/Applications/${app}/wubble-mcp`], { platform: "darwin", home: "/Users/u" }), `/Applications/${app}/wubble-mcp`);
  const mine = `/Users/u/Applications/${app}`;
  assert.equal(relay([`${mine}/Wubble`, `${mine}/wubble-mcp`], { platform: "darwin", home: "/Users/u" }), `${mine}/wubble-mcp`, "a user's own Applications");
});

test("Windows: the relay beside the user-level install's chrome.exe", () => {
  const dir = "/Users/u/AppData/Local/Wubble/Application";
  assert.deepEqual(find.installLocations("win32", "/Users/u", {}), [`${dir}/chrome.exe`]);
  assert.deepEqual(find.installLocations("win32", "/Users/u", { LOCALAPPDATA: "/L" }), ["/L/Wubble/Application/chrome.exe"]);
  assert.equal(relay([`${dir}/chrome.exe`, `${dir}/wubble-mcp.exe`], { platform: "win32", home: "/Users/u" }), `${dir}/wubble-mcp.exe`);
  assert.deepEqual(find.onPath({ PATH: "/a;/b" }, "win32", "wubble-mcp"), ["/a/wubble-mcp.exe", "/b/wubble-mcp.exe"]);
});
