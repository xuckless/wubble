#!/usr/bin/env python3
"""Runs a command on scripts/headless.sh's invisible display and works through steps: screenshots of the whole display
(how wubble's composed window, shell, page and overlay together, is checked by eye), keys, and DevTools steps that
drive the shell's pages.

    ~/Dev/wubble/.local/bin/run.sh timeout 120 scripts/headless.sh python3 scripts/shot.py --out DIR \\
      --do 'wait 5; shot start; key ctrl+k; wait 1; shot command; key escape; wait 1; shot closed' -- CMD ARGS...

Steps, `;`-separated in --do, or one a line in --steps FILE (# comments):
  wait SECONDS | shot NAME (DIR/NAME.png) | key CHORD... (ctrl+k, escape, a; the seat's keyboard;
  several, space-separated, go in one batch with no gap: `key ctrl+k h e l l o`) | pointer X Y (the seat's pointer
  to the display's pixel X, Y: real input through the compositor, which DevTools' synthetic mouse skips) |
  nudge DX DY (the seat's pointer by DX, DY from where it is: a held button stays held) | button NAME [down|up] (the
  seat's left, middle or right button where the pointer is: a click, or only its press or release) | wheel N [h] (the
  seat's wheel, N notches, down for N > 0; h: sideways, right for N > 0)
  DevTools steps (CMD must have --user-data-dir=P and --remote-debugging-port=0; EXPR may use `req(op, args)`, a
  bridge request answering with the host's reply, in chrome:// pages):
  js EXPR (in BOTTOM, chrome://wubble/; prints the result) | top EXPR (in TOP, overlay.html) | at PREFIX EXPR (in the
  first target whose URL starts with PREFIX) | page EXPR (in a page served from http://127.0.0.1) | type TEXT (inserted into TOP) | enter (Enter in TOP) | click EXPR (BOTTOM;
  EXPR gives [x, y] in CSS px) | tap, ctrlclick, shiftclick, menu PREFIX SELECTOR (a trusted click, Ctrl+click,
  Shift+click, right click on an element of the first target whose URL starts with PREFIX) | hover PREFIX EXPR (the
  pointer moves to [x, y], EXPR in the first target whose URL starts with PREFIX, no button) | drag EXPR (BOTTOM; [x1, y1, x2, y2]) |
  hold EXPR (the same drag, still held: shots of it mid-drag) | release (lets go of the held drag where it ended) |
  dragin PREFIX EXPR (a drag in the first target whose URL starts with PREFIX, EXPR in that page) |
  targets (prints DevTools' targets) | open URL [ARGS] (CMD again with URL and ARGS, no DevTools port: the running
  browser opens it, as for a link from another app) | sh CMD (a shell command on the display; prints its output) |
  quit (closes the window through the shell and waits for the browser to exit)
The command's output goes to DIR/command.log; it is stopped (TERM, then KILL) after the last step. Python standard
library, python3-gobject and GStreamer's pipewiresrc (the seat, bench/common.py), node 22 (scripts/cdp.mjs).
On Windows there is no headless.sh: run it in the Windows session (the VM's desktop) with the browser's chrome.exe; the
seat is bench/seat_win.py (SendInput for keys and the pointer, PrintWindow for `shot`, which is of the browser's window
rather than the whole display) and `pointer` takes the screen's pixels.
"""
import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "bench"))
import common  # noqa: E402

BOTTOM, TOP = "chrome://wubble/", "chrome://wubble/overlay"
# A bridge request from an evaluated expression: its reply comes back through the page's __wubbleReply.
# One dispatcher per page, installed once: a wrapper per request clobbers itself when two requests are
# in flight (the first reply restores the bridge over the second wrapper, whose promise never resolves).
REQ = ("const req = (() => { if (!window.__wubbleReq) { const pending = new Map(); let next = 1e6;"
       " const o = window.__wubbleReply;"
       " window.__wubbleReply = (i, ok, v) => { if (pending.has(i)) { pending.get(i)(v); pending.delete(i); } else o(i, ok, v); };"
       " window.__wubbleReq = (op, args = {}) => new Promise(r => { const id = next++; pending.set(id, r);"
       " chrome.send('wubbleRequest', [id, op, args]); }); } return window.__wubbleReq; })();")


class Run:
    """The browser under test, its seat and (on first use) its DevTools port."""

    def __init__(self, out, command):
        self.out, self.command, self.seat, self._port = out, command, common.Seat("shot"), None
        profile = next((c.split("=", 1)[1] for c in command if c.startswith("--user-data-dir=")), None)
        self.port_file = Path(profile) / "DevToolsActivePort" if profile else None
        if self.port_file:
            self.port_file.unlink(missing_ok=True)
        self.log = open(out / "command.log", "ab")
        self.p = subprocess.Popen(command, stdout=self.log, stderr=subprocess.STDOUT, **common.NEW_GROUP)
        self.seat.attach(self.p.pid)

    def port(self):
        if self._port is None:
            if not self.port_file or "--remote-debugging-port=0" not in self.command:
                sys.exit("shot: DevTools steps need --user-data-dir=P and --remote-debugging-port=0 in the command")
            # the browser writes the port file seconds after launch (and __init__ deleted any stale one)
            until = time.monotonic() + 30
            while True:
                try:
                    self._port = self.port_file.read_text().split()[0]
                    break
                except (OSError, IndexError):
                    if time.monotonic() >= until:
                        raise
                    time.sleep(0.1)
        return self._port

    def cdp(self, prefix, method, params):
        out = subprocess.run(["node", str(HERE / "cdp.mjs"), self.port(), prefix, method, json.dumps(params)],
                             capture_output=True, text=True, timeout=30)
        return (out.stdout + out.stderr).strip()

    def js(self, prefix, expr):
        out = self.cdp(prefix, "Runtime.evaluate",
                       {"expression": f"(async () => {{ {REQ if prefix.startswith('chrome://') else ''} "
                                      f"return ({expr}); }})()",
                        "awaitPromise": True, "returnByValue": True, "userGesture": True})
        try:
            return json.loads(out)["result"].get("value")
        except (ValueError, KeyError, TypeError):
            return out

    def mouse(self, prefix, kind, x, y, buttons):
        self.cdp(prefix, "Input.dispatchMouseEvent",
                 {"type": kind, "x": x, "y": y, "button": "left", "buttons": buttons, "clickCount": 1})

    def click(self, expr):
        x, y = self.js(BOTTOM, expr)
        self.mouse(BOTTOM, "mousePressed", x, y, 1)
        self.mouse(BOTTOM, "mouseReleased", x, y, 0)

    def press(self, arg, modifiers, button="left"):
        prefix, _, selector = arg.partition(" ")
        # brought into view first: a press past the fold would miss
        x, y = self.js(prefix, f"(() => {{ const e = document.querySelector({selector!r});"
                               f" e.scrollIntoView({{block: 'nearest'}}); const r = e.getBoundingClientRect();"
                               f" return [r.x + r.width / 2, r.y + r.height / 2]; }})()")
        # CDP's button bits: left 1, right 2
        for kind, buttons in (("mousePressed", {"left": 1, "right": 2}[button]), ("mouseReleased", 0)):
            self.cdp(prefix, "Input.dispatchMouseEvent", {"type": kind, "x": x, "y": y, "button": button,
                                                          "buttons": buttons, "clickCount": 1, "modifiers": modifiers})

    def hover(self, arg):
        prefix, _, expr = arg.partition(" ")
        x, y = self.js(prefix, expr)
        # a few moves, as a pointer comes to rest
        for dx in (-6, -3, 0):
            self.cdp(prefix, "Input.dispatchMouseEvent", {"type": "mouseMoved", "x": x + dx, "y": y, "button": "none",
                                                          "buttons": 0})
            time.sleep(0.05)

    def drag(self, prefix, expr, release=True):
        x1, y1, x2, y2 = self.js(prefix, expr)
        self.mouse(prefix, "mousePressed", x1, y1, 1)
        for i in range(1, 13):
            self.mouse(prefix, "mouseMoved", x1 + (x2 - x1) * i / 12, y1 + (y2 - y1) * i / 12, 1)
            time.sleep(0.03)
        self.held = (prefix, x2, y2)
        if release:
            self.release()

    def release(self):
        prefix, x, y = self.held
        time.sleep(0.2)
        self.mouse(prefix, "mouseReleased", x, y, 0)

    def open(self, args):
        again = [c for c in self.command if not c.startswith("--remote-debugging-port=")] + args.split()
        subprocess.run(again, stdout=self.log, stderr=subprocess.STDOUT, timeout=30)

    def show(self, label, value):
        print(f"{label} -> {json.dumps(value)[:3000]}", flush=True)

    def quit(self):
        self.js(BOTTOM, "req('window.command', {command: 'close'})")
        self.p.wait(30)

    def stop(self):
        common.stop_tree(self.p)
        self.seat.close()
        self.log.close()


def at(run, arg):
    prefix, _, expr = arg.partition(" ")
    run.show(f"at {prefix}", run.js(prefix, expr))


STEPS = {
    "wait": lambda run, arg: time.sleep(float(arg)),
    "shot": lambda run, arg: run.seat.shot(run.out / f"{arg}.png"),
    "key": lambda run, arg: run.seat.key(arg),
    "pointer": lambda run, arg: run.seat.pointer(*arg.split()),
    "nudge": lambda run, arg: run.seat.nudge(*arg.split()),
    "button": lambda run, arg: run.seat.button(*arg.split()),
    "wheel": lambda run, arg: run.seat.wheel(arg.split()[0], arg.split()[1:] == ["h"]),
    "js": lambda run, arg: run.show("js", run.js(BOTTOM, arg)),
    "top": lambda run, arg: run.show("top", run.js(TOP, arg)),
    "at": at,
    "page": lambda run, arg: run.show("page", run.js("http://127.0.0.1", arg)),
    "type": lambda run, arg: run.cdp(TOP, "Input.insertText", {"text": arg}),
    "enter": lambda run, arg: [run.cdp(TOP, "Input.dispatchKeyEvent", {"type": kind, "key": "Enter", "code": "Enter",
                                                                      "windowsVirtualKeyCode": 13})
                               for kind in ("keyDown", "keyUp")],
    "click": lambda run, arg: run.click(arg),
    # CDP's modifier bits: Ctrl 2, Shift 8
    "tap": lambda run, arg: run.press(arg, 0),
    "ctrlclick": lambda run, arg: run.press(arg, 2),
    "shiftclick": lambda run, arg: run.press(arg, 8),
    "menu": lambda run, arg: run.press(arg, 0, "right"),
    "hover": lambda run, arg: run.hover(arg),
    "open": lambda run, arg: run.open(arg),
    "drag": lambda run, arg: run.drag(BOTTOM, arg),
    "hold": lambda run, arg: run.drag(BOTTOM, arg, release=False),
    "release": lambda run, arg: run.release(),
    "dragin": lambda run, arg: run.drag(*arg.partition(" ")[::2]),
    "sh": lambda run, arg: run.show("sh", subprocess.run(arg, shell=True, capture_output=True, text=True,
                                                          timeout=30).stdout),
    "targets": lambda run, arg: print("targets", run.cdp("", "Target.getTargets", {})[:3000], flush=True),
    "quit": lambda run, arg: run.quit(),
}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, required=True, help="directory for the PNGs and command.log")
    source = ap.add_mutually_exclusive_group(required=True)
    source.add_argument("--do", help="the steps, ;-separated (see above)")
    source.add_argument("--steps", type=Path, help="a file of steps, one a line")
    ap.add_argument("command", nargs=argparse.REMAINDER, help="-- then the command to run")
    a = ap.parse_args()
    command = a.command[1:] if a.command[:1] == ["--"] else a.command
    if not command:
        ap.error("no command after --")
    lines = a.do.split(";") if a.do else a.steps.read_text().splitlines()
    steps = [s.strip().partition(" ")[::2] for s in lines if s.strip() and not s.strip().startswith("#")]
    if unknown := [name for name, _ in steps if name not in STEPS]:
        ap.error(f"unknown steps: {', '.join(unknown)}")
    a.out.mkdir(parents=True, exist_ok=True)
    run = Run(a.out, command)
    try:
        for name, arg in steps:
            STEPS[name](run, arg.strip())
            print(f"shot: {name} {arg.strip()}"[:100].rstrip(), flush=True)
    finally:
        run.stop()
    print(f"shot: {a.out}", flush=True)


if __name__ == "__main__":
    main()
