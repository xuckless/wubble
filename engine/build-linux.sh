#!/usr/bin/env bash
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: engine/build-linux.sh
#
# Builds wubble's Chromium on Linux in Helium's Debian container (engine/helium-linux/docker):
#   1. Helium's steps (engine/helium-linux, vendored): the Chromium tarball, hash-checked; pruning, Helium's patch
#      series, domain and name substitution, translations, version, resources. Each is stamped in the tree, so a
#      later run skips what is done.
#   2. The shell (shell/ at the repo root, Preact) on the host: npm ci and npm run build, into shell/dist.
#   3. engine/apply.py on the host: //wubble with the shell's build, and engine/patches/series.
#   4. gn gen and the build (chrome, chromedriver) in out/Default, incremental after the first.
#   5. The agent relay (crates/wubble-mcp, Cargo release, through .local/bin/cargo.sh where the machine has it) installed
#      beside the browser as out/Default/wubble-mcp, where Settings > Agents (MCP) and packages/wubble-mcp look for it.
# The tree lives outside the repo (WUBBLE_ENGINE_BUILD, default .local/engine/helium-linux/build: 30+ GB; the first
# build took 2 h 8 min on 10 jobs here); out/Default/wubble is the browser.
# Env: MEM (the container's memory cap, default 16g, no swap), JOBS (siso's local jobs, default 10).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
build=${WUBBLE_ENGINE_BUILD:-$root/.local/engine/helium-linux/build}
image=chromium-builder:trixie-slim
mkdir -p "$build"

# one heavy build on the machine at a time (cargo.sh takes the same lock)
exec 9>"$root/.local/cargo.lock"
flock 9

docker buildx build --load -t "$image" -f "$here/helium-linux/docker/build.Dockerfile" \
  --build-arg "UID=$(id -u)" --build-arg "GID=$(id -g)" "$here/helium-linux/docker"

container() {
  docker run --rm -i --memory "${MEM:-16g}" --memory-swap "${MEM:-16g}" -u "$(id -u):$(id -g)" \
    -v "$here/helium-linux:/repo" -v "$build:/repo/build" -e "SISO_LIMITS=local=${JOBS:-10}" \
    "$image" bash -euo pipefail -c ". /repo/scripts/shared.sh; setup_environment; $1"
}

echo "build start $(date)"
# Helium's translations and resources are not stamped: rerun, they rewrite ~460 files with the same content and a new
# time, and the next build recompiles ~36,000 steps. Stamped here (Helium's scripts stay as vendored).
container 'fetch_sources false false; apply_patches; apply_domsub; helium_substitution;
           [ -f "$_src_dir/.wubble-i18n.stamp" ] || { helium_apply_translations; touch "$_src_dir/.wubble-i18n.stamp"; }
           helium_version;
           [ -f "$_src_dir/.wubble-resources.stamp" ] || { helium_resources; touch "$_src_dir/.wubble-resources.stamp"; }
           fetch_pgo_profile false'
(cd "$root/shell" && npm ci --no-audit --no-fund && npm run build)
python3 "$here/apply.py" "$build/src"
container 'write_gn_args; gn_gen; build'
# cargo.sh takes the lock itself: let go of it (another heavy build may start between the two; it then waits for that)
exec 9>&-
cargo=("$root/.local/bin/cargo.sh")
[[ -x ${cargo[0]} ]] || cargo=(cargo)
(cd "$root" && "${cargo[@]}" build --release --locked -p wubble-mcp --bin wubble-mcp)
install -m 755 "$root/target/release/wubble-mcp" "$build/src/out/Default/wubble-mcp"
echo "build end $(date)"
