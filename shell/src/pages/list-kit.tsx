// The list pages' kit: wubble 0.6.6's (tag v0.6.6, crates/wubble-ui/ui/kit/pages: PageFrame, ListCard, ListGroup,
// ListEmpty, ListToolbar, ListRow with RowLead and RowAction, ListProgress, KeyedHoldButton) derived from the
// settings page's parts as 0.6.6 derived them (its fidelity notes, wubble-only section 32): the settings classes
// (settings.css .st-card, .st-row, .st-group, .st-empty, .st-search) in one centred column. HoldButton and
// ConfirmButton are the design's (xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/pages/settings.tsx, settings-hold). Part of wubble, GPL-3.0-only.
//
// A page's state is its handler's (//wubble/page.h: `page.state`, then `state` events); every change is an op the
// host runs; what only lives while you look (the search field, a folder open, a row being renamed) is the page's.
import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { request, watch } from '../bridge';
import { clamp, spring, squashOf } from '../core/physics';
import { space, spaces } from '../core/tokens';
import { Icon, faviconOf } from '../browser/icons';
import { Swap, pageVars, spr, useLoop } from './touch-kit';
import '../browser/browser.css';
import './settings.css';
import './list.css';

/** The Space of the window a page shows in, which every page's slice carries (//wubble/pages.cc PageHandler::State). */
export interface PageSpace { space?: { name: string; theme: { accent: string } } }

/** The page's slice of state from its handler, kept as the host sends it. */
export function usePage<T>(): (T & PageSpace) | undefined {
  const [state, setState] = useState<T & PageSpace>();
  useEffect(() => watch<T & PageSpace>('page.state', 'state', setState), []);
  return state;
}

/** Runs a page op; a refusal leaves the page as the host's next state draws it. */
export const run = (op: string, args: object = {}) => request(op, args).catch(() => {});

/** Addresses a row may open as a link: what the store opens from anywhere (store.cc kOpenable), never file: from a page. */
export const linkable = (url: string) => /^(https?|chrome|chrome-extension|about):/i.test(url);

/** Whether `q` (trimmed, any case) is in any of `fields`; an empty `q` matches. */
export const matches = (q: string, ...fields: string[]) => {
  const needle = q.trim().toLowerCase();
  return !needle || fields.some(f => f.toLowerCase().includes(needle));
};

/** A day header (0.6.6 DayLabel): "Today", "Yesterday", "Mon, 3 Nov 2026"; the local day of `ms`. */
export function dayOf(ms: number, now = Date.now()) {
  const day = (t: number) => new Date(t).toDateString();
  if (day(ms) === day(now)) return 'Today';
  if (day(ms) === day(now - 86_400_000)) return 'Yesterday';
  return new Date(ms).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
}

/** Local wall-clock time (0.6.6 format_local_time). */
export const timeOf = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });

/** Sizes as a file manager shows them. */
export function bytes(n: number) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) { n /= 1000; i++; }
  return `${i ? n.toFixed(n < 10 ? 1 : 0) : n} ${units[i]}`;
}

/** `items` cut into runs that share `key`, in order (the history's days). */
export function runs<T>(items: T[], key: (item: T) => string) {
  const out: { key: string; items: T[] }[] = [];
  for (const item of items) {
    const k = key(item), last = out[out.length - 1];
    if (last?.key === k) last.items.push(item); else out.push({ key: k, items: [item] });
  }
  return out;
}

/* ───────────────────────────── frame ───────────────────────────── */

/**
 * 0.6.6's PageFrame: the settings page's pinned column stacked into one, centred: the title, the search capsule
 * under it (left out when the page has no search), then the page's toolbar line and its parts.
 */
export function PageFrame({ title, search, q = '', onQ, toolbar, note, space, children }: {
  title: string; search?: string; q?: string; onQ?(q: string): void; toolbar?: ComponentChildren; note?: string; children: ComponentChildren;
  /** the window's Space: its accent is the page's */
  space?: PageSpace['space'];
}) {
  const [focused, setFocused] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => { document.title = title; }, [title]);
  return <div class="wb tp-page st-page lp-page" style={pageVars(space?.theme.accent ?? spaces[0].accent)}>
    <div class="lp-col">
      <h1 class="wb-display lp-title">{title}</h1>
      {search && onQ && <label class={`st-search wb-thin wb-film ${focused || q ? 'wb-on' : ''}`}>
        <Icon name="search" />
        <input ref={field} type="search" placeholder={search} value={q} aria-label={search} spellcheck={false}
          onInput={e => onQ(e.currentTarget.value)} onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
          onKeyDown={e => { if (e.key === 'Escape' && q) { e.preventDefault(); onQ(''); } }} />
        <button class={`st-clear wb-press ${q ? 'on' : ''}`} aria-label="Clear search" tabIndex={q ? 0 : -1} onClick={() => { onQ(''); field.current?.focus(); }}>
          <Icon name="close" />
        </button>
      </label>}
      <div class="st-count lp-toolbar"><span class="lp-toolbar-note" aria-live="polite">{note}</span>{toolbar}</div>
      {children}
    </div>
  </div>;
}

/** A ghost button of the toolbar or a row (the design's .tp-btn ghost). */
export function Button({ label, onClick, disabled, pri, href }: { label: string; onClick?(): void; disabled?: boolean; pri?: boolean; href?: string }) {
  const body = <span class={`tp-btn-body lp-btn ${pri ? 'pri' : 'ghost'}`}>{label}</span>;
  return href
    ? <a class="tp-btn wb-press" href={href}>{body}</a>
    : <button class="tp-btn wb-press" disabled={disabled} onClick={onClick}>{body}</button>;
}

export const Group = ({ text }: { text: string }) => <h3 class="st-group">{text}</h3>;

export const Card = ({ children }: { children: ComponentChildren }) => <div class="st-card lp-card">{children}</div>;

export const Empty = ({ text, children }: { text: string; children?: ComponentChildren }) =>
  <div class="st-empty"><p>{text}</p>{children}</div>;

/** A paragraph in a card at the row's padding (0.6.6 ListNote). */
export const Note = ({ text, error }: { text: string; error?: boolean }) => <p class={`st-row-note lp-note ${error ? 'lp-error' : ''}`}>{text}</p>;

/* ───────────────────────────── rows ───────────────────────────── */

/**
 * 0.6.6's ListRow: the settings row led by a tile (.st-lead) round the favicon or an icon, title over note, its
 * controls at its end. With `href` the lead and text are a link (a click goes there in this tab, a middle click opens
 * a new one, as Chrome's own lists); `onOpen` makes them a button instead. Actions show on the row's hover.
 */
export function Row({ lead, title, note, href, onOpen, progress, indent = 0, children }: {
  lead: ComponentChildren; title: string; note?: ComponentChildren; href?: string; onOpen?(): void; progress?: number;
  indent?: number; children?: ComponentChildren;
}) {
  const body = <>
    <span class="st-lead">{lead}</span>
    <span class="st-row-text">
      <span class="st-row-title lp-ellipsis">{title}</span>
      {note && <span class="st-row-note lp-ellipsis">{note}</span>}
      {progress !== undefined && <Progress value={progress} />}
    </span>
  </>;
  const open = href && linkable(href) ? <a class="lp-open" href={href}>{body}</a>
    : onOpen ? <button class="lp-open" onClick={onOpen}>{body}</button>
    : <span class="lp-open lp-still">{body}</span>;
  return <div class={`st-row lp-row ${href || onOpen ? 'tap' : ''}`} style={indent ? { paddingLeft: space[5] + indent * space[6] } : undefined}>
    {open}
    {children && <span class="st-row-ctl">{children}</span>}
  </div>;
}

/** A row's icon action (0.6.6 RowAction): shown on the row's hover or keyboard focus; `danger` is coral. */
export const RowAction = ({ icon, label, onClick, danger, always }: { icon: string; label: string; onClick(): void; danger?: boolean; always?: boolean }) =>
  <button class={`wb-ib lp-act ${danger ? 'lp-danger' : ''} ${always ? 'lp-always' : ''}`} aria-label={label} title={label} onClick={onClick}>
    <Icon name={icon} />
  </button>;

/** A row's lead: the page's favicon from Chrome's favicon store, else the icon. */
export function Lead({ url, icon = 'globe', tint }: { url?: string; icon?: string; tint?: string }) {
  const [broken, setBroken] = useState(false);
  return url && !broken
    ? <img class="lp-fav" src={faviconOf(url, 16)} width={16} height={16} alt="" onError={() => setBroken(true)} />
    : <Icon name={icon} style={tint ? { color: tint } : undefined} />;
}

/** 0.6.6's ListProgress: the slider's rail and accent fill, thin; below 0 the size is unknown (a third full, faint). */
export const Progress = ({ value }: { value: number }) =>
  <span class="lp-rail" aria-hidden="true"><span class={`lp-fill ${value < 0 ? 'lp-unknown' : ''}`} style={{ width: `${(value < 0 ? 1 : clamp(value, 0, 1)) * 100}%` }} /></span>;

/* ───────────────────────────── confirming buttons ───────────────────────────── */

// @source settings-hold
/**
 * Hold to confirm. The coral fills the button from the left in real time while held (1.1 s, linear,
 * so the hold is honest), and the button stretches as it fills (+6%, volume kept). Let go early and the
 * fill drains on a spring while the stretch rubber-bands back with one overshoot. Full: it strikes
 * (a small extra stretch), the label crossfades to the result and the button pulses once.
 * The label is two layers, the dark one masked to the fill, so the colour changes exactly at the edge.
 * wubble: `compact`, a row's size (0.6.6 KeyedHoldButton compact).
 */
const HOLD = { ms: 1100, grow: 0.06, hold: [700, 40] as const, drain: [260, 32] as const, release: [520, 16] as const, strike: 1.4, doneMs: 2400 };
export function HoldButton({ label, doneLabel, onDone, disabled, compact }: { label: string; doneLabel: string; onDone(): void; disabled?: boolean; compact?: boolean }) {
  const [done, setDone] = useState(false);
  const [pulse, setPulse] = useState(0);
  const btn = useRef<HTMLButtonElement>(null), fill = useRef<HTMLSpanElement>(null), top = useRef<HTMLSpanElement>(null);
  const s = useRef({ p: spring(0), k: spring(1), held: false, done: false, t: 0 }).current;
  const paint = () => {
    const p = clamp(s.p.x, 0, 1), clip = `inset(0 ${((1 - p) * 100).toFixed(2)}% 0 0 round 12px)`;
    if (fill.current) fill.current.style.clipPath = clip;
    if (top.current) top.current.style.clipPath = clip;
    if (btn.current) btn.current.style.transform = `scale(${s.k.x.toFixed(4)},${squashOf(s.k.x).toFixed(4)})`;
  };
  const kick = useLoop(dt => {
    let m = false;
    if (s.held && !s.done) {
      s.p.x = Math.min(1, s.p.x + (dt * 1000) / HOLD.ms); s.p.v = 0; m = true;
      spr(s.k, 1 + HOLD.grow * s.p.x, HOLD.hold, dt);
      if (s.p.x >= 1) {
        s.done = true; s.held = false; s.k.v += HOLD.strike;
        setDone(true); setPulse(n => n + 1); onDone();
        clearTimeout(s.t);
        s.t = window.setTimeout(() => { s.done = false; setDone(false); kick(); }, HOLD.doneMs);
      }
    } else {
      m = spr(s.p, s.done ? 1 : 0, HOLD.drain, dt) || m;
      m = spr(s.k, 1, HOLD.release, dt) || m;
    }
    paint();
    return m;
  });
  useEffect(() => () => clearTimeout(s.t), []);
  const start = () => { if (disabled || s.done) return; s.held = true; kick(); };
  const end = () => { if (!s.held) return; s.held = false; kick(); };
  const text = <Swap k={done ? 'd' : 'i'}>{done ? <span class="st-hold-done"><Icon name="check" />{doneLabel}</span> : label}</Swap>;
  return <button ref={btn} class={`st-hold ${compact ? 'lp-compact' : ''} ${done ? 'done' : ''}`} disabled={disabled}
    onPointerDown={e => { if (e.button !== 0) return; e.currentTarget.setPointerCapture(e.pointerId); start(); }}
    onPointerUp={end} onPointerCancel={end} onLostPointerCapture={end}
    onKeyDown={e => { if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) { e.preventDefault(); e.stopPropagation(); start(); } }}
    onKeyUp={e => { if (e.key === ' ' || e.key === 'Enter') { e.stopPropagation(); end(); } }}>
    {pulse > 0 && <span key={pulse} class="tp-pulse" aria-hidden="true" />}
    <span class="st-hold-fill" ref={fill} aria-hidden="true" />
    <span class="st-hold-lab">{text}</span>
    <span class="st-hold-lab st-hold-top" ref={top} aria-hidden="true">{text}</span>
  </button>;
}

/**
 * The design's ConfirmButton, a row's size (0.6.6 KeyedConfirmButton): the label crossfades to the result and the
 * button pulses once. `run` says how it went; a refusal goes back to the label.
 */
export function ConfirmButton({ idle, done, run: act }: { idle: string; done: string; run(): Promise<boolean> }) {
  const [st, setSt] = useState<'idle' | 'busy' | 'done'>('idle');
  const [pulse, setPulse] = useState(0);
  const t = useRef(0);
  useEffect(() => () => clearTimeout(t.current), []);
  const click = () => {
    if (st !== 'idle') return;
    setSt('busy');
    act().then(ok => {
      if (!ok) { setSt('idle'); return; }
      setSt('done'); setPulse(n => n + 1);
      t.current = window.setTimeout(() => setSt('idle'), 2600);
    });
  };
  return <button class="tp-btn wb-press" onClick={click} aria-live="polite">
    <span class="tp-btn-body ghost lp-btn lp-confirm">
      {pulse > 0 && <span key={pulse} class="tp-pulse" aria-hidden="true" />}
      <Swap k={st === 'done' ? 'd' : 'i'}>{st === 'done' ? <span class="st-ok"><Icon name="check" />{done}</span> : idle}</Swap>
    </span>
  </button>;
}
