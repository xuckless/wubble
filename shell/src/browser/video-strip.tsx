// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The video controls in TOP, over a page's main video: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/video-controls.slint, the owner's own). A compact strip in the video's top right
// corner, never across the bottom, where pages keep their own controls: play or pause, the scrubber, the speed (its
// menu of the store's speeds under the strip's right end), loop, picture in picture, mute, collapse (the strip tucks
// into a tab at the page's right edge; only a click on the tab opens it again) and close (until the next page; a
// secondary click hides the controls on the site). Left out with what they need: the frame screenshot, the media
// downloader's save and quality, and SponsorBlock's marks (their own roadmap items).
// Whether and how long they show is the store's (video.rs, Surface::VideoStrip, driven by ../overlay.tsx): this file
// reports where the pointer is (VideoPointer: on the controls, or gone) and the controls used (VideoCommand); the host
// gives TOP the pointer over the panels it reports alone, and the page under keeps the rest.
import type { RefObject } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { space as gaps } from '../core/tokens';
import { Icon } from './icons';
import type { Rect } from './spaces-menu';

/** video.rs VideoCmd as serde writes it. */
type Cmd = 'PlayPause' | 'Speeds' | 'Loop' | 'Mute' | 'Pip' | 'Collapse' | 'Expand' | 'Dismiss' | 'HideSite' | { Rate: number } | { Seek: number };
/** The host's view of the controls (WubbleHostView::StripVideo): the video's box and its page's in the window, the
 *  video (video.rs VideoState; `duration` null for a live stream), the Ui and the speeds offered. */
export interface StripVideo {
  tab: number;
  box: Rect & { page: Rect };
  video: { time: number; duration: number | null; paused: boolean; rate: number; looped: boolean; muted: boolean };
  ui: { Strip: { speeds: boolean } } | 'Tab' | 'Dismissed';
  rates: number[];
  /** SponsorBlock's segments on the seek bar (boosting.rs MarkRow), while its setting is on */
  marks: { from: number; to: number; colour: string }[];
}

/** The collapsed strip's tab, and the strip's height (.wb-ib, 30, in 4 of padding). */
const TAB = 22, STRIP = 38;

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
  const right = innerWidth - (box.x + box.width) + gaps[2];
  const top = box.y + gaps[2];
  const done = (e: TransitionEvent) => { if (e.target === e.currentTarget && e.propertyName === 'opacity') onDone(); };
  const pointer = { onPointerEnter: () => over(true), onPointerLeave: () => over(false) };

  if (v.ui === 'Tab') {
    return <button ref={tab} class={`wb-vtab${shown ? ' shown' : ''}`} aria-label="Show the video controls" {...pointer}
      style={{ left: box.page.x + box.page.width - TAB, top, width: TAB }} onClick={() => cmd('Expand')} onTransitionEnd={done}>
      <Icon name="back" size={14} />
    </button>;
  }
  const menu = typeof v.ui === 'object' && v.ui.Strip.speeds;
  const btn = (label: string, icon: string, c: Cmd, on = false) =>
    <button class={`wb-ib wb-press${on ? ' wb-ib-on' : ''}`} aria-label={label} title={label} aria-pressed={on || undefined} onClick={() => cmd(c)}><Icon name={icon} size={16} /></button>;
  return <>
    <div ref={strip} class={`wb-vstrip${shown ? ' shown' : ''}`} role="toolbar" aria-label="Video" {...pointer}
      style={{ right, top, maxWidth: Math.max(0, box.width - 2 * gaps[2]) }} onTransitionEnd={done}>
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
      {btn(video.muted ? 'Unmute' : 'Mute', video.muted ? 'muted' : 'speaker', 'Mute', video.muted)}
      {btn('Collapse', 'chevronRight', 'Collapse')}
      <button class="wb-ib wb-press" aria-label="Close" title="Close (secondary click: hide on this site)" onClick={() => cmd('Dismiss')}
        onContextMenu={e => { e.preventDefault(); cmd('HideSite'); }}><Icon name="close" size={16} /></button>
    </div>
    {menu && <div ref={speeds} role="menu" aria-label="Speed" class="tp-menu wb-thick wb-vspeeds shown" {...pointer}
      style={{ right, top: top + STRIP + gaps[1], maxHeight: Math.max(0, box.page.y + box.page.height - top - STRIP - gaps[1] - gaps[2]) }}>
      {rates.map(r => <button key={r} role="menuitemradio" aria-checked={r === nearest} class="tp-mrow" onClick={() => cmd({ Rate: r })}>
        <span class="st-mcheck">{r === nearest && <Icon name="check" size={15} />}</span><span class="wb-num">{r}×</span>
      </button>)}
    </div>}
  </>;
}
