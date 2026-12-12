"""What the hand-run harnesses share (standard library only): a browser's process tree and its
memory from /proc (Linux only), a loopback server whose pages report to `/log?k=v`, and wubble's
`WUBBLE_TRACE=1` page-layer summary lines, the seat (keys, pointer, screenshots: scripts/headless.sh's display on Linux,
the Windows session's own through seat_win.py) and the few things a process needs per platform (NEW_GROUP, stop_tree,
link_dir). `runner.py`, `linux-compare.py`, `base-check.py` and `scripts/shot.py` import it;
the server and summary parser are ported from the Mac harness (`scripts/mac-checks/run.py` on
branch `mac-checks`), which can import them from here.
"""
import http.server
import os
import re
import signal
import subprocess
import sys
import threading
import time
import urllib.parse

WINDOWS = sys.platform == "win32"
# Popen's keywords that give a browser its own process group (stop_tree ends the whole of it).
NEW_GROUP = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {"start_new_session": True}


def stop_tree(p, grace=10):
    """Ends the process `p` started (a Popen with NEW_GROUP) and everything under it: asked to close first, then
    killed after `grace` seconds. Liveness is the group's, not the leader's: a browser's main process can exit on
    TERM while a renderer that ignored it still holds the group's profile lock, and keying the kill pass off
    `p.poll()` alone left exactly those behind."""

    def alive():
        if WINDOWS:
            return p.poll() is None
        p.poll()  # reap the leader when it has exited; a zombie still answers killpg
        try:
            os.killpg(p.pid, 0)
        except ProcessLookupError:
            return False
        return True

    for force in (False, True):
        if not alive():
            break
        if WINDOWS:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/T"] + (["/F"] if force else []), capture_output=True)
        else:
            os.killpg(p.pid, signal.SIGKILL if force else signal.SIGTERM)
        until = time.monotonic() + (5 if force else grace)
        while alive() and time.monotonic() < until:
            time.sleep(0.05)
    try:
        p.wait(5)
    except subprocess.TimeoutExpired:
        pass


def link_dir(link, target):
    """`link` is the folder `target` (a symlink; a junction on Windows, which needs no privilege)."""
    if WINDOWS:
        subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)], check=True, capture_output=True)
    else:
        link.symlink_to(target)


def tree(root):
    """{pid: user + system ticks} of `root` and every process under it."""
    kids = {}
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/stat") as f:
                rest = f.read().rsplit(")", 1)[1].split()
            kids.setdefault(int(rest[1]), []).append((int(pid), int(rest[11]) + int(rest[12])))
        except OSError:
            pass
    out, todo = {}, [root]
    while todo:
        q = todo.pop()
        for pid, ticks in kids.get(q, []):
            out[pid] = ticks
            todo.append(pid)
    try:
        with open(f"/proc/{root}/stat") as f:
            rest = f.read().rsplit(")", 1)[1].split()
        out[root] = int(rest[11]) + int(rest[12])
    except OSError:
        pass
    return out


def memory(pid):
    """(RSS, PSS) of one process in kB, from `smaps_rollup`; (0, 0) once it is gone."""
    got = {}
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            for line in f:
                key = line.split(":", 1)[0]
                if key in ("Rss", "Pss"):
                    got[key] = int(line.split()[1])
    except OSError:
        pass
    return got.get("Rss", 0), got.get("Pss", 0)


def ident(pid):
    """A process's name, command line and its threads' names, joined: what a kind rule matches
    against (CEF's zygote children keep the zygote's command line; their threads tell them apart)."""
    try:
        with open(f"/proc/{pid}/comm") as f:
            comm = f.read().strip()
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            args = f.read().decode(errors="replace").replace("\0", " ")
        threads = set()
        for t in os.listdir(f"/proc/{pid}/task"):
            try:
                with open(f"/proc/{pid}/task/{t}/comm") as f:
                    threads.add(f.read().strip())
            except OSError:
                pass
    except OSError:
        return ""
    return f"{comm}\0{args}\0{','.join(sorted(threads))}"


class Loopback:
    """Serves `root` on 127.0.0.1 at a port the kernel picks; what a page sends to `/log?k=v`
    is kept in order (`mark`, `last`). Ported from the Mac harness's `Quiet`."""

    def __init__(self, root):
        self.events, self.lock = [], threading.Lock()
        loop = self

        class Handler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **k):
                super().__init__(*a, directory=str(root), **k)

            def log_message(self, *a):
                pass

            def do_GET(self):
                if not self.path.startswith("/log?"):
                    return super().do_GET()
                q = urllib.parse.parse_qs(self.path[5:], keep_blank_values=True)
                with loop.lock:
                    loop.events.append({k: v[0] for k, v in q.items()} | {"_t": time.time()})
                self.send_response(204)
                self.end_headers()

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.base = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def mark(self):
        with self.lock:
            return len(self.events)

    def since(self, mark, key):
        with self.lock:
            return [e for e in self.events[mark:] if key in e]

    def last(self, mark, key, wait=1.5):
        """The latest event since `mark` carrying `key`, waiting up to `wait` s for one."""
        end = time.time() + wait
        while True:
            hits = self.since(mark, key)
            if hits or time.time() > end:
                return hits[-1] if hits else None
            time.sleep(0.1)

    def close(self):
        self.server.shutdown()


SUMMARY = re.compile(r"page layer: ([\d.]+)s: (.*?); pool_busy (\d+); (.*); window (\w+), pointer (.*)$")


def summaries(lines):
    """wubble's per-second page-layer lines (`WUBBLE_TRACE=1`): counts (`cef_frames`,
    `slint_renders`, ...), pool_busy, each tab's route."""
    out = []
    for m in map(SUMMARY.search, lines):
        if not m:
            continue
        counts = {}
        for part in m.group(2).split(", "):
            k, _, n = part.rpartition(" ")
            if k and n.isdigit():
                counts[k] = int(n)
        tabs = dict(re.findall(r"tab (\d+) (\w+)", m.group(4)))
        out.append({"counts": counts, "busy": int(m.group(3)), "tabs": tabs})
    return out


# headless.sh's virtual monitor, WxH or WxH@R (mutter's --virtual-monitor)
_W, _H, _R = re.fullmatch(r"(\d+)x(\d+)(?:@(\d+))?", os.environ.get("WUBBLE_HEADLESS_SIZE", "1360x880")).groups()
SIZE, HZ = (int(_W), int(_H)), int(_R or 60)

# The seat: a RemoteDesktop session on the headless mutter's bus; ops come one per line on stdin. `shot PATH` records
# the monitor through mutter's ScreenCast (the same bus) and writes one frame to PATH as PNG (GStreamer's
# pipewiresrc); it answers `shot PATH` on stdout when the file is written.
SEAT = r"""
import subprocess
import sys
from gi.repository import Gio, GLib
bus = Gio.DBusConnection.new_for_address_sync(sys.argv[1],
    Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
RD = "org.gnome.Mutter.RemoteDesktop"
def call(path, iface, method, sig=None, args=(), reply=None):
    return bus.call_sync(RD, path, iface, method, GLib.Variant(sig, args) if sig else None,
                         GLib.VariantType(reply) if reply else None, 0, 5000, None)
session = call("/org/gnome/Mutter/RemoteDesktop", RD, "CreateSession", reply="(o)").unpack()[0]
S = RD + ".Session"
call(session, S, "Start")
OPS = {
    "key": ("NotifyKeyboardKeysym", "(ub)", lambda a: (int(a[0]), a[1] == "1")),
    "wheel": ("NotifyPointerAxisDiscrete", "(ui)", lambda a: (int(a[1]) if a[1:] else 0, int(a[0]))),
    "move": ("NotifyPointerMotionRelative", "(dd)", lambda a: (float(a[0]), float(a[1]))),
    "button": ("NotifyPointerButton", "(ib)", lambda a: (int(a[0]), a[1] == "1")),
}
def shot(path):
    SC = "org.gnome.Mutter.ScreenCast"
    def sc(obj, iface, method, sig=None, args=(), reply=None):
        return bus.call_sync(SC, obj, iface, method, GLib.Variant(sig, args) if sig else None,
                             GLib.VariantType(reply) if reply else None, 0, 5000, None)
    cast = sc("/org/gnome/Mutter/ScreenCast", SC, "CreateSession", "(a{sv})", ({},), "(o)").unpack()[0]
    stream = sc(cast, SC + ".Session", "RecordMonitor", "(sa{sv})", ("", {"cursor-mode": GLib.Variant("u", 0)}),
                "(o)").unpack()[0]
    node = []
    sub = bus.signal_subscribe(SC, SC + ".Stream", "PipeWireStreamAdded", stream, None, 0,
                               lambda *s: node.append(s[5].unpack()[0]))
    sc(cast, SC + ".Session", "Start")
    while not node:
        GLib.MainContext.default().iteration(True)
    bus.signal_unsubscribe(sub)
    subprocess.run(["gst-launch-1.0", "-q", "pipewiresrc", f"path={node[0]}", "num-buffers=1", "!", "videoconvert",
                    "!", "pngenc", "!", "filesink", f"location={path}"], check=True, timeout=20)
    sc(cast, SC + ".Session", "Stop")
    print("shot", path, flush=True)
for line in sys.stdin:
    op, *a = line.split()
    if op == "shot":
        shot(a[0])
        continue
    method, sig, conv = OPS[op]
    call(session, S, method, sig, conv(a))
call(session, S, "Stop")
"""
KEYSYMS = {"ctrl": 0xFFE3, "shift": 0xFFE1, "alt": 0xFFE9, "super": 0xFFEB, "escape": 0xFF1B, "up": 0xFF52, "down": 0xFF54,
           "left": 0xFF51, "right": 0xFF53, "tab": 0xFF09, "space": 0x20, "backspace": 0xFF08, "f11": 0xFFC8, "f12": 0xFFC9, "return": 0xFF0D, "\n": 0xFF0D}
# evdev's codes of the seat's buttons
BUTTONS = {"left": 0x110, "right": 0x111, "middle": 0x112}


class LinuxSeat:
    """Keys, the pointer and screenshots on scripts/headless.sh's display; `tool` names the caller in errors. Every
    seat (seat_win.WindowsSeat too) has attach, key, pointer, nudge, button, wheel, shot and close."""

    def __init__(self, tool):
        name = os.environ.get("WAYLAND_DISPLAY", "")
        if not name.startswith("wubble-headless-"):
            sys.exit(f"{tool}: run it inside scripts/headless.sh (see --help)")
        self.p = subprocess.Popen(["python3", "-I", "-c", SEAT, self.bus(name)], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True)
        self.send(("move", -10000, -10000), ("move", SIZE[0] // 2, SIZE[1] // 2))  # the display's centre

    def attach(self, pid):
        """The browser the seat serves is process `pid` (the display is the whole screen: nothing to do)."""

    @staticmethod
    def bus(name):
        """The headless mutter's session bus: from the environment of the mutter serving `name`."""
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/cmdline", "rb") as f:
                    args = f.read().decode(errors="replace").split("\0")
                if "mutter" not in os.path.basename(args[0]) or name not in args:
                    continue
                with open(f"/proc/{pid}/environ", "rb") as f:
                    env = dict(e.split("=", 1) for e in f.read().decode(errors="replace").split("\0") if "=" in e)
                return env["DBUS_SESSION_BUS_ADDRESS"]
            except (OSError, KeyError):
                continue
        sys.exit(f"no mutter serving {name}")

    def send(self, *ops):
        self.p.stdin.write("".join(" ".join(map(str, op)) + "\n" for op in ops))
        self.p.stdin.flush()

    def key(self, chords):
        """One or more chords, space-separated (`ctrl+k h e l l o`), sent in one batch: no gap between them."""
        ops = []
        for chord in [chords] if len(chords) == 1 else chords.split():
            syms = [KEYSYMS.get(k) or ord(k) for k in ([chord] if len(chord) == 1 else chord.split("+"))]
            ops += [("key", s, 1) for s in syms] + [("key", s, 0) for s in reversed(syms)]
        self.send(*ops)

    def pointer(self, x, y):
        """The pointer to the display's pixel x, y."""
        self.send(("move", -10000, -10000), ("move", x, y))

    def nudge(self, dx, dy):
        """The pointer by dx, dy from where it is: a held button stays held."""
        self.send(("move", dx, dy))

    def wheel(self, notches, sideways=False):
        """The wheel, `notches` notches: down for more than 0, right for more than 0 when sideways."""
        self.send(("wheel", notches, int(sideways)))

    def click(self):
        self.send(("move", 1, 1), ("move", -1, -1))
        self.button("left")

    def button(self, name, phase="click"):
        """Button `name` (BUTTONS) where the pointer is: pressed and released (click), or only pressed (down) or released
        (up)."""
        states = {"click": (1, 0), "down": (1,), "up": (0,)}[phase]
        self.send(*[("button", BUTTONS[name], state) for state in states])

    def shot(self, path):
        """The whole display as a PNG at `path`; returns once it is written."""
        self.send(("shot", path))
        while (line := self.p.stdout.readline()) and line.split() != ["shot", str(path)]:
            pass

    def close(self):
        self.p.stdin.close()
        self.p.wait(5)


def Seat(tool):
    """The seat of this platform (LinuxSeat, or seat_win.WindowsSeat)."""
    if WINDOWS:
        from seat_win import WindowsSeat

        return WindowsSeat(tool)
    return LinuxSeat(tool)
