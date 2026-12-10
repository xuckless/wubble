#!/usr/bin/env python3
"""The Chromium base's acceptance checklist, the parts a machine can answer: run it on every new
base (each fortnightly rebase) before wubble builds on it. Hand run, on the invisible display:

    ~/Dev/wubble/.local/bin/run.sh timeout 300 scripts/headless.sh \\
      python3 scripts/base-check.py --chrome .local/engine/helium-linux/build/src/out/Default/chrome \\
      --clips .local/engine/cef-build/clips

On Windows, in the session you are logged into (the VM's desktop, no headless.sh), with chrome.exe:
    python scripts\\base-check.py --chrome out\\Default\\chrome.exe --clips CLIPS

1. Codecs: each clip (scripts/codec-clips.sh makes them) plays: a <video>/<audio> reaches 0.5 s of
   playback, or reports its media error; plus MediaSource.isTypeSupported for the MSE types.
2. Extensions: through the DevTools endpoint (the profile's DevToolsActivePort), uBlock Origin's
   background page runs, which only an MV2 extension has.
Checked from the source instead (see todo/chromium-roadmap.md Phase 0): touchpad swipe navigation
(kTouchpadOverscrollHistoryNavigation is on by default on Linux) and phone passkeys (the relay
domains cable.ua5v.com and cable.auth.com match no domain-substitution rule). Left to the hand:
a security key, a phone passkey, installing from the Chrome Web Store, touchpad gestures.

Prints one line per check and exits 1 if any fails. Standard library only.
"""
import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "bench"))
import common  # noqa: E402

# (clip, element); a clip missing from --clips is reported, not failed
CLIPS = [("h264-aac.mp4", "video"), ("h264.mp4", "video"), ("hevc.mp4", "video"), ("av1.mp4", "video"),
         ("av1-opus.webm", "video"), ("vp8-vorbis.webm", "video"), ("mse-vp9.webm", "video"),
         ("audio.m4a", "audio"), ("audio.mp3", "audio"), ("audio.opus", "audio"), ("audio.ogg", "audio"),
         ("audio.flac", "audio"), ("audio.wav", "audio")]
MSE = ['video/mp4; codecs="avc1.64001f,mp4a.40.2"', 'video/mp4; codecs="hvc1.1.6.L93.B0"',
       'video/mp4; codecs="av01.0.05M.08"', 'video/webm; codecs="vp9"', 'video/webm; codecs="vp09.00.10.08"',
       'audio/mp4; codecs="mp4a.40.2"', 'audio/webm; codecs="opus"', 'audio/mp4; codecs="flac"']

PAGE = """<!doctype html><meta charset=utf-8><title>base-check</title><body><script>
const log = q => fetch('/log?' + new URLSearchParams(q));
const clips = %s, mse = %s;
for (const t of mse) log({mse: t, ok: MediaSource.isTypeSupported(t)});
(async () => {
  for (const [src, tag] of clips) {
    const ok = await new Promise(done => {
      const m = document.createElement(tag); m.muted = true; m.src = 'clips/' + src;
      const end = setTimeout(() => done('timeout'), 8000);
      m.ontimeupdate = () => { if (m.currentTime >= 0.5) { clearTimeout(end); done('played'); } };
      m.onerror = () => { clearTimeout(end); done('error ' + (m.error && m.error.code)); };
      document.body.append(m); m.play().catch(e => { clearTimeout(end); done('play() ' + e.name); });
    });
    log({clip: src, result: ok});
  }
  log({done: 1});
})();
</script>"""


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--chrome", required=True, help="the base's chrome binary")
    ap.add_argument("--clips", required=True, help="the folder scripts/codec-clips.sh wrote")
    a = ap.parse_args()
    root, prof = Path(tempfile.mkdtemp(prefix="base-check-")), Path(tempfile.mkdtemp(prefix="base-check-prof-"))
    clips = Path(a.clips).resolve()
    present = [(c, t) for c, t in CLIPS if (clips / c).exists()]
    common.link_dir(root / "clips", clips)
    (root / "index.html").write_text(PAGE % (json.dumps(present), json.dumps(MSE)))
    loop = common.Loopback(root)
    p = subprocess.Popen([a.chrome, f"--user-data-dir={prof}", "--no-first-run", "--no-default-browser-check",
                          "--remote-debugging-port=0", "--autoplay-policy=no-user-gesture-required",
                          "--password-store=basic", f"{loop.base}/index.html"],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **common.NEW_GROUP)
    failed, lines = False, []
    try:
        if loop.last(0, "done", wait=120) is None:
            lines.append("FAIL page: never finished (did the window open?)")
            failed = True
        for e in loop.since(0, "mse"):
            ok = e["ok"] == "true"
            failed |= not ok
            lines.append(f"{'ok  ' if ok else 'FAIL'} MSE {e['mse']}")
        for e in loop.since(0, "clip"):
            ok = e["result"] == "played"
            failed |= not ok
            lines.append(f"{'ok  ' if ok else 'FAIL'} plays {e['clip']}: {e['result']}")
        lines += [f"--   missing clip {c} (scripts/codec-clips.sh)" for c, _ in CLIPS if (c, _) not in present]
        port = (prof / "DevToolsActivePort").read_text().split()[0]
        targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
        ubo = [t for t in targets if t.get("type") == "background_page" and "uBlock" in t.get("title", "")]
        failed |= not ubo
        lines.append(f"{'ok  ' if ubo else 'FAIL'} uBlock Origin runs as an MV2 background page"
                     + ("" if ubo else f" (extension targets: {[t.get('title') for t in targets if 'extension' in t.get('url', '')]})"))
    except OSError as err:
        lines.append(f"FAIL DevTools endpoint: {err}")
        failed = True
    finally:
        common.stop_tree(p, 15)
        loop.close()
        shutil.rmtree(root, ignore_errors=True)
        shutil.rmtree(prof, ignore_errors=True)
    print("\n".join(lines))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
