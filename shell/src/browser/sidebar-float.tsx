// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/chrome.tsx (@source sidebar-button: the floating button; the peek of a hidden sidebar). Part of
// wubble, GPL-3.0-only.
//
// Changed: both draw over the page, so they are TOP's (../overlay.tsx), store rows (surface.rs SidebarButton,
// SidebarPeek): the store shows the button while the sidebar is hidden and lets the peek open only then (BOTTOM's
// left edge asks for it, chrome.tsx); each reports its box once in (overlay.open {panels}), where the host gives TOP
// the pointer, and says when it is out (overlay.close {done}). The button fades in on its own transition, where the
// design's follows the sidebar's closing width (that spring is BOTTOM's). The peek closes as the pointer leaves its
// card, without the design's 260 ms grace (no shell timers decide a surface).
import type { RefObject } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { SideBody, sideMenu, useWindowDrag } from './chrome';
import { Icon } from './icons';
import { act, type Store } from './model';
import { TIPS, tipOf, useGone } from './notices';

/** The floating button over the page's top left corner: the sidebar back, extended. */
export function SidebarButton({ leaving, panel, onDone }: { leaving: boolean; panel: RefObject<HTMLButtonElement>; onDone(): void }) {
  const [entered, setEntered] = useState(false);
  // two frames, so the entrance transition runs from the hidden style
  useLayoutEffect(() => {
    let r2 = 0;
    const r1 = requestAnimationFrame(() => { r2 = requestAnimationFrame(() => setEntered(true)); });
    return () => { cancelAnimationFrame(r1); cancelAnimationFrame(r2); };
  }, []);
  useGone(panel, leaving, onDone);
  return <button ref={panel} class={`wb-float wb-thick wb-glass wb-film wb-press${entered && !leaving ? ' shown' : ''}`} inert={leaving}
    aria-label="Show sidebar" {...tipOf(...TIPS.sidebar)} onClick={() => act.sidebar('extended')}
    onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'opacity') onDone(); }}>
    <Icon name="sidebar" />
  </button>;
}

/** The hidden sidebar slid in as a card at the window's left edge, at the extended width. */
export function SidebarPeek({ store, panel, onIn }: { store: Store; panel: RefObject<HTMLElement>; onIn(): void }) {
  // its glass moves the window, as BOTTOM's sidebar's
  const drag = useWindowDrag();
  return <aside {...drag} ref={panel} class="wb-side wb-side-peek wb-thick wb-glass" aria-label="Sidebar" style={{ width: `${store.state.value.width}px` }}
    onAnimationEnd={e => { if (e.target === e.currentTarget) onIn(); }}
    onPointerLeave={() => request('overlay.close', { surface: 'SidebarPeek' })} onContextMenu={sideMenu}>
    <SideBody store={store} compact={false} />
  </aside>;
}
