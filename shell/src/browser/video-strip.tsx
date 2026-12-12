// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The video controls in TOP, over a page's main video: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/video-controls.slint, the owner's own). A compact strip in the video's top right
// corner, never across the bottom, where pages keep their own controls: play or pause, the scrubber, the speed (its
// menu of the store's speeds under the strip's right end), loop, picture in picture, mute, collapse (the strip tucks
// into a tab at the page's right edge; only a click on the tab opens it again) and close (until the next page; a
// secondary click hides the controls on the site), and the media downloader's save (its progress on the button; a press
// saves or opens its menu, as media/downloader.rs decides) and quality (its menu of every quality and subtitle, and the
// page's downloads, in the slot under the strip the speeds use: one menu at a time). The frame button is a
// screenshot of the video's box (shot.rs ShotRequest::Rect; where it goes is the screenshot setting).
// Whether and how long they show is the store's (video.rs, Surface::VideoStrip, driven by ../overlay.tsx): this file
// reports where the pointer is (VideoPointer: on the controls, or gone) and the controls used (VideoCommand); the host
// gives TOP the pointer over the panels it reports alone, and the page under keeps the rest.
import type { RefObject } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { size, space as gaps } from '../core/tokens';
import { Icon } from './icons';
import type { Rect } from './popover';
import { tipOf, useGone } from './notices';

/** video.rs VideoCmd as serde writes it. */
type Cmd = 'PlayPause' | 'Speeds' | 'SaveMenu' | 'Loop' | 'Mute' | 'Pip' | 'Frame' | 'Collapse' | 'Expand' | 'Dismiss' | 'HideSite' | { Rate: number } | { Seek: number };
/** The host's view of the controls (WubbleHostView::StripVideo): the video's box and its page's in the window, the
 *  video (video.rs VideoState; `duration` null for a live stream), the Ui and the speeds offered. */
export interface StripVideo {
  tab: number;
  box: Rect & { page: Rect };
  video: { time: number; duration: number | null; paused: boolean; rate: number; looped: boolean; muted: boolean };
  ui: { Strip: { menu: 'Speeds' | 'Save' | null } } | 'Tab' | 'Dismissed';
  rates: number[];
  /** SponsorBlock's segments on the seek bar (boosting.rs MarkRow), while its setting is on */
  marks: { from: number; to: number; colour: string }[];
  /** media/downloader.rs TabView; null while the downloader is off */
  save: SaveView | null;
}
/** media/downloader.rs TabView, Row and JobRow as serde writes them. */
type SaveRow = { kind: 'Info' | 'Settings'; label: string } | { kind: 'Separator' }
  | { kind: 'Save'; label: string; item: number; choice: number } | { kind: 'Subtitle'; label: string; item: number; index: number };
type JobCmd = 'Pause' | 'Resume' | 'Cancel' | 'Retry' | 'Reveal';
interface SaveView {
  save: 'Absent' | 'Offered' | 'Saved' | 'Failed' | { Saving: number | null };
  label: string;
  rows: SaveRow[];
  jobs: { job: number; file: string; status: string; cmds: JobCmd[] }[];
}
const JOB_CMDS: Record<JobCmd, { label: string; icon: string }> = {
  Pause: { label: 'Pause', icon: 'pause' }, Resume: { label: 'Resume', icon: 'play' }, Cancel: { label: 'Cancel', icon: 'close' },
  Retry: { label: 'Try again', icon: 'reload' }, Reveal: { label: 'Show in folder', icon: 'folderOpen' },
};

/** The collapsed strip's tab, and the strip's height (.wb-ib, 26, in 3 of padding). */
const TAB = size.controlSm, STRIP = size.control + 2 * gaps[2];

const dispatch = (action: object) => request('store.dispatch', { action });

export function VideoStrip({ v, leaving, strip, tab, speeds, onDone }: {
  v: StripVideo; leaving: boolean; strip: RefObject<HTMLDivElement>; tab: RefObject<HTMLButtonElement>; speeds: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const [entered, setEntered] = useState(false);
  useLayoutEffect(() => {
    let r2 = 0;
    const r1 = requestAnimationFrame(() => { r2 = requestAnimationFrame(() => setEntered(true)); });
    return () => { cancelAnimationFrame(r1); cancelAnimationFrame(r2); };
  }, []);
  const shown = entered && !leaving;
  useGone(v.ui === 'Tab' ? tab : strip, leaving, onDone);
  const { box, video, rates } = v;
  const cmd = (c: Cmd) => dispatch({ type: 'VideoCommand', tab: v.tab, cmd: c, over: 'Strip' });
  const over = (on: boolean) => dispatch({ type: 'VideoPointer', tab: v.tab, over: on ? 'Strip' : 'Away' });
  const live = video.duration === null || !(video.duration > 0);
  const progress = live ? 0 : Math.min(1, video.time / video.duration!);
  const nearest = rates.reduce((a, b) => Math.abs(b - video.rate) < Math.abs(a - video.rate) ? b : a, 1);
  const seek = (e: PointerEvent, bar: HTMLElement) => {
    const r = bar.getBoundingClientRect();
    cmd({ Seek: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) });
  };
  const right = innerWidth - (box.x + box.width) + gaps[4];
  const top = box.y + gaps[4];
  // the strip's menus hang below it and grow to fit their rows, capped only by the window (a menu, not a list)
  const menuAt = { right, top: top + STRIP + gaps[2], maxHeight: Math.max(0, innerHeight - top - STRIP - gaps[2] - gaps[4]) };
  const done = (e: TransitionEvent) => { if (e.target === e.currentTarget && e.propertyName === 'opacity') onDone(); };
  const pointer = { onPointerEnter: () => over(true), onPointerLeave: () => over(false) };

  if (v.ui === 'Tab') {
    return <button ref={tab} class={`wb-vtab${shown ? ' shown' : ''}`} aria-label="Show the video controls" {...pointer}
      style={{ left: box.page.x + box.page.width - TAB, top, width: TAB }} onClick={() => cmd('Expand')} onTransitionEnd={done}>
      <Icon name="back" />
    </button>;
  }
  const open = typeof v.ui === 'object' ? v.ui.Strip.menu : null;
  const menu = open === 'Speeds';
  const save = v.save;
  const saving = save && typeof save.save === 'object' ? save.save.Saving : null;
  const media = (a: object) => dispatch({ ...a, tab: v.tab });
  const btn = (label: string, icon: string, c: Cmd, on = false) =>
    <button class={`wb-ib wb-press${on ? ' wb-ib-on' : ''}`} aria-label={label} {...tipOf(label)} aria-pressed={on || undefined} onClick={() => cmd(c)}><Icon name={icon} /></button>;
  return <>
    <div ref={strip} class={`wb-vstrip${shown ? ' shown' : ''}`} role="toolbar" aria-label="Video" {...pointer}
      style={{ right, top, maxWidth: Math.max(0, box.width - 2 * gaps[4]) }} onTransitionEnd={done}>
      {btn(video.paused ? 'Play' : 'Pause', video.paused ? 'play' : 'pause', 'PlayPause')}
      <div class={`wb-vbar${live ? ' live' : ''}`} role="slider" aria-label="Seek" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress * 100)}
        onPointerDown={e => { if (live) return; e.currentTarget.setPointerCapture(e.pointerId); seek(e, e.currentTarget); }}
        onPointerMove={e => { if (e.currentTarget.hasPointerCapture(e.pointerId)) seek(e, e.currentTarget); }}>
        <span style={{ width: `${progress * 100}%` }} />
        {!live && video.duration && v.marks.map((m, i) => <i key={i} class="wb-vmark" aria-hidden="true"
          style={{ left: `${m.from / video.duration! * 100}%`, width: `${(m.to - m.from) / video.duration! * 100}%`, background: m.colour }} />)}
      </div>
      <button class={`wb-vrate wb-press${menu ? ' wb-ib-on' : ''}`} aria-label="Speed" aria-expanded={menu} onClick={() => cmd('Speeds')}>
        <span class="wb-num">{nearest}×</span>
      </button>
      {btn('Loop', 'loop', 'Loop', video.looped)}
      {btn('Picture in picture', 'pip', 'Pip')}
      {btn('Save this frame', 'camera', 'Frame')}
      {btn(video.muted ? 'Unmute' : 'Mute', video.muted ? 'muted' : 'speaker', 'Mute', video.muted)}
      {save && <button class={`wb-ib wb-press wb-vsave${open === 'Save' ? ' wb-ib-on' : ''}`} aria-label={save.label} {...tipOf(save.label)}
        onClick={() => media({ type: 'MediaPress' })}>
        <Icon name={save.save === 'Saved' ? 'check' : 'download'} />
        {saving !== null && <span class="wb-vsave-bar" style={{ width: `${(saving ?? 0) * 100}%` }} />}
      </button>}
      {save && save.rows.some(r => r.kind === 'Save') && btn('Quality and subtitles', 'settings', 'SaveMenu', open === 'Save')}
      {btn('Collapse', 'chevronRight', 'Collapse')}
      <button class="wb-ib wb-press" aria-label="Close" {...tipOf('Close (secondary click: hide on this site)')} onClick={() => cmd('Dismiss')}
        onContextMenu={e => { e.preventDefault(); cmd('HideSite'); }}><Icon name="close" /></button>
    </div>
    {menu && <div ref={speeds} role="menu" aria-label="Speed" class="tp-menu wb-thick wb-vspeeds shown" {...pointer} style={menuAt}>
      {rates.map(r => <button key={r} role="menuitemradio" aria-checked={r === nearest} class="tp-mrow" onClick={() => cmd({ Rate: r })}>
        <span class="st-mcheck">{r === nearest && <Icon name="check" />}</span><span class="wb-num">{r}×</span>
      </button>)}
    </div>}
    {open === 'Save' && save && <div ref={speeds} role="menu" aria-label="Save" class="tp-menu wb-thick wb-vspeeds wb-vsave-menu shown" {...pointer} style={menuAt}>
      {save.rows.map((r, i) => {
        switch (r.kind) {
          case 'Separator': return <div key={i} class="wb-mrule" aria-hidden="true" />;
          case 'Info': return <div key={i} class="tp-mrow wb-vsave-info">{r.label}</div>;
          case 'Settings': return <button key={i} role="menuitem" class="tp-mrow"
            onClick={() => request('tab.navigate', { url: 'chrome://wubble-settings/#downloads', mode: 'NewTab' })}>{r.label}</button>;
          case 'Save': return <button key={i} role="menuitem" class="tp-mrow" onClick={() => media({ type: 'MediaSave', item: r.item, choice: r.choice })}>{r.label}</button>;
          case 'Subtitle': return <button key={i} role="menuitem" class="tp-mrow" onClick={() => media({ type: 'MediaSaveSubtitle', item: r.item, index: r.index })}>{r.label}</button>;
        }
      })}
      {save.jobs.length > 0 && <div class="wb-mrule" aria-hidden="true" />}
      {save.jobs.map(j => <div key={j.job} class="tp-mrow wb-vsave-job">
        <span class="wb-vsave-file" {...tipOf(j.file)}>{j.file}<small>{j.status}</small></span>
        {j.cmds.map(c => <button key={c} class="wb-ib wb-press" aria-label={JOB_CMDS[c].label} {...tipOf(JOB_CMDS[c].label)}
          onClick={() => dispatch({ type: 'MediaCommand', job: j.job, cmd: c })}><Icon name={JOB_CMDS[c].icon} /></button>)}
      </div>)}
    </div>}
  </>;
}
