// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The one popover of TOP (owner, 2026-12-09: "resize the popovers to follow the Golden ratio and a consistent layout"):
// the Spaces popup, the extensions popover and the site menu are this frame with their rows in it. The frame is the
// touch kit's Menu panel (xuckless/the-wallpaper-project, pixl-playroom, d0dada2, src/wubble/pages/touch.tsx Menu: thick
// glass, its rows, one highlight; its CSS in ../pages/touch.css, which the tab menu and the video menus share), on the
// φ scale (core/tokens.ts popover: 233 wide, 5 in, rows 26, at most 233 × φ high, its rows scrolling past that). One
// placement for all: centred on the button it opens from (`anchor`, in the window, which is TOP's page too), inside the
// window, popover.gap away; above it when the button is in the window's lower half (the sidebar's bottom bar), else
// below; growing out of `from` (the button's centre unless given). One life for all, the store's (a surface driven by
// ../overlay.tsx): it enters two frames in, so it is drawn small before it grows, then reports its panel (`onDone`); it
// leaves when the host says closing (`leaving`), then says so (`onDone`). A press outside it or Escape closes `surface`.
// wubble: one that hangs from a page's field (Chrome's password dropdown, ./autofill.tsx) starts at the field's left
// edge (`align: 'start'`) and is never focused (`still`: the field keeps the keys), its layer taking nothing round it.
// wubble: a sub-popup (an address's fields) is `align: 'side'`: `anchor` is the parent popover's row across the parent's
// whole width, and it opens beside that row, on the right or the left where the window ends, its first row level with it.
// Its rows land one after another (`delay(i)`, the kit's stagger).
import type { ComponentChildren, JSX, RefObject } from 'preact';
import { useEffect } from 'preact/hooks';
import { request } from '../bridge';
import { clamp } from '../core/physics';
import { popover } from '../core/tokens';
import { MENU } from '../pages/touch-kit';
import { useEntered, useGone } from './notices';

export interface Rect { x: number; y: number; width: number; height: number }

export function Popover({ surface, label, anchor, from, align = 'centre', still = false, leaving, panel, onDone, onKeyDown, onPointerLeave, children }: {
  surface: string; label: string; anchor: Rect; from?: { x: number; y: number }; align?: 'centre' | 'start' | 'side'; still?: boolean;
  leaving: boolean; panel: RefObject<HTMLDivElement>;
  onDone(): void; onKeyDown?(e: KeyboardEvent): void; onPointerLeave?(): void;
  /** the rows, each landing `delay(i)` after the panel */
  children(delay: (i: number) => JSX.CSSProperties): ComponentChildren;
}) {
  const shown = useEntered() && !leaving;
  // closed before the entrance played, no transition ever runs and transitionend never fires:
  // useGone resolves at once when nothing plays (and duplicates the transition's onDone harmlessly)
  useGone(panel, leaving, onDone);
  useEffect(() => { if (!still) panel.current?.focus(); }, []);
  const close = () => request('overlay.close', { surface });
  const at = from ?? { x: anchor.x + anchor.width / 2, y: anchor.y + anchor.height / 2 };
  const { width, gap, pad } = popover;
  const right = anchor.x + anchor.width - pad + width <= innerWidth - gap;
  const left = align === 'side' ? (right ? anchor.x + anchor.width - pad : anchor.x + pad - width)
    : clamp(align === 'start' ? anchor.x : anchor.x + anchor.width / 2 - width / 2, gap, innerWidth - width - gap);
  const above = align !== 'side' && anchor.y + anchor.height / 2 > innerHeight / 2;
  const top = align === 'side' ? Math.max(gap, anchor.y - pad) : anchor.y + anchor.height + gap, bottom = innerHeight - anchor.y + gap;
  const place = align === 'side'
    ? { top, maxHeight: Math.min(popover.maxHeight, innerHeight - top - gap), transformOrigin: `${right ? 0 : width}px ${anchor.y + anchor.height / 2 - top}px` }
    : above
    ? { bottom, maxHeight: Math.min(popover.maxHeight, anchor.y - 2 * gap), transformOrigin: `${at.x - left}px calc(100% + ${at.y - anchor.y + gap}px)` }
    : { top, maxHeight: Math.min(popover.maxHeight, innerHeight - top - gap), transformOrigin: `${at.x - left}px ${at.y - top}px` };
  const delay = (i: number) => ({ transitionDelay: shown ? `${MENU.first + i * MENU.stagger}ms` : '0ms' });
  return <div class={`wb-pop-layer${still ? ' wb-pop-still' : ''}`} onPointerDown={e => { if (e.target === e.currentTarget) close(); }}>
    <div ref={panel} tabIndex={-1} role="menu" aria-label={label} class={`tp-menu wb-thick wb-pop${shown ? ' shown' : ''}`}
      style={{ left, ...place, '--m-in': `${MENU.in}ms`, '--m-out': `${MENU.out}ms`, '--m-from': MENU.from, '--m-blur': `${MENU.blur}px` }}
      onKeyDown={e => { if (e.key === 'Escape') { e.preventDefault(); close(); } else onKeyDown?.(e); }} onPointerLeave={onPointerLeave}
      onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'transform') onDone(); }}>
      {children(delay)}
    </div>
  </div>;
}
