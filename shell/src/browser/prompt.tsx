// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A site's permission requests and the address field's badges, all of it the store's (wubble-core prompts.rs; model.ts
// State prompt, indicators). Chrome keeps deciding (its permission manager, its content settings); the host is its
// prompt in the windows wubble draws (//wubble/prompts.h).
// The prompt (TOP; Surface::Permission while the window's prompt is loud) is wubble 0.6.6's (tag v0.6.6,
// crates/wubble-ui/ui/components/permission-prompt.slint and the kit's APrompt, kit/overlay/a/a-prompt.slint, the owner's
// own): under the address field where Chromium hangs its bubble, else at the page's top left (0.6.6's placement); a
// heading "<site> wants to", Chrome's line for each request led by the settings row's lead tile and the shield, the
// "Remember for this site" check where Chrome can allow just this time, and Block (ghost) and Allow (primary) on the
// right. Not modal, and it never takes the keyboard, so no keystroke meant for the page answers it (keyjacking): only
// its buttons do, while it is open, naming the prompt they answer (AnswerPermission), and not before it has entered and
// Chrome's input protection has passed (clickjacking: ./notices.tsx useArmed). The design has no prompt.
// The badges (BOTTOM) sit at the address field's right end (0.6.6's chips: a small glyph, a count): a quiet request's
// (Chrome's quiet UI), which asks it out loud when pressed (ShowQuietPermission), and Chrome's location-bar icons, which
// open the site menu (./boosts.tsx) under them, where their rows are (KINDS).
import '../pages/touch.css';
import '../pages/list.css';
import './prompt.css';
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { box, request } from '../bridge';
import { popover, size, space } from '../core/tokens';
import { Icon } from './icons';
import { dispatch, type State } from './model';
import { closed, tipOf, type Phase, useArmed, useGone, usePresent } from './notices';
import type { Rect } from './popover';

/** A window's prompt (prompts.rs Prompting). */
export interface Prompting {
  tab: number; prompt: number; voice: 'Loud' | 'Quiet';
  text: { title: string; lines: string[]; remember: string; allow: string; block: string };
}
/** One of Chrome's location-bar icons on the shown page (prompts.rs Indicator). */
export interface Indicator { kind: string; tip: string; blocked: boolean; count: number }

/** Each icon by the host's name for it (//wubble/prompts.cc kKinds): its glyph (./icons.tsx) and the site menu's rows
 *  for it, [label, SiteAct]. A kind missing here shows the shield. */
export const KINDS: Record<string, { icon: string; acts?: [string, string][] }> = {
  Popups: { icon: 'expand', acts: [['Open the blocked pop-ups', 'OpenPopups'], ['Always allow pop-ups on this site', 'AllowPopups']] },
  Downloads: { icon: 'download', acts: [['Always allow downloads on this site', 'AllowDownloads']] },
  Camera: { icon: 'video' }, Microphone: { icon: 'mic' }, Location: { icon: 'location' },
  Cookies: { icon: 'cookie' }, Images: { icon: 'imageOff' }, JavaScript: { icon: 'script' }, MixedScript: { icon: 'shieldOff' },
  Handlers: { icon: 'link' }, Ads: { icon: 'ban' }, Midi: { icon: 'midi' }, Framebust: { icon: 'window' },
  Sensors: { icon: 'sensors' }, Clipboard: { icon: 'clipboard' }, StorageAccess: { icon: 'database' },
};
export const glyphOf = (kind: string) => KINDS[kind]?.icon ?? 'shield';

/** BOTTOM: the badges at the address field's right end. */
export function Badges({ s }: { s: State }) {
  const quiet = s.prompt?.voice === 'Quiet' ? s.prompt : null;
  if (!quiet && !s.indicators.length) return null;
  const said = quiet ? `${quiet.text.title} ${quiet.text.lines.join(', ')}` : '';
  const menu = (e: JSX.TargetedMouseEvent<HTMLButtonElement>) => s.surfaces.SiteMenu
    ? request('overlay.close', { surface: 'SiteMenu' })
    : request('overlay.open', { surface: 'SiteMenu', anchor: box(e.currentTarget).rect });
  return <span class="wb-badges">
    {quiet && <button class="wb-badge wb-press wb-badge-blocked" aria-label={said} {...tipOf(said)}
      onClick={() => dispatch({ type: 'ShowQuietPermission', window: s.window, prompt: quiet.prompt })}><Icon name="bellOff" size="sm" /></button>}
    {s.indicators.map(i => <button key={i.kind} class={`wb-badge wb-press${i.blocked ? ' wb-badge-blocked' : ''}`}
      aria-label={i.tip} {...tipOf(i.tip)} aria-haspopup="menu" onClick={menu}>
      <Icon name={glyphOf(i.kind)} size="sm" />{i.count > 0 && <span class="wb-badge-count">{i.count}</span>}
    </button>)}
  </span>;
}

/** TOP: the window's loud prompt while Surface::Permission is not closed (`phase`), under the address field's site icon
 *  (`icon`, the host's), else at the page's (`page`) top left. Leaving, it shows what it showed. */
export function PermissionPrompt({ s, phase, icon, page }: { s: State; phase: Phase; icon: Rect | null; page: Rect }) {
  const el = useRef<HTMLDivElement>(null);
  const shown = useRef<Prompting | null>(null);
  if (s.prompt?.voice === 'Loud') shown.current = s.prompt;
  const p = shown.current;
  const [remember, setRemember] = useState(false);
  // each prompt starts with the check off (0.6.6's)
  useEffect(() => setRemember(false), [p?.prompt]);
  const open = phase === 'Opening' || phase === 'Open';
  // a prompt that replaces another enters again (its own element) and is armed again
  const armed = useArmed(el, open, p?.prompt);
  usePresent('Permission', open, () => el.current ? [el.current] : [], [p?.prompt, JSON.stringify(icon), JSON.stringify(page)]);
  useGone(el, phase === 'Closing', closed('Permission'));
  if (!phase || !p) return null;
  // its left edge on the site icon's, a popover's gap under the address field (the icon is centred in it)
  const at = icon
    ? { left: icon.x - space[4], top: icon.y + (icon.height + size.row) / 2 + popover.gap }
    : { left: page.x + space[5], top: page.y + space[5] };
  const answer = (allow: boolean) => () => armed &&
    dispatch({ type: 'AnswerPermission', window: s.window, prompt: p.prompt, allow, remember: remember && !!p.text.remember });
  return <div key={p.prompt} ref={el} class={`wb-note wb-prompt wb-glass wb-thick${open ? ' shown' : ''}`} style={at} role="dialog" aria-label={p.text.title}>
    <h2 class="wb-sheet-title">{p.text.title}</h2>
    {p.text.lines.map(line => <div key={line} class="wb-prompt-line"><span class="st-lead"><Icon name="shield" /></span><span>{line}</span></div>)}
    {p.text.remember && <button role="checkbox" aria-checked={remember} class="tp-mrow wb-prompt-check" tabIndex={-1} disabled={!open}
      onClick={() => setRemember(r => !r)}>
      <span class="st-mcheck">{remember && <Icon name="check" />}</span><span class="wb-pop-name">{p.text.remember}</span>
    </button>}
    <div class="wb-sheet-btns">
      <button class="tp-btn wb-press" tabIndex={-1} disabled={!open || !armed} onClick={answer(false)}><span class="tp-btn-body ghost">{p.text.block}</span></button>
      <button class="tp-btn wb-press" tabIndex={-1} disabled={!open || !armed} onClick={answer(true)}><span class="tp-btn-body pri">{p.text.allow}</span></button>
    </div>
  </div>;
}
