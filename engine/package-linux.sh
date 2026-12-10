#!/bin/sh
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: engine/package-linux.sh [--allow-version-mismatch]
#
# Packs the built Linux tree (engine/build-linux.sh's out/Default; WUBBLE_ENGINE_BUILD as there) into dist/:
#   wubble-<V>-linux-x86_64.tar.xz         the bundle: the update archive 0.6.6's updater installs and what install.sh unpacks
#   wubble-<V>-linux-x86_64.debug.tar.xz   the split debug symbols of its ELF files (not shipped in the bundle)
#   *.sha256                               `sha256sum` lines for each
# The layout is 0.6.6's (tag v0.6.6, scripts/release/package-linux.sh; docs/release.md "The update contract"): one top
# folder wubble-<V>-linux-x86_64 holding the program `wubble` (the browser itself: the updater starts
# versions/<V>/wubble and install.sh links ~/.local/bin/wubble to current/wubble), release.json
# ({"version","platform","commit"}: the updater refuses a bundle without it or of another version or platform),
# share/applications/wubble.desktop and share/icons/hicolor (install.sh installs them), and the notices.
# The runtime files are Helium's list (engine/helium-linux/package/runtime-files.txt, as Chrome's
# chrome/installer/linux/common/installer.py stages them) with wubble's names, plus wubble's own; ELF files are
# stripped, their symbols kept in the .debug archive (objcopy --only-keep-debug and a debuglink, as 0.6.6 did).
# No chrome-sandbox: Chromium uses the user-namespace sandbox (install.sh says what Ubuntu's restriction needs).
#
# The version is Cargo.toml's [workspace.package] one and must be the one the tree was built with (wubble/core/VERSION,
# what the browser compares with the manifest); --allow-version-mismatch packs an older build under the new version,
# for a dry run of the update only, never for a release.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
build=${WUBBLE_ENGINE_BUILD:-$repo/.local/engine/helium-linux/build}
out=$build/src/out/Default
platform=linux-x86_64

# What the browser needs beside it at runtime (paths under out/Default); a folder is copied whole, locales/ only its
# .pak files. OPTIONAL: copied when the build made them.
RUNTIME="wubble wubble_crashpad_handler wubble-mcp resources.pak chrome_100_percent.pak chrome_200_percent.pak icudtl.dat
v8_context_snapshot.bin libEGL.so libGLESv2.so libqt5_shim.so libqt6_shim.so libvk_swiftshader.so libvulkan.so.1
vk_swiftshader_icd.json product_logo_256.png hyphen-data fonts"
OPTIONAL="wubble-ffmpeg MEIPreload default_apps"
# The notices and where they come from (repo-relative, or under the tree's out/ for Chromium's credits).
NOTICES="LICENSE:LICENSE THIRD_PARTY_NOTICES.md:THIRD_PARTY_NOTICES.md"

say() { printf 'package-linux: %s\n' "$*"; }
die() {
    printf 'package-linux: %s\n' "$*" >&2
    exit 1
}

allow_mismatch=0
for arg in "$@"; do
    case $arg in
    --allow-version-mismatch) allow_mismatch=1 ;;
    *) die "usage: $0 [--allow-version-mismatch]" ;;
    esac
done
for tool in objcopy strip file tar xz sha256sum git; do
    command -v "$tool" >/dev/null 2>&1 || die "needs $tool"
done
[ -x "$out/wubble" ] || die "no build at $out (engine/build-linux.sh)"

cd "$repo"
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ -n "$version" ] || die "no [workspace.package] version in Cargo.toml"
built=$(cat "$build/src/wubble/core/VERSION")
if [ "$built" != "$version" ]; then
    [ "$allow_mismatch" = 1 ] || die "the tree was built as $built, Cargo.toml says $version: rebuild (engine/build-linux.sh)"
    say "warning: packing a $built build as $version (--allow-version-mismatch): a dry run only, never a release"
fi
commit=$(git rev-parse HEAD)
[ -z "$(git status --porcelain)" ] || say "warning: the work tree has changes; the bundle names commit $commit"

dist=$repo/dist
top=wubble-$version-$platform
stage=$dist/stage/$top
debug=$dist/stage/$top.debug
rm -rf "$dist/stage"
mkdir -p "$stage/locales" "$debug"

say "copying the runtime from $out"
for f in $RUNTIME; do
    [ -e "$out/$f" ] || die "$out/$f is missing"
    cp -R "$out/$f" "$stage/$f"
done
for f in $OPTIONAL; do
    if [ -e "$out/$f" ]; then cp -R "$out/$f" "$stage/$f"; fi
done
cp "$out"/locales/*.pak "$stage/locales/"

say "splitting the symbols"
for f in "$stage"/*; do
    case $(file -b "$f") in ELF*) ;; *) continue ;; esac
    name=$(basename "$f")
    objcopy --only-keep-debug "$f" "$debug/$name.debug"
    strip --strip-debug --strip-unneeded "$f"
    objcopy --add-gnu-debuglink="$debug/$name.debug" "$f"
done

say "writing release.json, the desktop entry, the icons and the notices"
printf '{"version":"%s","platform":"%s","commit":"%s"}\n' "$version" "$platform" "$commit" >"$stage/release.json"
mkdir -p "$stage/share/applications" "$stage/share/icons"
cp assets/icons/linux/wubble.desktop "$stage/share/applications/wubble.desktop"
cp -R assets/icons/linux/hicolor "$stage/share/icons/hicolor"
for pair in $NOTICES; do cp "${pair%%:*}" "$stage/${pair#*:}"; done
cp "$out/gen/components/resources/about_credits.html" "$stage/CREDITS.html" || die "no Chromium credits in the tree's gen/"
chromium=$(cat engine/helium-linux/helium-chromium/chromium_version.txt)
cat >"$stage/SOURCE.md" <<EOF
# Source code

Wubble is free software under the GNU General Public License, version 3 only (LICENSE).

The complete corresponding source of this build ($version, commit $commit) is the tag v$version of
https://github.com/xuckless/wubble (git clone, then git checkout v$version): wubble's own code, Helium for Linux
vendored in engine/helium-linux (its patches on Chromium $chromium; Chromium's source is downloaded and checked by
its hash in engine/helium-linux/helium-chromium/downloads.ini), wubble's patches in engine/patches, and the build,
engine/build-linux.sh, then engine/package-linux.sh. Chromium's licences: CREDITS.html; code ported into wubble:
THIRD_PARTY_NOTICES.md.
EOF

say "packing (xz -9, a few minutes)"
tar_owner=
if tar --version 2>/dev/null | grep -q GNU; then
    tar_owner="--owner=0 --group=0 --numeric-owner --sort=name"
fi
# shellcheck disable=SC2086 # a list of options
tar $tar_owner -C "$dist/stage" -cf - "$top" | xz -T0 -9 --memlimit-compress=25% >"$dist/$top.tar.xz"
# shellcheck disable=SC2086
tar $tar_owner -C "$dist/stage" -cf - "$top.debug" | xz -T0 -6 --memlimit-compress=25% >"$dist/$top.debug.tar.xz"
(cd "$dist" && sha256sum "$top.tar.xz" >"$top.tar.xz.sha256" && sha256sum "$top.debug.tar.xz" >"$top.debug.tar.xz.sha256")
rm -rf "$dist/stage"

say "done:"
(cd "$dist" && ls -l "$top".*)
