// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The downloads popover in TOP, opened from the sidebar foot's downloads button: ported from wubble 0.6.6 (tag v0.6.6,
// components/downloads-popover.slint and kit/overlay/a/a-download-row.slint, the owner's own): one row per download,
// newest first, its icon (mint when done, ink while bytes come, haze otherwise), its name, Chrome's own status line, the
// progress rail while there are bytes to come, and the buttons its state allows (pause, resume, cancel, retry, open, show
// in folder, remove: ../pages/downloads-acts.ts, the downloads page's table). The panel is the one popover
// (./popover.tsx), above the button. A file Chrome holds back as dangerous or insecure shows Chrome's warning and, under
// it, Discard and Chrome's own Keep button when Chrome lets it be kept; nothing here clears the warning. Below the list:
// the Downloads page, and "Clear finished" where Chrome's policy lets history be deleted. Its life is the store's
// (Surface::Downloads), as every popover's.
import type { RefObject } from 'preact';
import { request } from '../bridge';
import { Progress } from '../pages/list-kit';
import { actsOf, active } from '../pages/downloads-acts';
import { Icon } from './icons';
import { downloads, type Download } from './downloads';
import { PAGE_URLS } from './model';
import { Popover, type Rect } from './popover';
import { tipOf } from './notices';

const tint = (d: Download) => d.status === 'complete' && !d.gone ? 'var(--wb-mint)' : active(d) ? 'var(--wb-ink)' : 'var(--wb-haze)';
const run = (id: string, act: string) => request('downloads.act', { id, act });

export function DownloadsPopover({ anchor, leaving, panel, onDone }: {
  anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const list = downloads.value;
  const close = () => request('overlay.close', { surface: 'Downloads' });
  const all = () => close().then(() => request('tab.navigate', { url: PAGE_URLS.downloads, mode: 'NewTab' }));
  const canClear = list.some(d => !active(d) && d.canDelete);
  return <Popover surface="Downloads" label="Downloads" anchor={anchor} leaving={leaving} panel={panel} onDone={onDone}>
    {delay => <>
      <div class="wb-pop-list">
        {list.length === 0 && <div class="tp-mrow wb-ext-none" style={delay(0)}>No downloads</div>}
        {list.map((d, i) => <div key={d.id} class={`tp-mrow wb-dl-row${d.held ? ' wb-dl-held' : ''}`} style={delay(i)}>
          <span class="wb-dl-icon"><Icon name="download" style={{ color: tint(d) }} /></span>
          <div class="wb-dl-main">
            <span class="wb-dl-name" {...tipOf(d.name)}>{d.name}</span>
            <span class="wb-dl-note" {...tipOf(d.detail)}>{d.detail}</span>
            {active(d) && !d.held && <Progress value={d.progress} />}
            {d.held && <div class="wb-dl-ask">
              {actsOf(d, d.canDelete, d.keep).filter(([act]) => act === 'keep' || act === 'remove').map(([act, , label, danger]) =>
                <button key={act} class={`wb-dl-text wb-press${danger ? ' danger' : ''}`} onClick={() => run(d.id, act)}>{label}</button>)}
            </div>}
          </div>
          {!d.held && actsOf(d, d.canDelete).map(([act, icon, label, danger]) =>
            <button key={act} class={`wb-ib wb-press wb-dl-act${danger ? ' danger' : ''}`} aria-label={label} {...tipOf(label)} onClick={() => run(d.id, act)}>
              <Icon name={icon} size="sm" /></button>)}
        </div>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(list.length)} />
      <div class="wb-pop-sticky">
        <button role="menuitem" class="tp-mrow" style={delay(list.length + 1)} onClick={all}>
          <span class="st-mcheck" /><Icon name="download" /><span class="wb-pop-name">All downloads</span>
        </button>
        {canClear && <button role="menuitem" class="tp-mrow" style={delay(list.length + 2)} onClick={() => request('downloads.clear')}>
          <span class="st-mcheck" /><Icon name="trash" /><span class="wb-pop-name">Clear finished</span>
        </button>}
      </div>
    </>}
  </Popover>;
}
