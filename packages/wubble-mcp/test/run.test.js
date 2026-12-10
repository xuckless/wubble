// SPDX-License-Identifier: GPL-3.0-only
// The bin end to end, from a copy of the package outside the checkout (so no build of the relay
// is found): a stand-in relay beside a stand-in `wubble` gets the arguments, and with no relay
// anywhere every request gets the teaching error.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

function scratch() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "wubble-mcp-test-"));
  const pkg = path.join(dir, "pkg");
  for (const sub of ["bin", "lib"]) {
    fs.cpSync(path.join(__dirname, "..", sub), path.join(pkg, sub), { recursive: true });
  }
  fs.copyFileSync(path.join(__dirname, "..", "package.json"), path.join(pkg, "package.json"));
  const env = { PATH: path.join(dir, "bin"), HOME: dir };
  return { dir, env, bin: path.join(pkg, "bin", "wubble-mcp.js") };
}

test("runs the relay beside wubble with the arguments given", { skip: process.platform === "win32" }, () => {
  const { dir, env, bin } = scratch();
  fs.mkdirSync(path.join(dir, "opt"));
  fs.mkdirSync(path.join(dir, "bin"));
  fs.writeFileSync(path.join(dir, "opt", "wubble"), "#!/bin/sh\nexit 1\n");
  fs.writeFileSync(path.join(dir, "opt", "wubble-mcp"), '#!/bin/sh\necho "args: $*"\n');
  fs.chmodSync(path.join(dir, "opt", "wubble-mcp"), 0o755);
  fs.symlinkSync(path.join(dir, "opt", "wubble"), path.join(dir, "bin", "wubble"));
  const run = spawnSync(process.execPath, [bin, "--profile", "/p"], { env, encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(run.stdout, "args: --profile /p\n");
});

test("with no relay every request is answered with what to do", () => {
  const { env, bin } = scratch();
  const run = spawnSync(process.execPath, [bin], {
    env,
    encoding: "utf8",
    input:
      '{"jsonrpc":"2.0","id":1,"method":"initialize"}\n' +
      '{"jsonrpc":"2.0","method":"notifications/initialized"}\n' +
      '{"jsonrpc":"2.0","id":"b","method":"tools/list"}\n',
  });
  assert.equal(run.status, 1);
  const lines = run.stdout.trim().split("\n").map((l) => JSON.parse(l));
  assert.deepEqual(lines.map((l) => l.id), [1, "b"]);
  assert.match(lines[0].error.message, /not installed/);
  assert.match(run.stderr, /not installed/);
});
