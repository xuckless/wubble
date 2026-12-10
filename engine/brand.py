#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: engine/brand.py <chromium-src> [--check]

wubble's name and icons in a Chromium tree that has Helium's (engine/build-linux.sh runs Helium's name substitution,
translations and resources first; engine/apply.py runs this after its patches), with Helium's own tools
(engine/helium-linux/helium-chromium/utils, GPL-3.0):
  strings  Helium's name in the UI strings (.grd, .grdp and their .xtb translations) becomes Wubble, by Helium's
           name_substitution with RULES in place of its own: the fingerprint of each message that changes is carried
           into its translations. Where a string names Helium itself (its services and their servers, its partners, its
           work) it stays Helium, and the About page credits Helium beside Chromium.
  icons    engine/brand-resources.txt: wubble's icons over Helium's, by Helium's replace_resources.py.
Both run again only when their inputs change (this file, the list, the icons): the tree keeps what it was branded with
in .wubble-brand.stamp, and the strings' originals in <src>/../wubble-namesubs.tar.gz, put back before a new run.
--check changes nothing and says whether the tree is branded as now.
"""
import functools
import hashlib
import multiprocessing
import os
import re
import sys
import tarfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ENGINE = Path(__file__).resolve().parent
ICONS = ENGINE.parent / "assets" / "icons"
RESOURCES = ENGINE / "brand-resources.txt"
sys.path.insert(0, str(ENGINE / "helium-linux" / "helium-chromium" / "utils"))
import name_substitution  # noqa: E402
import name_substitution_utils  # noqa: E402
import replace_resources  # noqa: E402

# Helium's REPLACEMENT_REGEXES, with wubble's values: (pattern, replacement), in order, on every message's text.
RULES = [
    # Helium's own, kept: its services (and their servers, bangs list and partners), its work, its checks
    (r"Helium( [Ss]ervices| [Ss]ervers| bangs| [Pp]artner)", r"Helium_keep\1"),
    (r"(development of|verified by) Helium(?!\w)", r"\1 Helium_keep"),
    # the authors of what the About page shows: wubble's
    (r"The Helium Authors", r"The Wubble Authors"),
    # Chrome's own pages by wubble's scheme (engine/patches/wubble-scheme.patch)
    (r"(\b)helium://", r"\1wubble://"),
    # the product
    (r"Helium(?!\w)", r"Wubble"),
    (r"_keep", r""),
    # the About page's credit line names Helium beside Chromium
    (r"Wubble is made possible by the ", r"Wubble is made possible by Helium, the "),
]


def use_rules():
    """Helium's name substitution with RULES in place of its own, in this process."""
    name_substitution_utils.REPLACEMENT_REGEXES = [(re.compile(p), r) for p, r in RULES]


def stamp():
    """What the tree is branded with: this file, the list and every icon it names."""
    digest = hashlib.sha256()
    for path in (Path(__file__), RESOURCES):
        digest.update(path.read_bytes())
    for line in RESOURCES.read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            digest.update((ICONS / line.split()[0]).read_bytes())
    return digest.hexdigest()


def main():
    if len(sys.argv) not in (2, 3) or sys.argv[2:] not in ([], ["--check"]):
        sys.exit(__doc__)
    src = Path(sys.argv[1]).resolve()
    stamp_file, backup = src / ".wubble-brand.stamp", src.parent / "wubble-namesubs.tar.gz"
    want = stamp()
    if stamp_file.exists() and stamp_file.read_text() == want:
        print("same:    brand")
        return
    if sys.argv[2:]:
        print("differs: brand (apply brands it)")
        return
    if backup.exists():
        name_substitution.do_unsubstitution(src, backup)
    # each worker takes RULES as it starts, spawned alike on Linux and Windows (which cannot fork); at most 32 as
    # Helium for Windows runs it (Windows allows 61)
    name_substitution.ProcessPoolExecutor = functools.partial(
        ProcessPoolExecutor, mp_context=multiprocessing.get_context("spawn"), initializer=use_rules)
    name_substitution.do_substitution(src, backup, min(32, os.cpu_count()), False)
    # Helium's writer puts an XML declaration on every file it changes; a file that had none keeps none (Helium's
    # onboarding reads its own .grdp, whose first element must be <grit-part>)
    with tarfile.open(backup) as originals:
        for member in originals:
            path = src / member.name
            text = path.read_text(encoding="utf-8")
            if not originals.extractfile(member).read().startswith(b"<?xml") and text.startswith("<?xml"):
                path.write_text(text.split("\n", 1)[1], encoding="utf-8", newline="")
    replace_resources.copy_resources(RESOURCES, ICONS, src)
    stamp_file.write_text(want)
    print("branded: strings and icons")


if __name__ == "__main__":
    main()
