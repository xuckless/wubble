// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Find in page, in TOP: ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-ui/ui/components/find-bar.slint and
// kit/overlay/a/a-capsule-bar.slint, the owner's own; the design has no find bar). A capsule at the page's top right, as
// Chromium places its find bar: the search capsule's thin glass and ring (the film while the field has the focus or
// holds a query), the field with a search icon, the count ("n of m", in the number role, swapped across as it changes,
// coral while a query finds nothing), then previous, next and close. It grows from its top right corner as the popovers
// do. Its keys are Chromium's (find_bar_view.cc) and Firefox's (findbar.js): Enter steps to the next match, Shift+Enter
// to the previous, Escape closes. Whether it shows is the store's (Surface::Find, `Tools::finds`); the host searches
// (FindTabHelper) and the page's counts come back through the store. It is mounted while the store has it, and says
// it is in (overlay.open) and out (overlay.close {done: true}) like the other docks.
import type { RefObject } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { request } from '../bridge';
import { Swap } from '../pages/touch-kit';
import { chrome, size } from '../core/tokens';
import { Icon } from './icons';
import { dispatch, type State } from './model';
import { tipOf, useEntered, useGone } from './notices';
import type { Rect } from './popover';
import './find-bar.css';

/** find.rs Finding, as serde writes it. */
export interface Finding { tab: number; query: string; count: number; active: number; done: boolean; asked: number }

/** The capsule's width and its place: the page's corner, `chrome.inset` in. */
const WIDTH = size.panel;

/** "n of m" (0.6.6's counter): empty before a query. */
export const counter = (f: Finding) => (f.query ? `${f.active} of ${f.count}` : '');
/** The search is over and found nothing. */
export const none = (f: Finding) => !!f.query && f.done && f.count === 0;

export function FindBar({ s, find, content, leaving, panel, onDone }: {
  s: State; find: Finding; content: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const shown = useEntered() && !leaving;
  useGone(panel, leaving, onDone);
  const input = useRef<HTMLInputElement>(null);
  const [focused, setFocused] = useState(false);
  const to = (action: object) => dispatch({ ...action, window: s.window });
  // asked for (Ctrl+F): the field takes the keys with its text selected; the host holds typed keys until it says so
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
    request('overlay.focused');
  }, [find.asked]);
  const step = (forward: boolean) => to({ type: 'FindStep', forward });
  const text = counter(find), empty = none(find);
  const width = Math.min(WIDTH, content.width - 2 * chrome.inset);
  return <div ref={panel} class={`wb-find-dock${shown ? ' shown' : ''}`}
    style={{ left: content.x + content.width - width - chrome.inset, top: content.y + chrome.inset, width }}
    onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'transform') onDone(); }}>
    <div class={`wb-find wb-thick wb-film${focused || find.query ? ' wb-on' : ''}`} role="search" aria-label="Find in page" onClick={() => input.current?.focus()}>
      <span class="wb-find-icon"><Icon name="search" /></span>
      <input ref={input} type="text" defaultValue={find.query} placeholder="Find in page" aria-label="Find in page" spellcheck={false}
        onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
        onInput={e => to({ type: 'FindQuery', query: e.currentTarget.value })}
        onKeyDown={e => {
          if (e.key === 'Enter') { e.preventDefault(); step(!e.shiftKey); }
          else if (e.key === 'Escape') { e.preventDefault(); to({ type: 'FindClose' }); }
        }} />
      <span class={`wb-find-count wb-num${empty ? ' none' : ''}`} aria-live="polite"><Swap k={text} dir="x">{text || ' '}</Swap></span>
      <button class="wb-ib wb-press wb-find-prev" aria-label="Previous match" {...tipOf('Previous match')} onClick={() => step(false)}><Icon name="chevron" /></button>
      <button class="wb-ib wb-press" aria-label="Next match" {...tipOf('Next match')} onClick={() => step(true)}><Icon name="chevron" /></button>
      <button class="wb-ib wb-press" aria-label="Close find" {...tipOf('Close find')} onClick={() => to({ type: 'FindClose' })}><Icon name="close" /></button>
    </div>
  </div>;
}
