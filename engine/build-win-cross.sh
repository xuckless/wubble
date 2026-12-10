#!/usr/bin/env bash
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: engine/build-win-cross.sh [target ...]        (default: base_unittests; then chrome)
#
# UNTESTED, best effort: wubble for Windows cross-compiled on this Linux box, to check that code compiles. The
# reviewer's native build (engine/build-windows.py on Windows) is the reference; this has never run.
#
# Runs engine/build-windows.py (its HOSTS row "linux") in Helium's Linux build container plus 7-Zip, under the same
# memory cap and lock as engine/build-linux.sh: the Windows tree in WUBBLE_WIN_BUILD (default
# .local/engine/helium-windows/build), the tarballs shared with the Linux build's download cache, the Linux host tools
# from its linux-x64 tarball, and Visual Studio and the SDK from a toolchain zip (package_from_installed.py 2026 -w
# 10.0.28000.0, made in our Windows VM; never published).
#
# The zip goes on a case-insensitive filesystem once (the SDK's includes differ in case; Chromium's builders use
# ciopfs), for example:
#   truncate -s 20G .local/engine/win-toolchain.img && mkfs.ext4 -O casefold .local/engine/win-toolchain.img
#   sudo mount -o loop .local/engine/win-toolchain.img .local/engine/win-toolchain && sudo chown $USER: $_
#   chattr +F .local/engine/win-toolchain && mkdir .local/engine/win-toolchain/<hash> && unzip <hash>.zip -d $_
# WUBBLE_VS is that <hash> folder. Env: MEM (default 16g), JOBS (default 10).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
build=${WUBBLE_WIN_BUILD:-$root/.local/engine/helium-windows/build}
vs=$(cd "${WUBBLE_VS:?set WUBBLE_VS to the unpacked toolchain zip}" && pwd)
[[ -d $vs/vc ]] || { echo "error: $vs is not on a case-insensitive filesystem (no vc/ for VC/)" >&2; exit 1; }
image=wubble-win-cross
mkdir -p "$build"

exec 9>"$root/.local/cargo.lock"
flock 9

docker buildx build --load -t chromium-builder:trixie-slim -f "$here/helium-linux/docker/build.Dockerfile" \
  --build-arg "UID=$(id -u)" --build-arg "GID=$(id -g)" "$here/helium-linux/docker"
docker buildx build --load -t "$image" - <<'EOF'
FROM chromium-builder:trixie-slim
USER root
RUN apt-get -y install 7zip
USER builder
EOF

(cd "$root/shell" && npm ci --no-audit --no-fund && npm run build)
docker run --rm -i --memory "${MEM:-16g}" --memory-swap "${MEM:-16g}" -u "$(id -u):$(id -g)" \
  -v "$root:$root" -v "$build:$build" -v "$vs:/vs:ro" -w "$root" \
  -e "WUBBLE_WIN_BUILD=$build" -e "WUBBLE_DOWNLOAD_CACHE=$root/.local/engine/helium-linux/build/download_cache" \
  -e WUBBLE_VS=/vs -e "SISO_LIMITS=local=${JOBS:-10}" \
  "$image" python3 engine/build-windows.py "${@:-base_unittests}"
