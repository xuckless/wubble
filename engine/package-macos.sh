#!/bin/sh
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: sh package-macos.sh [VERSION]      (on the Mac, as the GUI user, in Terminal: the login Keychain must be open)
#
# Signs, notarizes and packs the built Wubble.app as wubble VERSION (default RELEASE below) for macOS, as tag v0.6.6's
# scripts/release/package-macos.sh did for the CEF app (docs/release.md). It builds nothing:
#   1. checks the build is VERSION: the checkout's Cargo.toml and the tree's wubble/core/VERSION (what the browser's
#      update check compares) both say it (engine/build-macos.py builds it after the version commit);
#   2. a copy of out/Default/Wubble.app gets release.json ({"version","platform","commit"}: 0.6.6's updater and
#      install.sh take a bundle only with it, in Contents/Resources) and the notices, and is signed and notarized by
#      engine/sign-macos.py, which also makes the .dmg; Widevine's VMP signature is skipped this release;
#   3. the update archive: the stapled app as the one top entry `wubble.app` (the name 0.6.6's updater and install.sh
#      want; the folder's name is no part of the signature), and the dSYMs as the .debug archive.
# Writes into WUBBLE_DIST: wubble-<V>-macos-<arch>.tar.xz, .dmg, .debug.tar.xz and their .sha256. Nothing is uploaded
# or signed for the updater here: the Linux side signs the .tar.xz with engine/release.py and adds it to the manifest.
# Env: WUBBLE_REPO (required: the checkout the app was built from), WUBBLE_MAC_BUILD (required: its build tree),
# WUBBLE_DIST (the output folder, default ./wubble-<V>-dist), WUBBLE_SIGN_IDENTITY (default: the Keychain's one "Developer ID Application" identity),
# WUBBLE_NOTARY_PROFILE (default: wubble).
set -eu

RELEASE=0.7.0
version=${1:-$RELEASE}
repo=${WUBBLE_REPO:?set WUBBLE_REPO to the checkout the app was built from}
build=${WUBBLE_MAC_BUILD:?set WUBBLE_MAC_BUILD to its build tree}
dist=${WUBBLE_DIST:-$PWD/wubble-$version-dist}
profile=${WUBBLE_NOTARY_PROFILE:-wubble}
out=$build/src/out/Default

say() { printf '%s: %s\n' "$version" "$*"; }
die() {
    printf '%s: %s\n' "$version" "$*" >&2
    exit 1
}

[ "$(uname -s)" = Darwin ] || die "runs on macOS only"
case $(uname -m) in
arm64) arch=aarch64 ;;
x86_64) arch=x86_64 ;;
*) die "unknown processor $(uname -m)" ;;
esac
for tool in git codesign xcrun ditto tar shasum security spctl python3; do
    command -v "$tool" >/dev/null 2>&1 || die "needs $tool"
done
[ -d "$out/Wubble.app" ] || die "no $out/Wubble.app (set WUBBLE_MAC_BUILD)"
[ -f "$repo/engine/sign-macos.py" ] || die "no wubble checkout at $repo (set WUBBLE_REPO)"
said=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")
[ "$said" = "$version" ] || die "$repo's Cargo.toml says $said, not $version"
built=$(cat "$build/src/wubble/core/VERSION")
[ "$built" = "$version" ] || die "the app was built as $built: rebuild (engine/build-macos.py) at $version first"
commit=$(git -C "$repo" rev-parse HEAD)
[ -z "$(git -C "$repo" status --porcelain)" ] || say "warning: $repo has changes; the bundle names commit $commit"

identity=${WUBBLE_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
    sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p' | head -n 1)}
[ -n "$identity" ] || die "no Developer ID Application identity in the Keychain (set WUBBLE_SIGN_IDENTITY)"
xcrun notarytool history --keychain-profile "$profile" >/dev/null 2>&1 ||
    die "the notary profile $profile does not answer: unlock the Keychain (run this in Terminal), or set WUBBLE_NOTARY_PROFILE"
say "identity: $identity"
say "notary profile: $profile"
say "app: $out/Wubble.app, commit $commit"

stage=$dist/stage
rm -rf "$stage"
mkdir -p "$stage"
app=$stage/Wubble.app
ditto "$out/Wubble.app" "$app"
res=$app/Contents/Resources
printf '{"version":"%s","platform":"%s","commit":"%s"}\n' "$version" "macos-$arch" "$commit" >"$res/release.json"
cp "$repo/LICENSE" "$repo/THIRD_PARTY_NOTICES.md" "$res/"
cp "$out/gen/components/resources/about_credits.html" "$res/CREDITS.html"
chromium=$(cat "$repo/engine/helium-linux/helium-chromium/chromium_version.txt")
cat >"$res/SOURCE.md" <<EOF
# Source code

Wubble is free software under the GNU General Public License, version 3 only (LICENSE).

The complete corresponding source of this build ($version, commit $commit) is the tag v$version of
https://github.com/xuckless/wubble: wubble's own code, Helium for macOS vendored in engine/helium-macos (with
engine/helium-linux's helium-chromium: its patches on Chromium $chromium), wubble's patches in engine/patches, and the
build, engine/build-macos.py, then engine/package-macos.sh. Chromium's licences: CREDITS.html; code ported into
wubble: THIRD_PARTY_NOTICES.md.
EOF

say "signing and notarizing (engine/sign-macos.py; each notary wait can take several minutes)"
# Widevine's VMP signature (castLabs EVS) is skipped this release: sign-macos.py skips it without the account
env -u EVS_ACCOUNT_NAME -u EVS_PASSWD python3 "$repo/engine/sign-macos.py" "$app" --identity "$identity" \
    --notary-profile "$profile" --version "$version" --arch "$arch" --out "$dist"

name=wubble-$version-macos-$arch
say "packing the update archive (wubble.app)"
mkdir -p "$stage/update"
ditto "$app" "$stage/update/wubble.app"
codesign --verify --deep --strict "$stage/update/wubble.app"
spctl --assess --type execute "$stage/update/wubble.app" || die "Gatekeeper refuses the packed app"
(cd "$stage/update" && COPYFILE_DISABLE=1 tar --no-mac-metadata -cJf "$dist/$name.tar.xz" wubble.app)

say "packing the symbols"
mkdir -p "$stage/$name.debug"
for dsym in "$out"/Wubble*.dSYM "$out"/chrome_crashpad_handler.dSYM; do
    ditto "$dsym" "$stage/$name.debug/$(basename "$dsym")"
done
(cd "$stage" && COPYFILE_DISABLE=1 tar --no-mac-metadata -cJf "$dist/$name.debug.tar.xz" "$name.debug")
rm -rf "$stage"
(cd "$dist" && shasum -a 256 "$name.tar.xz" >"$name.tar.xz.sha256" && shasum -a 256 "$name.debug.tar.xz" >"$name.debug.tar.xz.sha256")

say "done: the files are in $dist. Nothing was uploaded; tell the Linux side it is ready."
ls -l "$dist"
