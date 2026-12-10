// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The sidebar foot's downloads button, wubble 0.6.6's (tag v0.6.6, kit/chrome/side-bottom.slint: "wubble adds its
// downloads list first while there are downloads"): it shows once there is a download to list, opens the popover in TOP
// (./downloads-popover.tsx, a store surface) and pulses when Chrome would have shown its download bubble as one starts or
// ends (the host's `downloads.pulse`; engine/patches/download-bubble.patch). The list is Chrome's own, kept by the host
// (//wubble/downloads.cc DownloadsStrip) and sent as the `downloads` event; BOTTOM's button and TOP's popover each keep it.
// The button's box goes to the host (follow(), from the window's layout loop), where a popover Chrome asks for opens.
import { signal } from '@preact/signals';
import { box, on, request, watch } from '../bridge';
import type { Status } from '../pages/downloads-acts';
import { Icon } from './icons';
import { TIPS, tipOf } from './notices';

/** One download as the host sends it (DownloadsStrip::List): `progress` 0 to 1, below 0 when the size is unknown,
 *  `detail` Chrome's own status line or warning, `keep` Chrome's label for keeping a file it holds back (else empty). */
export interface Download {
  id: string; name: string; status: Status; progress: number; detail: string; held: boolean; keep: string; gone: boolean; canDelete: boolean;
}

export const downloads = signal<Download[]>([]);
/** Counts Chrome's asks to show its bubble: the button replays its pulse on each. */
export const pulses = signal(0);
watch<Download[]>('downloads.list', 'downloads', list => { downloads.value = list; });
on('downloads.pulse', () => { pulses.value += 1; });

let anchor: Element | null = null, told = '';

/** Tells the host where the button is now, when it moved (none: it left the screen). */
export function followDownloads() {
  if (!anchor?.isConnected) { if (told) { told = ''; request('downloads.anchor', {}); } return; }
  const rect = box(anchor), key = JSON.stringify(rect.rect);
  if (key !== told) { told = key; request('downloads.anchor', { rect: rect.rect }); }
}

/** The downloads button: opens the popover (or closes it while open). */
export function Downloads({ open }: { open: boolean }) {
  if (!downloads.value.length) return null;
  // the layout loop runs only while the sidebar moves: a button that just appeared reports its box itself
  return <button ref={el => { anchor = el; if (el) requestAnimationFrame(followDownloads); }} key={pulses.value} class={`wb-ib wb-press${open ? ' wb-ib-on' : ''}${pulses.value ? ' wb-pulse' : ''}`}
    aria-label="Downloads" {...tipOf(...TIPS.downloads)} aria-expanded={open}
    onClick={() => open ? request('overlay.close', { surface: 'Downloads' }) : request('overlay.open', { surface: 'Downloads' })}>
    <Icon name="download" /></button>;
}
