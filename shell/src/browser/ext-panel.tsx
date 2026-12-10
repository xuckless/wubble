// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// An extension's side panel, a pane of the split: Chrome opens it (the action's click, sidePanel.open(), the
// extension's shortcut), the store holds the row (extpanel.rs, State.panel, with its width) and chrome.tsx lays it out as
// the split's last pane (id PANEL), so its seam is the split's own: dragged, nudged and sprung as any, the pages
// narrowing as it opens and widening as it goes. This draws the card, the extension's icon and name with a close button
// over a body that is a hole: the host puts the extension's page in that box (layout.content {panel}). The look is the
// shell's cards (φ scale, lucide icons).
//
// The same pane shows the docked DevTools of the page the window shows (devtools.rs, before the extension's panel): its
// header has DevTools' name, an undock button (Chrome's own DevTools window) and the close button, and the host puts
// DevTools in its body (layout.content {devtools}). As 0.6.6's dock, its seam is the pane's, with its own width.
import type { Ref } from 'preact';
import { size } from '../core/tokens';
import { actions } from './extensions';
import { Icon } from './icons';
import type { Pane } from './model';
import { tipOf } from './notices';

/** The panel's id among the split's panes (rows have ids from 1). */
export const PANEL = -2;

/** The widest share of the web view a panel takes, so a narrow window keeps its pages. */
const MOST = 0.6;

/** The split's seam stops with the panel's last: `pages` are the pages' own (fractions of the pages' width, none for
 *  one page), `width` the panel's px in a web view `W` wide. The panel's seam rests at the share left to the pages. */
export function panelStops(pages: number[], width: number, W: number) {
  const f = W > 0 ? 1 - Math.min(width / W, MOST) : 0.7;
  return [...pages.map(s => s * f), f];
}

/** The reverse, for the stops the split reports in a web view `W` wide: the pages' stops, and the panel's px (null:
 *  the split has no panel). */
export function panelSplit(stops: number[], W: number, hasPanel: boolean) {
  if (!hasPanel) return { stops, width: null };
  const f = stops[stops.length - 1];
  return { stops: stops.slice(0, -1).map(s => s / f), width: Math.round((1 - f) * W) };
}

/** What the pane shows, by kind: its header's icon (an extension's own, else `icon`), whether it can undock, and the
 *  key its body's box goes to the host under (layout.content). */
export const PANES: Record<Pane['kind'], { icon: string; undock: boolean; box: 'panel' | 'devtools' }> = {
  extension: { icon: 'puzzle', undock: false, box: 'panel' },
  devtools: { icon: 'code', undock: true, box: 'devtools' },
};

export function ExtPanel({ panel, card, body, onClose, onUndock }: {
  panel: Pane; card: Ref<HTMLElement>; body: Ref<HTMLDivElement>; onClose(): void; onUndock(): void;
}) {
  const kind = PANES[panel.kind];
  const icon = actions.value.find(a => a.id === panel.id)?.icon;
  return <section class="wb-extpanel" ref={card} aria-label={panel.name}>
    <header class="wb-extpanel-head">
      <span class="wb-ext wb-ext-icon">{icon ? <img src={icon} width={size.icon} height={size.icon} alt="" /> : <Icon name={kind.icon} />}</span>
      <span class="wb-extpanel-name">{panel.name}</span>
      {kind.undock && <button class="wb-ib wb-press" aria-label={`Undock ${panel.name}`} {...tipOf('Undock into a window')} onClick={onUndock}><Icon name="open" /></button>}
      <button class="wb-ib wb-press" aria-label={`Close ${panel.name}`} {...tipOf('Close')} onClick={onClose}><Icon name="close" /></button>
    </header>
    <div class="wb-extpanel-body" ref={body} />
  </section>;
}
