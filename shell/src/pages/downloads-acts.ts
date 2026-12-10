// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// What a download's row offers, in wubble 0.6.6's order (tag v0.6.6, components/download-row.slint): the one table the
// downloads page (./downloads.tsx) and the sidebar's popover (../browser/downloads-popover.tsx) both read; the host's
// dl::Act (//wubble/downloads.cc) refuses what the download's state does not allow.

export type Status = 'running' | 'paused' | 'interrupted' | 'failed' | 'complete' | 'cancelled';

/** What decides the buttons: the status, whether Chrome holds the file back (dangerous or insecure), the file gone. */
export interface Row { status: Status; held: boolean; gone: boolean }

/** Still has bytes to come (0.6.6 DownloadState::is_active). */
export const active = (d: { status: Status }) => d.status === 'running' || d.status === 'paused' || d.status === 'interrupted';

/** [act, icon, label, danger] for each button the row shows. A file held back can only be discarded here, or kept when
 *  Chrome lets it (`keep`: its own label, set by the popover). */
export function actsOf(d: Row, canDelete: boolean, keep = ''): [string, string, string, boolean][] {
  const rows: [boolean, string, string, string, boolean][] = [
    [d.status === 'running' && !d.held, 'pause', 'pause', 'Pause', false],
    [(d.status === 'paused' || d.status === 'interrupted') && !d.held, 'resume', 'play', 'Resume', false],
    [active(d) && !d.held, 'cancel', 'close', 'Cancel', true],
    [(d.status === 'cancelled' || d.status === 'failed') && !d.held, 'retry', 'reload', 'Retry', false],
    [d.status === 'complete' && !d.gone, 'open', 'arrow', 'Open', false],
    [d.status === 'complete' && !d.gone, 'show', 'folder', 'Show in folder', false],
    [d.held && !!keep, 'keep', 'check', keep, false],
    [d.held, 'remove', 'close', 'Discard', true],
    [!d.held && !active(d) && canDelete, 'remove', 'close', 'Remove from list', false],
  ];
  return rows.filter(r => r[0]).map(([, act, icon, label, danger]) => [act, icon, label, danger]);
}
