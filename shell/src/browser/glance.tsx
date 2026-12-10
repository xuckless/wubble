// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The peek in TOP: a link opened as a peek (Shift+click, as Zen's glance) shows over the page in a card, with the
// controls of Zen's glance (src/zen/glance/zen-glance.inc.xhtml and zen-glance.css, MPL-2.0: close, expand into a tab,
// split beside the page) in a column beside it, and a scrim over the rest (a click closes it, as Escape does: the
// host's). The design has no link peek (its browser/peek.tsx is the tab hover card); the card and buttons are drawn
// with its kit (browser.css "peek"). The card is only a box here: the host shows the peeked page in it (its native
// page lies over TOP), so its shadow and the buttons are what TOP draws.
import { useEffect, useRef } from 'preact/hooks';
import { box, request } from '../bridge';
import { glass } from '../core/tokens';
import { act, type Store } from './model';
import { Icon } from './icons';
import { tipOf } from './notices';

/** Zen's glance buttons, top to bottom: [label, icon, what it does]. */
const BUTTONS: [string, string, (store: Store) => unknown][] = [
  ['Close', 'close', () => request('overlay.close', { surface: 'Peek' })],
  ['Open as a tab', 'open', store => act.expandPeek(store.get(), false)],
  ['Open beside this page', 'split', store => act.expandPeek(store.get(), true)],
];

/** `leaving`: the host is closing the peek; `onState`: the host's reply to a report (the overlay's state). */
export function Glance<T>({ store, leaving, onState }: { store: Store; leaving: boolean; onState(state: T): void }) {
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (leaving || !card.current) return;
    // the card's box, now and whenever it changes: the host puts the page there
    const report = () => { if (card.current) request<T>('overlay.open', { surface: 'Peek', panels: [{ ...box(card.current), blur: glass.thick.blur }] }).then(onState); };
    const ro = new ResizeObserver(report);
    ro.observe(card.current);
    report();
    return () => ro.disconnect();
  }, [leaving]);
  return <div class="wb-glance">
    <div class={`wb-scrim${leaving ? ' wb-scrim-out' : ''}`} onClick={BUTTONS[0][2].bind(null, store)}
      onAnimationEnd={e => { if (leaving && e.target === e.currentTarget) request('overlay.close', { surface: 'Peek', done: true }); }} />
    <div ref={card} class={`wb-glance-card${leaving ? ' wb-glance-out' : ''}`} aria-hidden="true" />
    <div class="wb-glance-side" role="toolbar" aria-label="Peek">
      {BUTTONS.map(([label, icon, run]) => <button key={label} class="wb-ib wb-glance-b wb-press" data-squeeze="" aria-label={label} {...tipOf(label)}
        disabled={leaving} onClick={() => run(store)}><Icon name={icon} /></button>)}
    </div>
  </div>;
}
