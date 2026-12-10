// Ported from wubble 0.6.6 (tag v0.6.6): crates/wubble-ui/ui/kit/chrome/private-mark.slint (PrivateChip, PrivateTint)
// and its places in app.slint and space-switcher.slint. wubble-only: the design has no private browsing. Part of
// wubble, GPL-3.0-only.
//
// A private window's mark (the store is an incognito profile's: model.ts State.private), in two parts. The chip: the
// private Space's name as a pill in place of the Space's plain name above the list, the name's own type in the
// Space's colour (lilac, Firefox's private purple) on that colour at the Spaces indicator's .2. The tint: the
// window's ground darkened under the chrome (abyss at .35, Chrome's dark incognito frame), so a private window reads
// as one at a glance. Both inert; the chip names the window to assistive tech.
import './private.css';

export function PrivateChip({ name, accent }: { name: string; accent: string }) {
  return <span class="wb-private-chip" style={{ ['--wb-accent' as string]: accent }}
    aria-description="This window is private: nothing of it is saved">{name}</span>;
}

/** Over the window's ground and glass, under the chrome and the page. */
export function PrivateTint() {
  return <div class="wb-private-tint" aria-hidden="true" />;
}
