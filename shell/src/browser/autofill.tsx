// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Password autofill in TOP, as wubble 0.6.6 drew it (tag v0.6.6, crates/wubble-ui/ui/components/autofill-menu.slint,
// kit/overlay/a/a-menu-list.slint and a-prompt.slint, the owner's own; the design has none): the dropdown of saved
// logins under the focused field, the key chip at the page's top left while the site has saved logins, and the offer
// to save or update a login in the chip's place. Chrome's password manager keeps the logins, fills them and decides
// when each shows (//wubble/autofill.h); the store holds what shows (wubble-core autofill.rs, Session::autofill) and
// decides its surfaces (Autofill, PasswordChip, PasswordPrompt). Here every gesture is AutofillUse: the pointer on a
// row lights it (Chrome previews it in the form), a click fills it, the chip asks Chrome for the dropdown, the prompt's
// buttons answer Chrome. None of them ever takes the focus or a key: the page's field keeps the keys (Chrome hands its
// popup the arrows, Enter, Tab and Escape, and the store lights and fills), and the host turns a press on them into a
// click here (`overlay.press`, ../overlay.tsx), so no keystroke meant for the page answers them.
//   The dropdown is the one popover (./popover.tsx) hanging from the field's left edge, its rows the touch menu's with
//   the one gliding highlight, lit from the store's `selected`; a rule is the menu's rule.
//   Addresses, cards and past entries use the same dropdown (Chrome's plain popups): a row with fields (an address) opens them
//   in a second popover beside it (align 'side'), by the pointer or Right, as Chrome's own sub-popup; Left or Escape closes it.
//   The chip is the hidden sidebar's floating button (./sidebar-float.tsx) with 0.6.6's key, lit while the dropdown
//   shows, beside that button when it shows too; as it comes in and under the pointer the address bar's border beam
//   laps it (./layer.ts lapBeam), drawn by its own small glass scene over the page.
//   The prompt is 0.6.6's: the title, the username, then Never (coral), Not now and Save or Update; an update has no
//   Never (Chrome's has none). It pops in as the agent sheet does.
// Each says it is in with its box (overlay.open), where the host gives TOP the pointer, and out (overlay.close {done}).
import type { JSX } from 'preact';
import { useEffect, useRef } from 'preact/hooks';
import { box, request } from '../bridge';
import { Scene, type GlassSurface } from '../core/gl/scene';
import { Loop } from '../core/physics';
import { popover, radius, size, space } from '../core/tokens';
import { Icon } from './icons';
import { lapBeam } from './layer';
import { current, dispatch, type Rect4, type State } from './model';
import { closed, tipOf, type Phase, useArmed, useEntered, useGone } from './notices';
import { Popover, type Rect } from './popover';
import './autofill.css';

/** autofill.rs Row, Dropdown, Prompt and Autofill, as serde writes them. */
export interface AutofillRow { label: string; detail: string; icon: string; kind: 'Choice' | 'Group' | 'Inert' | 'Separator'; sub: boolean }
export interface Dropdown { popup: number; field: Rect4; rows: AutofillRow[]; selected: number | null; open_sub: number | null }
export interface PasswordOffer { prompt: number; title: string; username: string; update: boolean }
export interface Autofill { dropdown: Dropdown | null; sub: Dropdown | null; in_sub: boolean; prompt: PasswordOffer | null }

/** autofill.rs Gesture, as serde writes it. */
type Gesture = { Point: number | null } | { Pick: number } | { PointSub: number | null } | { PickSub: number }
  | { Answer: 'Save' | 'Never' | 'NotNow' } | 'Chip';
const use = (gesture: Gesture) => dispatch({ type: 'AutofillUse', gesture });
const present = (surface: string, el: Element | null) => el && request('overlay.open', { surface, panels: [box(el)] });
/** px of the chip's glass scene round it, for the beam's glow */
const GLOW = space[4];

/** What a surface shows while it leaves: the store forgets it as it closes. */
function useKept<T>(now: T | null, phase: Phase) {
  const kept = useRef(now);
  if (now) kept.current = now;
  else if (!phase) kept.current = null;
  return kept.current;
}

/** Where the chip and the prompt sit: the page's top left, beside the hidden sidebar's button while it shows. */
function cornerOf(s: State, page: Rect) {
  return { left: page.x + space[3] + (s.surfaces.SidebarButton ? size.row + space[4] : 0), top: page.y + space[3] };
}

/** The rows of one popup, the one gliding highlight lit from the store's `selected`; a rule is the menu's rule. `open`: the
 *  row whose sub-popup shows (it stays lit while the pointer is in it). `side`: the pointer and clicks are the sub-popup's. */
function Rows({ d, delay, side, open }: { d: Dropdown; delay(i: number): JSX.CSSProperties; side?: boolean; open?: number | null }) {
  // the first light appears in place, the next glides
  const lastLit = useRef<number | null>(null);
  const lit = d.selected ?? open ?? null, jump = lastLit.current === null;
  lastLit.current = lit;
  // a rule is the menu's rule high (browser.css .wb-mrule), every other row a popover row
  const top = d.rows.slice(0, lit ?? 0).reduce((y, row) => y + (row.kind === 'Separator' ? space[4] : popover.row), 0);
  const point = (i: number | null) => use(side ? { PointSub: i } : { Point: i });
  const body = (row: AutofillRow) => <>
    <span class="st-mcheck">{row.icon && <Icon name={row.icon} />}</span>
    <span class="wb-pop-name">{row.label}</span>
    {row.detail && <span class="tp-mrow-sub">{row.detail}</span>}
    {row.sub && <Icon name="chevronRight" size="sm" class="tp-mrow-sub" />}
  </>;
  return <div class="wb-pop-list" onPointerLeave={side ? () => point(null) : undefined}>
    <span class={`tp-menu-hl${lit !== null ? ' on' : ''}${jump ? ' jump' : ''}`} aria-hidden="true" style={{ transform: `translateY(${top}px)` }} />
    {d.rows.map((row, i) => row.kind === 'Separator' ? <div key={i} class="wb-mrule" aria-hidden="true" style={delay(i)} />
      : row.kind === 'Inert' ? <div key={i} class="tp-mrow wb-af-inert" style={delay(i)}>{body(row)}</div>
      : <button key={i} data-i={i} role="menuitem" class="tp-mrow" tabIndex={-1} aria-current={i === lit} aria-haspopup={row.sub || undefined}
        aria-expanded={row.sub ? open === i : undefined} style={delay(i)}
        onPointerEnter={() => point(i)} onClick={() => use(side ? { PickSub: i } : { Pick: i })}>{body(row)}</button>)}
  </div>;
}

/** Chrome's dropdown under its field (saved logins, addresses, cards, past entries), and beside a row with one the
 *  sub-popup of that row's fields (autofill.rs Autofill::sub). */
export function PasswordDropdown({ s }: { s: State }) {
  const phase = s.surfaces.Autofill as Phase;
  const d = useKept(s.autofill.dropdown, phase);
  const sub = s.autofill.sub;
  const panel = useRef<HTMLDivElement>(null), subPanel = useRef<HTMLDivElement>(null);
  const shown = (el: HTMLDivElement | null) => el ? [box(el)] : [];
  const report = () => request('overlay.open', { surface: 'Autofill', panels: [...shown(panel.current), ...shown(subPanel.current)] });
  // its rows change while it shows (Chrome's new suggestions), and a sub-popup comes and goes: its boxes again
  useEffect(() => {
    if (phase !== 'Open' || !panel.current) return;
    const ro = new ResizeObserver(report);
    ro.observe(panel.current);
    if (subPanel.current) ro.observe(subPanel.current);
    return () => ro.disconnect();
  }, [phase, sub?.popup]);
  if (!phase || !d) return null;
  const leaving = phase === 'Closing';
  // the sub-popup hangs from its row: that row across the dropdown's width
  const row = d.open_sub !== null && panel.current?.querySelector(`[data-i="${d.open_sub}"]`);
  const at = row && panel.current ? { x: panel.current.getBoundingClientRect().x, width: panel.current.getBoundingClientRect().width,
    y: row.getBoundingClientRect().y, height: row.getBoundingClientRect().height } : null;
  return <>
    <Popover surface="Autofill" label="Autofill" align="start" still leaving={leaving} panel={panel}
      anchor={{ x: d.field.x, y: d.field.y, width: d.field.w, height: d.field.h }}
      onDone={() => leaving ? closed('Autofill')() : report()} onPointerLeave={() => use({ Point: null })}>
      {delay => <Rows d={d} delay={delay} open={d.open_sub} />}
    </Popover>
    {sub && at && !leaving && <Popover surface="Autofill" label="Autofill fields" align="side" still leaving={false} panel={subPanel}
      anchor={at} onDone={report}>
      {delay => <Rows d={sub} delay={delay} side />}
    </Popover>}
  </>;
}

/** The key chip: the site has saved logins; a click shows them under the page's login field. Mounted per showing. */
export function PasswordChip({ s, page }: { s: State; page: Rect }) {
  const phase = s.surfaces.PasswordChip as Phase;
  const leaving = phase === 'Closing';
  const entered = useEntered();
  const el = useRef<HTMLButtonElement>(null), canvas = useRef<HTMLCanvasElement>(null);
  const glow = useRef<{ surface: GlassSurface; wake(): void } | null>(null), stop = useRef<() => void>();
  useGone(el, leaving, closed('PasswordChip'));
  // the beam's own scene: effects only (material 0), over the page, drawn while the beam runs
  useEffect(() => {
    let scene: Scene;
    try { scene = new Scene(canvas.current!, { overlay: true }); } catch { return; }
    const surface: GlassSurface = { x: GLOW, y: GLOW, w: size.row, h: size.row, r: radius.md, tier: 0, film: 0, shadow: 0, material: 0 };
    scene.glass.push(surface);
    scene.resize(size.row + 2 * GLOW, size.row + 2 * GLOW);
    const loop = new Loop(dt => { scene.frame(dt); return !!surface.beam; });
    glow.current = { surface, wake: loop.kick };
    return () => { stop.current?.(); loop.stop(); scene.dispose(); glow.current = null; };
  }, []);
  const lap = () => {
    stop.current?.();
    stop.current = glow.current ? lapBeam(glow.current.surface, glow.current.wake) : undefined;
  };
  const hint = tipOf('Passwords');
  const { left, top } = cornerOf(s, page);
  useEffect(() => { if (phase === 'Open') present('PasswordChip', el.current); }, [left, top]);
  const lit = s.surfaces.Autofill === 'Opening' || s.surfaces.Autofill === 'Open';
  return <>
    <canvas ref={canvas} class="wb-af-glow" aria-hidden="true"
      style={{ left: left - GLOW, top: top - GLOW, width: size.row + 2 * GLOW, height: size.row + 2 * GLOW }} />
    <button ref={el} class={`wb-float wb-thick wb-glass wb-film wb-press${entered && !leaving ? ' shown' : ''}${lit ? ' wb-on' : ''}`}
      style={{ left, top }} inert={leaving} aria-label="Passwords" {...hint} onPointerEnter={e => { hint.onPointerEnter?.(e); lap(); }} onClick={() => use('Chip')}
      onTransitionEnd={e => {
        if (e.target !== e.currentTarget || e.propertyName !== 'opacity') return;
        if (leaving) closed('PasswordChip')();
        else { present('PasswordChip', el.current); lap(); }
      }}>
      <Icon name="key" />
    </button>
  </>;
}

/** Chrome's offer to save or update the login just used, in the chip's place. */
export function PasswordPrompt({ s, page }: { s: State; page: Rect }) {
  const phase = s.surfaces.PasswordPrompt as Phase;
  const p = useKept(s.autofill.prompt, phase);
  const el = useRef<HTMLDivElement>(null);
  const { left, top } = cornerOf(s, page);
  useGone(el, phase === 'Closing', closed('PasswordPrompt'));
  useEffect(() => { if (phase === 'Open') present('PasswordPrompt', el.current); }, [left, top]);
  // against clickjacking, as the permission prompt (./prompt.tsx): armed once its entrance and ARM_MS have passed
  const armed = useArmed(el, phase === 'Open', p?.prompt);
  if (!phase || !p) return null;
  const leaving = phase === 'Closing';
  const answer = (a: 'Save' | 'Never' | 'NotNow') => () => armed && use({ Answer: a });
  return <div ref={el} role="dialog" aria-labelledby="wb-af-title" class={`wb-af-prompt wb-thick wb-glass${leaving ? ' wb-af-prompt-out' : ''}`}
    style={{ left, top, '--tp-accent': current(s).sp.accent }}
    onAnimationEnd={e => { if (e.target === e.currentTarget && !leaving) present('PasswordPrompt', el.current); }}>
    <h2 id="wb-af-title" class="wb-sheet-title">{p.title}</h2>
    {p.username && <p class="wb-sheet-msg">{p.username}</p>}
    <div class="wb-sheet-btns">
      {!p.update && <button class="tp-btn wb-press" disabled={leaving || !armed} onClick={answer('Never')}><span class="tp-btn-body ghost danger">Never</span></button>}
      <button class="tp-btn wb-press" disabled={leaving || !armed} onClick={answer('NotNow')}><span class="tp-btn-body ghost">Not now</span></button>
      <button class="tp-btn wb-press" disabled={leaving || !armed} onClick={answer('Save')}><span class="tp-btn-body pri">{p.update ? 'Update' : 'Save'}</span></button>
    </div>
  </div>;
}
