// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/pages/start.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: the page is a tab of its own (chrome://wubble-start, which Chrome's new tab page is in hosted profiles;
// //wubble/pages.h), so what the design reads from its store comes from the page's handler: the Space of the window it
// shows in and the store's appearance (`page.state`, then `state` events). The shortcuts are Chrome's most visited sites
// (`start.sites`, favicons from Chrome's store), links in this tab, where the design has its snapshot sites. The search
// field hands over to the window's command bar in this tab (`start.command`): a click opens it out of the field, typing
// opens it with what was typed, and keys typed until the bar has the focus follow (the design's gap, through the
// host). Over this page the bar's field is the search field itself (the store's startbar.rs Placement::InPage, 0.6.6's
// rule): the page reports the field's box (`start.capsule`) as it lays out, and while the bar is in it (`bar`) the field
// keeps its glass and hides its face, TOP's field lying on it. The bubble rests (core/idle.ts) unless breathe is on; the tab's visibility pauses it (core/physics.ts Loop).
// Left out, by decision (docs/decisions.md, "Start page voice and code buttons left out"): the voice bus (the design's
// microphone glow: no grant path, no shared bus across pages) and the show-code button (the design's Source panel).
/** wubble://start: the living bubble on its own liquid, a search field and shortcuts to real sites. */
import { signal } from '@preact/signals';
import { useEffect, useRef } from 'preact/hooks';
import { on, request, watch } from '../bridge';
import { mountLiving, type Living } from '../core/living';
import { appearance } from '../core/physics';
import { spaces } from '../core/tokens';
import { address, type Appearance, type Theme } from '../browser/model';
import { Icon, faviconOf } from '../browser/icons';
import './start.css';

/** The page's slice of the store (//wubble/pages.cc StartState). */
interface StartState { space?: { name: string; theme: Theme }; appearance?: Appearance; bar?: boolean }
interface Site { url: string; title: string }

const state = signal<StartState>({});
const sites = signal<Site[]>([]);
watch<StartState>('page.state', 'state', next => { state.value = next; Object.assign(appearance, next.appearance); });
on<Site[]>('sites', list => { sites.value = list; });
request('start.sites');

export function StartPage() {
  const stage = useRef<HTMLDivElement>(null);
  const live = useRef<Living | null>(null);
  const st = state.value;
  const dye = st.space?.theme.dye ?? spaces[0].dye;

  useEffect(() => {
    try {
      live.current = mountLiving(stage.current!, { size: 0.1, at: { x: 0.5, y: 0.4 }, ambient: false, palette: [...dye], breathe: () => appearance.breathe });
    } catch { /* no WebGL2: the page still works without the bubble */ }
    return () => live.current?.dispose();
  }, []);
  // the liquid takes the Space's colours, strength and grain
  useEffect(() => { live.current?.setPalette([...dye]); }, [dye.join()]);
  const { strength = 1, grain = 0 } = st.space?.theme ?? {};
  useEffect(() => { live.current?.setTint(strength, grain); }, [strength, grain]);
  // breathing starts (or stops) at once
  useEffect(() => { live.current?.wake(); }, [st.appearance?.breathe]);

  // just start typing: the command bar opens out of the search field with what you typed
  const field = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // what this page handed to the bar since it last had the focus: keys typed before the bar takes it follow
    let handed = '';
    const blur = () => { handed = ''; };
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.key.length !== 1 || e.ctrlKey || e.metaKey || e.altKey || t.closest?.('input, textarea, [contenteditable]')) return;
      if (!handed && e.key === ' ') return;
      const r = field.current?.getBoundingClientRect();
      if (!r) return;
      e.preventDefault();
      handed += e.key;
      request('start.command', { q: handed, from: { x: r.left + r.width / 2, y: r.top + r.height / 2 } });
    };
    addEventListener('keydown', key);
    addEventListener('blur', blur);
    return () => { removeEventListener('keydown', key); removeEventListener('blur', blur); };
  }, []);

  // the field's box as laid out (the entrance's and a press's transforms left out), to the store whenever it moves: the
  // page laid out or resized, shown again (it may be in another window now)
  const front = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let sent = '';
    const report = () => {
      const el = field.current;
      if (!el || document.hidden) { sent = ''; return; }
      let x = 0, y = 0;
      for (let e: HTMLElement | null = el; e; e = e.offsetParent as HTMLElement | null) { x += e.offsetLeft; y += e.offsetTop; }
      const box = { x, y, w: el.offsetWidth, h: el.offsetHeight };
      if (JSON.stringify(box) === sent) return;
      sent = JSON.stringify(box);
      request('start.capsule', box).catch(() => { sent = ''; });
    };
    const ro = new ResizeObserver(report);
    ro.observe(front.current!);
    addEventListener('resize', report);
    document.addEventListener('visibilitychange', report);
    return () => { ro.disconnect(); removeEventListener('resize', report); document.removeEventListener('visibilitychange', report); };
  }, []);

  const from = (e: Event) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; };

  return <div class="wb-start" style={{ '--wb-start-accent': st.space?.theme.accent ?? spaces[0].accent }}>
    <div class="wb-start-stage" ref={stage} />
    <div class="wb-start-front" ref={front}>
      <h1 class="wb-display">Where to next?</h1>
      <button ref={field} class={`wb-start-search wb-thin wb-glass wb-film wb-press${st.bar ? ' wb-on wb-start-search-held' : ''}`} onClick={e => request('start.command', { q: '', from: from(e) })}>
        <Icon name="search" />
        <span>Search or type an address</span>
        <kbd class="wb-num">Ctrl L</kbd>
      </button>
      {sites.value.length > 0 && <nav class="wb-start-sites" aria-label="Shortcuts">
        {sites.value.map((s, i) => <a key={s.url} href={s.url} class="wb-start-site wb-press" style={{ animationDelay: `${120 + i * 30}ms` }}>
          <span class="wb-start-site-icon wb-thin wb-glass wb-film"><img src={faviconOf(s.url, 22)} width={22} height={22} alt="" /></span>
          <span class="wb-start-site-name">{s.title || address(s.url).host}</span>
        </a>)}
      </nav>}
    </div>
  </div>;
}
