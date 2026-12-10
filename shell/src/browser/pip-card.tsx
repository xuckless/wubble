// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The picture-in-picture card at the sidebar's foot, over the bottom bar: while one of this window's tabs has its video
// in Chrome's picture-in-picture window, its icon and title (a click goes back to the tab), play or pause, and close
// (the video goes back into its page), as Arc's mini player. Chrome's window keeps its own controls: it cannot be
// skinned cleanly (VideoOverlayWindowViews draws them itself), so wubble's look is here instead. Ported from wubble
// 0.6.6 (tag v0.6.6, crates/wubble-ui/ui/components/pip-card.slint "Playing in picture-in-picture", "Back to tab", and
// pip-controls.slint's play and close), the owner's own. What is in picture in picture and whether it plays are
// Chrome's (the host's `tabs` event: model.ts PipTab); the commands are Chrome's media session's (media.pip).
import { request } from '../bridge';
import { Favicon, Icon } from './icons';
import { act, type State } from './model';
import { tipOf } from './notices';

export function PipCard({ s, rail }: { s: State; rail: boolean }) {
  const p = s.pip;
  if (!p) return null;
  const command = (c: 'play' | 'pause' | 'close') => request('media.pip', { tab: p.tab, command: c }).catch(() => {});
  const back = () => { if (p.row !== null) act.pick(s, p.row); };
  return <div class={`wb-pip${rail ? ' wb-pip-rail' : ''}`} role="group" aria-label="Picture in picture">
    <button class="wb-pip-title" {...tipOf('Back to tab')} onClick={back}>
      <Favicon tab={{ favicon: p.favicon }} />
      {!rail && <span>{p.title || 'Video'}<small>Playing in picture in picture</small></span>}
    </button>
    <button class="wb-ib wb-press" aria-label={p.playing ? 'Pause' : 'Play'} onClick={() => command(p.playing ? 'pause' : 'play')}>
      <Icon name={p.playing ? 'pause' : 'play'} />
    </button>
    <button class="wb-ib wb-press" aria-label="Close picture in picture" onClick={() => command('close')}><Icon name="close" /></button>
  </div>;
}
