#!/usr/bin/env bash
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: engine/apply.sh <chromium-src> [--check]
#
# Puts wubble into a Chromium tree that already has Helium's series: copies engine/src/wubble to <src>/wubble
# (//wubble), the store (crates/wubble-core) to <src>/wubble/core and the shell's build (shell/dist, with its
# files.json) to <src>/wubble/shell, then applies
# engine/patches/series in order, strictly (exact context, no fuzz; line offsets are fine), then brands the tree
# (engine/brand.py: wubble's name in the UI strings, its icons). Each patch applied is stamped by name and hash in
# <src>/.wubble-patches: a patch whose context a later patch changed no longer reverses cleanly, so the stamp is what
# says it is in. --check
# changes nothing and reports, per item, whether it is applied, would apply, or has drifted.
#
# Modelled on Ardia v0.2.50 engine/ardiacore-linux/apply.sh (copy the layer, --check reports drift), Copyright 2026
# Mantra Patel, Apache-2.0.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
shell=$(cd "$here/.." && pwd)/shell/dist
core=$(cd "$here/.." && pwd)/crates/wubble-core
src=${1:?usage: apply.sh <chromium-src> [--check]}
mode=${2:-}
[[ -z $mode || $mode == --check ]] || { echo "usage: apply.sh <chromium-src> [--check]" >&2; exit 64; }
[[ -f $src/chrome/VERSION ]] || { echo "error: $src is not a Chromium src directory" >&2; exit 1; }
[[ -f $shell/files.json ]] || { echo "error: no shell build in $shell: run npm ci && npm run build in shell/" >&2; exit 1; }

drift=0
strict=(-p1 -F0 -N -s --no-backup-if-mismatch -d "$src")
stamp=$src/.wubble-patches
touch "$stamp"

if [[ $mode == --check ]]; then
  { diff -rq -x shell -x core "$here/src/wubble" "$src/wubble" && diff -rq "$shell" "$src/wubble/shell" &&
    diff -rq -x target -x VERSION "$core" "$src/wubble/core"; } >/dev/null 2>&1 \
    && echo "same:    //wubble" || echo "differs: //wubble (apply copies it)"
else
  # rsync keeps each file's time, so only what changed here recompiles
  rsync -a --delete --exclude=/shell/ --exclude=/core/ "$here/src/wubble/" "$src/wubble/"
  rsync -a --delete "$shell/" "$src/wubble/shell/"
  rsync -a --delete --exclude=/target/ --exclude=/VERSION "$core/" "$src/wubble/core/"
  # wubble's version, [workspace.package]'s in Cargo.toml, for GN to give the store as Cargo does (BUILD.gn rustenv);
  # written only when it changed, so gn gen does not run again for nothing
  version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' "$core/../../Cargo.toml")
  [[ -n $version ]] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
  [[ $(cat "$src/wubble/core/VERSION" 2>/dev/null) == "$version" ]] || echo "$version" >"$src/wubble/core/VERSION"
  echo "copied:  //wubble"
fi

while read -r patch; do
  [[ -z $patch || $patch == \#* ]] && continue
  file=$here/patches/$patch
  sum="$patch $(sha256sum <"$file" | cut -d' ' -f1)"
  if grep -qxF "$sum" "$stamp"; then
    echo "applied: $patch"
  elif patch "${strict[@]}" -R --dry-run <"$file" >/dev/null 2>&1; then
    echo "applied: $patch"
    [[ $mode == --check ]] || echo "$sum" >>"$stamp"
  elif ! patch "${strict[@]}" --dry-run <"$file" >/dev/null 2>&1; then
    echo "drift:   $patch" >&2
    drift=1
    [[ $mode == --check ]] || exit 1
  elif [[ $mode == --check ]]; then
    echo "applies: $patch"
  else
    patch "${strict[@]}" <"$file"
    echo "$sum" >>"$stamp"
    echo "patched: $patch"
  fi
done <"$here/patches/series"

python3 "$here/brand.py" "$src" $mode
exit $drift
