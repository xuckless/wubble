// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A sidebar row dragged out of the tab list, ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-core/src/tabdrag.rs,
// crates/wubble-ui/ui/kit/chrome/drag-ghost.slint and drop-mark.slint, the owner's own; the design has reorder only).
// Inside the list the row physics own the drag (tabs.tsx); once the pointer leaves it, BOTTOM tells the store each
// frame where the pointer is and what it is over (dragOut: tabs.drag), and the store decides what that means
// (wubble-core tabdrag.rs): a rest on the Spaces switcher opens the Spaces popup, whose line under the pointer TOP finds
// (spaces-menu.tsx); a release there moves the row to that Space, on the page's left or right quarter splits it in, outside
// the window opens it in a new window. While the drag is off the list the store opens its ghost (Surface::TabDrag), which
// TOP draws here (TabDragGhost): the row's title beside the pointer, and the split's drop zone. It takes no input: it says
// it is in (overlay.open, no panels) and out (overlay.close {done: true}).
import { useEffect } from 'preact/hooks';
import { box, request } from '../bridge';
import { space } from '../core/tokens';
import type { Rect } from './popover';
import type { State, Store } from './model';
import { titleOf } from './tabs';
import './tab-drag.css';

/* tabdrag.rs, as serde writes it */
export type Side = 'Left' | 'Right';
export type Over = 'List' | 'Switcher' | { Edge: Side } | 'Window' | 'Outside';
export type OnPopup = 'Panel' | { Space: number } | 'NewSpace';
export interface Drag {
  row: number; at: { x: number; y: number }; over: Over; since: number;
  popup: 'Closed' | 'Open' | { Left: number }; on: OnPopup | null;
}

/** The share of the page's width, at each side, a drop splits into (0.6.6's EDGE_SHARE). */
export const EDGE = 0.25;

/** The window's regions a dragged row can be over, the first that holds the pointer (0.6.6's `hit`): the switcher before
 *  the sidebar it sits in; anywhere else in the window is 'Window'. */
const REGIONS: { selector: string; over(r: DOMRect, x: number): Over }[] = [
  { selector: '.wb-spaces', over: () => 'Switcher' },
  { selector: '.wb-side', over: () => 'List' },
  {
    selector: '.wb-main-in',
    over: (r, x) => x < r.left + r.width * EDGE ? { Edge: 'Left' } : x >= r.right - r.width * EDGE ? { Edge: 'Right' } : 'Window',
  },
];

function overOf(x: number, y: number): Over {
  if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight) return 'Outside';
  for (const region of REGIONS) {
    const r = document.querySelector(region.selector)?.getBoundingClientRect();
    if (r && x >= r.left && x < r.right && y >= r.top && y < r.bottom) return region.over(r, x);
  }
  return 'Window';
}

/** BOTTOM's side of a drag (tabs.tsx drives it): nothing for the store until the pointer first leaves the list, then
 *  each frame's pointer (with the switcher's box over it: where the popup opens), the release and a cancel. */
export function dragOut(store: Store) {
  let started = false, over: Over = 'List', frame = 0;
  let next: object | null = null;
  // BOTTOM owns the drag: one the store still holds from before BOTTOM (re)loaded is over
  request('tabs.drag', { input: 'Cancel' });
  const flush = () => {
    cancelAnimationFrame(frame);
    frame = 0;
    if (next) request('tabs.drag', next);
    next = null;
  };
  const end = (input: string) => {
    flush();
    started = false;
    request('tabs.drag', { input });
  };
  return {
    /** The pointer at (x, y) in the window, dragging row `row`. */
    move(row: number, x: number, y: number) {
      over = overOf(x, y);
      if (!started && over === 'List') return;
      started = true;
      const switcher = over === 'Switcher' ? document.querySelector('.wb-spaces') : null;
      next = { input: { Move: { row, at: { x, y }, over } }, ...(switcher && { anchor: box(switcher).rect }) };
      frame ||= requestAnimationFrame(flush);
    },
    /** The release: whether the store takes it (off the list, or on the Spaces popup), so the row physics leave it. */
    drop() {
      if (!started) return false;
      const taken = over !== 'List' || !!store.get().drag?.on;
      end('Drop');
      return taken;
    },
    cancel() { if (started) end('Cancel'); },
  };
}
export type DragOut = ReturnType<typeof dragOut>;

/** TOP: the ghost beside the pointer and, over a page edge that takes the row, the split's drop zone in the page's box. */
export function TabDragGhost({ s, content }: { s: State; content: Rect }) {
  const d = s.drag, phase = s.surfaces.TabDrag;
  useEffect(() => { if (phase === 'Opening') request('overlay.open', { surface: 'TabDrag', panels: [] }); }, [phase]);
  useEffect(() => { if (phase === 'Closing') request('overlay.close', { surface: 'TabDrag', done: true }); }, [phase]);
  if (!d || (phase !== 'Opening' && phase !== 'Open')) return null;
  const item = s.spaces.flatMap(sp => sp.items).find(i => i.kind === 'row' && i.tab.id === d.row);
  const edge = !d.on && typeof d.over === 'object' ? d.over.Edge : null;
  return <>
    {edge && <div class="wb-drop-zone" style={{
      left: content.x + (edge === 'Right' ? content.width * (1 - EDGE) : 0), top: content.y, width: content.width * EDGE, height: content.height,
    }} />}
    <div class="wb-drag-ghost" style={{ left: d.at.x + space[3], top: d.at.y + space[3] }}>{titleOf(item?.kind === 'row' ? item.tab : undefined)}</div>
  </>;
}
