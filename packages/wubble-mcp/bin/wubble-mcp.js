#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-only
//
// wubble-mcp: runs wubble's relay, the `wubble-mcp` binary installed beside the browser, with the
// arguments given, its stdio passed straight through. When there is no relay to run, every
// request on stdin is answered with an MCP error that says what to do, and the same line goes to
// stderr. It never starts the browser, never touches an app's configuration and makes no network
// request.

"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const readline = require("node:readline");
const { spawn } = require("node:child_process");

const { findRelay } = require("../lib/find.js");
const { USAGE, parseArgs, ERRORS, errorReply } = require("../lib/cli.js");

function isFile(p) {
  try {
    return fs.statSync(p).isFile();
  } catch {
    return false;
  }
}

function realpath(p) {
  try {
    return fs.realpathSync(p);
  } catch {
    return p;
  }
}

/// Answers every request with `message` until stdin ends; the line also goes to stderr.
function serveError(message) {
  process.stderr.write(`wubble-mcp: ${message}\n`);
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (line) => {
    const reply = errorReply(line, message);
    if (reply) process.stdout.write(reply + "\n");
  });
  rl.on("close", () => process.exit(1));
}

function main() {
  const parsed = parseArgs(process.argv.slice(2));
  if (parsed.help) {
    process.stdout.write(USAGE);
    return;
  }
  if (parsed.version) {
    process.stdout.write(require("../package.json").version + "\n");
    return;
  }
  if (parsed.error) {
    process.stderr.write(`wubble-mcp: ${parsed.error}\n\n${USAGE}`);
    process.exit(2);
  }
  const bin = findRelay({
    env: process.env,
    platform: process.platform,
    home: os.homedir(),
    isFile,
    realpath,
    self: __filename,
    packageDir: path.join(__dirname, ".."),
  });
  if (!bin) return serveError(ERRORS.notInstalled());
  // not running, hosting off, the owner's answer: the relay says those itself
  const child = spawn(bin, parsed.args, { stdio: "inherit" });
  child.on("error", (e) => serveError(ERRORS.cannotRun(bin, e.message)));
  for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
    process.on(signal, () => child.kill(signal));
  }
  child.on("exit", (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
}

main();
