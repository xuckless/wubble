# Releases

How wubble ships from 0.7.0 (the Chromium-based wubble): a `.tar.xz` and `scripts/release/install.sh` on Linux, a signed
and notarized `.dmg` and the same script on macOS, all on GitHub Releases of `xuckless/wubble`. 0.6.x installs are offered
each release by their own updater, so every release keeps 0.6.6's update contract below. The 0.6.x release process:
[archive/cef-slint/release.md](archive/cef-slint/release.md).

## The update contract (0.6.6's updater; tag v0.6.6)

What a 0.6.x install checks, downloads and installs (`crates/wubble-core/src/update{,/manifest,/install}.rs`,
`crates/wubble/src/updater{,/install,/net}.rs`). Every release must keep all of it.

- **Manifests:** the rolling release `updates` (a prerelease) holds `stable.json` and `preview.json`, each with its
  `.minisig`, both byte copies of the release's `latest.json`. A plain version (`0.6.6`) reads `stable.json`, a
  `-preview.N` one `preview.json`; `install.sh` reads `preview.json` by default. Fetched with one plain GET each
  (`User-Agent: wubble`, HTTPS only, redirects followed, at most 64 KiB), when wubble opens (Settings > Updates' switch,
  on by default in 0.6.x, at most every 6 h) and on "Check now".
- **Manifest:** JSON, `{"schema":1,"version","date","notes","platforms":{"<id>":{"url","size","sha256","signature"}}}`;
  `schema` must be 1, `version` SemVer; ids `linux-x86_64`, `macos-aarch64` (`macos-x86_64` known, never built);
  `sha256` lowercase hex; `signature` the archive's whole `.minisig` text. Unknown fields are ignored. Offered only when
  newer than the running version (SemVer precedence), accepted by the channel, not the version that once failed to
  start there, and with this platform's entry (else "no build for <id>"); archives over 2 GiB are refused.
- **Signatures:** minisign, prehashed (Ed25519 over BLAKE2b-512, algorithm `ED`; legacy signatures are refused), by the
  one key compiled into 0.6.x (public `RWTnFx9Fhg43QcjvADtCopb89Q392ewf5ZLKBmzS8072IWc0OJVlL0lK`, the `PUBLIC_KEY` of
  `install.sh`; secret in `~/.config/wubble-release/` on the release machine). The manifest's own signature is checked
  before any field is read; the archive's size, SHA-256 and own signature before it is unpacked.
- **Archive:** `wubble-<V>-<id>.tar.xz` (xz, multi-block is fine), holding exactly one top folder. Linux: any name
  (`wubble-<V>-linux-x86_64`), with `release.json` and the program `wubble` at its top. macOS: `wubble.app` exactly,
  `release.json` in `Contents/Resources`. `release.json` is `{"version","platform","commit"}` and must name the
  manifest's version and this platform, else the bundle is refused.
- **Linux install:** `$XDG_DATA_HOME/wubble` (default `~/.local/share/wubble`): the update is unpacked to
  `updates/staging/`, moved to `versions/<V>/`, and `current` (a relative link, `versions/<V>`) is switched to it by a
  rename at once; `updates/launch.json` records `{"good","staged","trial","bad"}`. "Restart to update" quits and runs
  `current/wubble` with no arguments once the old process is gone. `~/.local/bin/wubble` links to `current/wubble`, and
  the desktop entry (`~/.local/share/applications/wubble.desktop`, `Exec=~/.local/bin/wubble %U`) is install.sh's, not
  touched by the updater. A 0.6.6 binary started again finds `staged` newer than itself and `exec`s
  `versions/<V>/wubble` with its arguments.
- **macOS install:** `/Applications/wubble.app` or `~/Applications/wubble.app`; the checked `wubble.app` is
  un-quarantined and staged in `~/Library/Application Support/wubble/updates/staged/`; "Restart to update" runs the
  old `wubble.app/Contents/MacOS/wubble`, which at start moves the running app to `updates/previous/`, the staged one
  into place, and `exec`s `wubble.app/Contents/MacOS/wubble` (Wubble.app's `Wubble`, the same file on the default
  case-insensitive disk).
- **What 0.7.0 does with it:** nothing more. It keeps no launch record, so 0.6.x's rollback after three failed starts
  never fires, and it never prunes `versions/0.6.6` or `updates/previous/wubble.app` (the way back, by hand).

## The update check from 0.7.0

0.7.0 only checks (docs/decisions.md "Updates"): with Settings > Updates on (off by default) it reads the same
`updates/<channel>.json` (schema 1, unsigned check), and a newer release with this platform's entry is a toast whose
"Get it" opens `releases/tag/v<V>`. It installs nothing: 0.7.x installs update by running `install.sh` again (or
the `.dmg`). The manifest keeps 0.6.6's form and signature, so one manifest serves both.

## Profiles

0.6.x kept its profile in the install's folder (`~/.local/share/wubble`: `wubble.db`, `cef/`, blocker lists; macOS
`~/Library/Application Support/wubble`). 0.7.0 is Chromium's user data folder: `~/.config/wubble` (cache
`~/.cache/wubble`) on Linux, `~/Library/Application Support/Wubble` on macOS, which on the default case-insensitive disk
is 0.6.x's folder: Chromium's files (`Local State`, `Default/`, ...) go beside 0.6.x's, which it never reads; only
`Crashpad/` is shared. Nothing of 0.6.x's is moved or deleted; 0.7.0 starts with a fresh profile. 0.6.x's data is in
its own formats (its SQLite `wubble.db`, a CEF profile in `cef/`), which Settings > Import does not read yet.

## Each release

1. Set `[workspace.package] version` in `Cargo.toml` (`0.7.0`), commit; build Linux (`engine/build-linux.sh`) and the Mac
   (`engine/build-macos.py` on the Mac) from that commit, so the browser carries the version (`wubble/core/VERSION`).
2. Linux, here: `engine/package-linux.sh` (in a worktree: `WUBBLE_ENGINE_BUILD=<repo>/.local/engine/helium-linux/build`)
   writes `dist/wubble-<V>-linux-x86_64.tar.xz`, `.debug.tar.xz` and their `.sha256`.
3. macOS: the owner runs `engine/package-macos.sh` on the Mac in Terminal, with `WUBBLE_REPO` and `WUBBLE_MAC_BUILD` set
   (the login Keychain holds the Developer ID identity and the notarytool profile `wubble`). It signs, notarizes and
   staples a copy of the built `Wubble.app` (`engine/sign-macos.py`; Widevine's VMP signature skipped), and writes
   `wubble-<V>-macos-aarch64.tar.xz` (top entry `wubble.app`), `.dmg`, `.debug.tar.xz` and `.sha256`s into
   `WUBBLE_DIST` (default `./wubble-<V>-dist`). Copy them into `dist/`.
4. Sign here (`minisign` installed; the key and its password file in `~/.config/wubble-release/`):
   `engine/release.py sign dist/wubble-<V>-*.tar.xz` (not the `.debug` ones: nothing installs them), then
   `engine/release.py manifest --version <V> --base-url https://github.com/xuckless/wubble/releases/download/v<V> --out dist/latest.json dist`
   and `engine/release.py sign dist/latest.json`.
5. Dry run before publishing, entirely local: a folder shaped like the releases (`v<V>/` with the archives, `.sha256`
   and `.minisig`, `updates/stable.json` and `preview.json` with `.minisig`), then
   `WUBBLE_RELEASES=file://<folder> sh scripts/release/install.sh` in a throwaway `HOME` (fresh install, and with
   `--version` of the previous one then again), and 0.6.6's updater against it (below). Start the installed program
   on the invisible display (`run.sh timeout 120 scripts/headless.sh`) with the loopback-only resolver rules: it starts,
   and the first start opens no tab but the start page.
6. Publish, only on the owner's go: push the commit, tag `v<V>`, push the tag;
   `gh release create v<V> --verify-tag --title "Wubble <V>" --notes-file ... dist/wubble-<V>-* dist/latest.json*`; then
   upload `latest.json` and its `.minisig` to `updates` as both `stable.json` and `preview.json` (with `.minisig`,
   `--clobber`): from then on 0.6.x installs on either channel offer it.
7. The site: `VERSION` in `site/assets/js/site.js`, then `npx wrangler deploy` in `site/` (the owner's login).

### 0.6.6's updater in a dry run

0.6.6's updater trusts only its compiled-in key and HTTPS GitHub, so the dry run builds it from the tag with a throwaway
key: `git worktree add .local/wt/v066 v0.6.6`; there, set `update/key.rs` `PUBLIC_KEY` to the throwaway public key,
`update.rs` `MANIFEST_BASE` to `http://127.0.0.1:<port>/updates/` and `updater/net.rs` `Net::PRODUCTION`'s `https_only`
to false; add a scratch crate whose `src/updater{.rs,/}` link to `crates/wubble/src/updater{.rs,/}` and whose
`main` (a binary named `wubble`) runs `updater::on_launch()`, `Updater::production`, `Event::Opened{enabled:true,..}`
and the events until it settles (`cargo.sh build --release`). Install it as a 0.6.6 bundle (its `release.json`) with
the throwaway-keyed `install.sh --version 0.6.6`, serve the folder with `python3 -m http.server <port> --bind 127.0.0.1`,
and run `~/.local/bin/wubble`: it should reach "wubble <V> is ready: restart to update" with `current -> versions/<V>`.
A throwaway key: `minisign -G` (or 0.6.6's `wubble-release keygen --password-env`, the same format).
