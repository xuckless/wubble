// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The shell's notices, drawn in TOP: the tab peek beside a hovered sidebar row, the tooltip of a hovered icon button,
// the status bubble of a hovered link and the toast. Each is a store surface (wubble-core notices.rs, surface.rs layer
// Notice): its phase says whether it shows (opening, open) or fades out (closing), and the store's `notices` row says
// what it shows, its key with it, kept while it fades. Nothing here decides when one shows: BOTTOM reports where the
// pointer is (`hoverOn`), the host the hovered link, and the store's hover machines do the rest. Once shown a notice
// says so (overlay.open {surface, panels}: a toast with a button takes the pointer over its panel), and once its exit
// has played, that it is gone (overlay.close {surface, done}).
//
// The tab peek is the design's (xuckless/the-wallpaper-project, pixl-playroom, src/wubble/browser/peek.tsx TabPeek and
// browser.css .wb-peek, the owner's own): one card that travels from row to row on the follow spring, stretching, its
// contents swapping; its intent and warm times are the store's (hovercard.rs TAB_PEEK). Changed: the page's picture is
// Chrome's thumbnail of the row's tab (the host's: notices.h PeekThumb, PreviewWant), its address model.ts `address`;
// a page with none shows the design's empty picture (a wubble page's glyph, else the globe).
// The tooltip, toast and status bubble are wubble 0.6.6's (tag v0.6.6, crates/wubble-ui/ui/components/{tooltip,toast,
// status-bubble}.slint and their kit bodies, the owner's own; the design has none of them): the motion is the design's
// touch tooltip (pages/touch.css .tp-tip), the timing the store's (TOOLTIP, STATUS_BUBBLE, notices.rs TOAST_TIMES).
import type { RefObject } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { box, request } from '../bridge';
import { K, Loop, Stretch, clamp, spring, squashOf, step } from '../core/physics';
import { size, space } from '../core/tokens';
import { Favicon, Icon } from './icons';
import { address, dispatch, type Rect4, type State, type Tab } from './model';
import { titleOf } from './tabs';
import '../pages/touch.css';
import './notices.css';

const cls = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(' ');

/** The sidebar's icon buttons with a tooltip: what it says and the shortcut Chrome runs it on. A button's index here is
 *  its key in the store (notices.rs Hovered::Button). A new button is a row. */
export const TIPS = [
  { label: 'Toggle sidebar', keys: 'Ctrl+S' },
  { label: 'Back', keys: 'Alt+Left' },
  { label: 'Forward', keys: 'Alt+Right' },
  { label: 'Reload', keys: 'Ctrl+R' },
  { label: 'Search or type an address', keys: 'Ctrl+L' },
  { label: 'Settings', keys: '' },
  { label: 'Stop loading', keys: 'Esc' },
  { label: 'Downloads', keys: 'Ctrl+J' },
  { label: 'Developer tools', keys: 'F12' },
] as const;
export type Tip = number;

const rectOf = (el: Element): Rect4 => { const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; };

/** BOTTOM: where the pointer is among the things with a notice: a row (its box out to the sidebar's edge, where the
 *  peek hangs), an icon button (its box), or none. */
export const hoverOn = {
  row: (row: number, el: Element) => {
    const r = rectOf(el), side = el.closest('.wb-side')?.getBoundingClientRect();
    return dispatch({ type: 'Hover', on: { Row: { row, at: { ...r, w: (side?.right ?? r.x + r.w) - r.x } } } });
  },
  button: (tip: Tip, el: Element) => dispatch({ type: 'Hover', on: { Button: { tip, at: rectOf(el) } } }),
  none: () => dispatch({ type: 'Hover', on: null }),
  /** a press, a drag, a menu, a scroll: no peek, no tooltip */
  dismiss: () => dispatch({ type: 'DismissHover' }),
};

/** An icon button's tooltip, by its row of TIPS: the handlers that report the pointer on it. */
export const tipOf = (tip: Tip) => ({
  onPointerEnter: (e: PointerEvent) => { if (e.pointerType !== 'touch') hoverOn.button(tip, e.currentTarget as Element); },
  onPointerLeave: () => hoverOn.none(),
  onPointerDown: () => hoverOn.dismiss(),
});

/** In after two frames, so a panel is drawn before it moves in (the design's usePresence). */
export function useEntered() {
  const [entered, setEntered] = useState(false);
  useLayoutEffect(() => {
    let r2 = 0;
    const r1 = requestAnimationFrame(() => { r2 = requestAnimationFrame(() => setEntered(true)); });
    return () => { cancelAnimationFrame(r1); cancelAnimationFrame(r2); };
  }, []);
  return entered;
}

/** Once `closing`, waits for the exit `el` (and what is in it) plays, then runs `gone`: at once when nothing plays. */
export function useGone(el: RefObject<Element>, closing: boolean, gone: () => void) {
  useEffect(() => {
    if (!closing) return;
    let live = true;
    // the exit starts with the class this render set: its animations exist from the next frame
    const raf = requestAnimationFrame(() => {
      const playing = el.current?.getAnimations({ subtree: true }) ?? [];
      Promise.allSettled(playing.map(a => a.finished)).then(() => { if (live) gone(); });
    });
    return () => { live = false; cancelAnimationFrame(raf); };
  }, [closing]);
}

/** Says the surface shows, with its panels (none: it takes no pointer), once it renders open: panels once their
 *  entrance has played (it starts them smaller and lower than they stay), and again whenever one's size changes after
 *  (a window resize rewraps a toast's message). */
export function usePresent(surface: string, on: boolean, panels: () => Element[], deps: unknown[] = []) {
  useEffect(() => {
    if (!on) return;
    let live = true;
    const send = () => { if (live) request('overlay.open', { surface, panels: panels().map(p => box(p)) }); };
    const resized = new ResizeObserver(send);
    const watch = () => { send(); panels().forEach(p => resized.observe(p)); };
    const entrance = panels().flatMap(p => p.getAnimations({ subtree: true }).map(a => a.finished));
    if (entrance.length) Promise.allSettled(entrance).then(() => { if (live) watch(); });
    else watch();
    return () => { live = false; resized.disconnect(); };
  }, [on, ...deps]);
}
export const closed = (surface: string) => () => request('overlay.close', { surface, done: true });

/** Chrome's input protection (views' InputEventActivationProtector: a double-click's interval), ms. */
export const ARM_MS = 500;
/** Against clickjacking: a question's buttons take no click until `el`'s entrance has played and ARM_MS have passed,
 *  each counted from when it shows (`on`) and again whenever it asks something new (`ask`). */
export function useArmed(el: RefObject<Element>, on: boolean, ask: unknown) {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    setArmed(false);
    if (!on) return;
    let live = true, timer = 0;
    // the entrance starts with the render that showed it: its animations exist from the next frame
    const raf = requestAnimationFrame(() => {
      const entrance = (el.current?.getAnimations({ subtree: true }) ?? []).map(a => a.finished);
      const protect = new Promise(r => { timer = window.setTimeout(r, ARM_MS); });
      Promise.allSettled([...entrance, protect]).then(() => { if (live) setArmed(true); });
    });
    return () => { live = false; cancelAnimationFrame(raf); clearTimeout(timer); };
  }, [on, ask]);
  return armed;
}

export type Phase = 'Opening' | 'Open' | 'Closing' | undefined;

// @source tab-peek
export const PEEK = {
  gap: space[5],  // px between the sidebar's edge and the card
  stretch: 0.135, // at most 13.5% longer along its travel (a card is heavier than an indicator)
} as const;

/** The row `id` wherever it is in the window's Spaces. */
const rowOf = (s: State, id: number): Tab | undefined => {
  for (const sp of s.spaces) {
    const found = [...sp.items.flatMap(i => i.kind === 'row' ? [i.tab] : []), ...sp.essentials].find(t => t.id === id);
    if (found) return found;
  }
};

/** The tab peek: title, address and the top of the page (for a row not on screen) on thick glass beside the row. */
export function TabPeek({ s, phase, thumb }: { s: State; phase: Phase; thumb: { row: number; src: string } }) {
  const card = useRef<HTMLDivElement>(null);
  const n = s.notices?.card.of;
  const y = useRef(spring(0)), st = useRef(new Stretch());
  const want = useRef({ x: 0, y: 0 }), fresh = useRef(true);
  const loop = useRef<Loop>();
  if (!loop.current) loop.current = new Loop(dt => {
    let m = step(y.current, want.current.y, K.follow[0], 22, dt);
    m = st.current.update(y.current.x, dt, PEEK.stretch) || m;
    const sx = st.current.x;
    if (card.current) {
      card.current.style.transform = `translate3d(${want.current.x.toFixed(1)}px, ${y.current.x.toFixed(2)}px, 0) translateY(-50%) scale(${squashOf(sx).toFixed(4)}, ${sx.toFixed(4)})`;
    }
    return m;
  });
  useEffect(() => () => loop.current!.stop(), []);
  const sp = s.spaces[s.space];
  const tab = n && rowOf(s, n.key);
  const withThumb = !!n && n.key !== sp.active;
  const shown = phase === 'Opening' || phase === 'Open';
  useLayoutEffect(() => {
    if (!n || !shown) return;
    const h = card.current?.offsetHeight ?? 0, edge = space[5];
    want.current = { x: n.at.x + n.at.w + PEEK.gap, y: clamp(n.at.y + n.at.h / 2, h / 2 + edge, innerHeight - h / 2 - edge) };
    if (fresh.current) { y.current.x = want.current.y; y.current.v = 0; fresh.current = false; }
    loop.current!.kick();
  }, [n?.key, n?.at.y, shown]);
  usePresent('TabCard', phase === 'Opening', () => []);
  useGone(card, phase === 'Closing', () => { fresh.current = true; closed('TabCard')(); });
  if (!phase || !n || !tab) return null;
  const { host, path } = address(tab.url);
  const src = thumb.row === n.key ? thumb.src : '';
  return <div class="wb-peek-pos" ref={card} aria-hidden="true">
    <div class={cls('wb-peek wb-thick wb-glass', phase === 'Closing' && 'wb-peek-out')}>
      {withThumb && <div key={`t${n.key}`} class="wb-peek-thumb wb-in" style={src ? { backgroundImage: `url(${src})` } : undefined}>
        {/* no picture yet (a page never loaded): the design's empty picture, the page's glyph in mist, not its favicon */}
        {!src && <Favicon tab={{ url: tab.url, favicon: '' }} size={size.row} />}
      </div>}
      <div key={n.key} class="wb-peek-text wb-in">
        <span class="wb-peek-title wb-round"><Favicon tab={tab} size="sm" />{titleOf(tab)}</span>
        <span class="wb-peek-addr">{host}{path}</span>
      </div>
    </div>
  </div>;
}

/** The window's one tooltip, hanging centred under its button (it flips above without room below) and staying 3 px
 *  inside the window. The first one appears in place; while warm the next glides and resizes. */
export function Tooltip({ s, phase }: { s: State; phase: Phase }) {
  const GAP = space[4], EDGE = space[2], HEIGHT = size.control, PAD = space[4];
  const n = s.notices?.tip.of;
  const tip = n ? TIPS[n.key] : undefined;
  const el = useRef<HTMLSpanElement>(null), meas = useRef<HTMLSpanElement>(null);
  const [w, setW] = useState(0);
  // the first of a run appears in place; the next glides from the last
  const was = useRef<Phase>(undefined);
  const jump = !was.current || was.current === 'Closing';
  useEffect(() => { was.current = phase; }, [phase]);
  // measured once the tooltip is drawn: a label the store already holds while it is closed has no span to measure
  useLayoutEffect(() => { if (meas.current) setW(meas.current.offsetWidth + 2 * PAD); }, [tip?.label, !phase]);
  usePresent('Tooltip', phase === 'Opening', () => []);
  useGone(el, phase === 'Closing', closed('Tooltip'));
  if (!phase || !n || !tip) return null;
  const x = n.at.x + n.at.w / 2, bottom = n.at.y + n.at.h;
  const left = Math.max(EDGE, Math.min(x - w / 2, innerWidth - w - EDGE));
  const below = bottom + GAP;
  const at = below + HEIGHT + EDGE <= innerHeight ? below : Math.max(EDGE, n.at.y - GAP - HEIGHT);
  return <div class={cls('wb-note wb-tip-pos', jump && 'jump')} aria-hidden="true"
    style={{ transform: `translate(${left}px, ${at}px)`, width: w || undefined }}>
    <span ref={el} class={cls('wb-tip', phase !== 'Closing' && 'shown')}>
      <span key={tip.label} class="wb-in">{tip.label}</span>
      {tip.keys && <span class="wb-tip-keys">{tip.keys}</span>}
    </span>
    <span class="wb-tip-meas" ref={meas}>{tip.label}{tip.keys ? ` ${tip.keys}` : ''}</span>
  </div>;
}

/** A brief notice, centred on the page (`page`: its box), or the window. With a button it takes the pointer over itself;
 *  a sticky one has a close button too. 0.6.6's toast (a-toast.slint): the message, then its text buttons and the close
 *  glyph in a group of their own, which goes under the message, at the end, when both do not fit on one line. */
export function Toast({ s, phase, page }: { s: State; phase: Phase; page?: { x: number; y: number; width: number; height: number } | null }) {
  const el = useRef<HTMLDivElement>(null);
  const t = s.notices?.toast.of;
  const shown = phase === 'Opening' || phase === 'Open';
  // measured again when the page it centres on moves (the page's box may come after the toast)
  usePresent('Toast', phase === 'Opening' || phase === 'Open', () => t?.button && el.current ? [el.current] : [],
    [t?.id, page?.x, page?.y, page?.width, page?.height]);
  useGone(el, phase === 'Closing', closed('Toast'));
  if (!phase || !t) return null;
  const answer = (acted: boolean, alt = false) => () => dispatch({ type: 'ToastAnswered', toast: t.id, acted, alt });
  return <div ref={el} class={cls('wb-note wb-toast wb-glass wb-thick', shown && 'shown', t.button && 'wb-toast-act')} role="status"
    style={page && page.width > 0 ? { left: page.x + page.width / 2, bottom: `calc(100vh - ${page.y + page.height}px + var(--wb-s-7))`,
      ['--wb-toast-room' as string]: `${page.width}px` } : undefined}>
    <span key={t.id} class="wb-toast-text wb-in">{t.text}</span>
    {t.button && <span class="wb-toast-acts">
      <button class="tp-btn wb-press" disabled={!shown} onClick={answer(true)}><span class="tp-btn-body ghost">{t.button.label}</span></button>
      {t.alt && <button class="tp-btn wb-press" disabled={!shown} onClick={answer(false, true)}><span class="tp-btn-body ghost">{t.alt.label}</span></button>}
      {t.sticky && <button class="wb-ib wb-press" aria-label="Close" disabled={!shown} onClick={answer(false)}><Icon name="close" /></button>}
    </span>}
  </div>;
}

/** The hovered link's address at its page's bottom-left (Chromium's status bubble): the host in ink, the rest in haze.
 *  It takes the page's bottom-right while the pointer is by its corner (`mirrored`, the host's). */
export function StatusBubble({ s, phase, page, mirrored }: { s: State; phase: Phase; page: { x: number; y: number; width: number; height: number } | null; mirrored: boolean }) {
  const el = useRef<HTMLDivElement>(null);
  const link = s.notices?.status.of;
  usePresent('StatusBubble', phase === 'Opening', () => []);
  useGone(el, phase === 'Closing', closed('StatusBubble'));
  if (!phase || !link || !page) return null;
  return <div class="wb-status-page" style={{ left: page.x, top: page.y, width: page.width, height: page.height }}>
    <div ref={el} class={cls('wb-note wb-status wb-glass wb-thick', phase !== 'Closing' && 'shown', mirrored && 'mirrored')} aria-hidden="true">
      <span class="wb-status-host">{link.host}</span><span class="wb-status-rest">{link.rest}</span>
    </div>
  </div>;
}
