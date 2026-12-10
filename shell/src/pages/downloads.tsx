// wubble 0.6.6's Downloads page (tag v0.6.6, pages.slint DownloadsPage, download-row.slint DownloadRow, its
// detail line from host downloads), in the design's settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// Chrome's downloads through chrome://wubble-downloads' handler (//wubble/pages_downloads.cc), newest first, searched
// here. Each row's buttons are what its state allows (0.6.6's): pause, resume, cancel, retry, open, show in folder,
// remove from the list; "Clear finished" empties the list of what is no longer running. A file Chrome holds back as
// dangerous or insecure can only be discarded here: keeping it is on Chrome's own downloads page, with its warning.
import { useState } from 'preact/hooks';
import { Button, Card, Empty, Lead, PageFrame, Row, RowAction, bytes, matches, run, usePage } from './list-kit';

type Status = 'running' | 'paused' | 'interrupted' | 'failed' | 'complete' | 'cancelled';
interface Download {
  id: string; name: string; url: string; status: Status; received: number; total: number; speed: number; start: number;
  gone: boolean; dangerous: boolean; insecure: boolean;
}
interface DownloadsState { loaded: boolean; canDelete: boolean; items: Download[] }

/** Still has bytes to come (0.6.6 DownloadState::is_active). */
const active = (d: Download) => d.status === 'running' || d.status === 'paused' || d.status === 'interrupted';

/** The row's second line: how far, how fast, or how it ended. */
function detail(d: Download) {
  if (d.dangerous || d.insecure) return d.dangerous ? 'This file may be harmful. Keep it from Chrome’s downloads page, or discard it.' : 'Downloaded insecurely. Keep it from Chrome’s downloads page, or discard it.';
  const host = URL.parse(d.url)?.hostname ?? '';
  const of = d.total ? `${bytes(d.received)} of ${bytes(d.total)}` : bytes(d.received);
  switch (d.status) {
    case 'running': return `${of}${d.speed ? ` · ${bytes(d.speed)}/s` : ''}`;
    case 'paused': return `Paused · ${of}`;
    case 'interrupted': return `Interrupted · ${of}`;
    case 'failed': return `Failed · ${host}`;
    case 'cancelled': return `Cancelled · ${host}`;
    case 'complete': return d.gone ? `Deleted · ${host}` : `${bytes(d.total || d.received)} · ${host}`;
  }
}

/** The row's actions in 0.6.6's order: [act, icon, label, danger] where the download allows it. */
function actions(d: Download, canDelete: boolean): [string, string, string, boolean][] {
  const held = d.dangerous || d.insecure;
  const rows: [boolean, string, string, string, boolean][] = [
    [d.status === 'running' && !held, 'pause', 'pause', 'Pause', false],
    [(d.status === 'paused' || d.status === 'interrupted') && !held, 'resume', 'play', 'Resume', false],
    [active(d) && !held, 'cancel', 'close', 'Cancel', true],
    [(d.status === 'cancelled' || d.status === 'failed') && !held, 'retry', 'reload', 'Retry', false],
    [d.status === 'complete' && !d.gone, 'open', 'arrow', 'Open', false],
    [d.status === 'complete' && !d.gone, 'show', 'folder', 'Show in folder', false],
    [held, 'remove', 'close', 'Discard', true],
    [!held && !active(d) && canDelete, 'remove', 'close', 'Remove from list', false],
  ];
  return rows.filter(r => r[0]).map(([, act, icon, label, danger]) => [act, icon, label, danger]);
}

export function DownloadsPage() {
  const st = usePage<DownloadsState>();
  const [q, setQ] = useState('');
  const items = (st?.items ?? []).filter(d => matches(q, d.name, d.url));
  const finished = (st?.items ?? []).some(d => !active(d));
  return <PageFrame title="Downloads" search="Search downloads" q={q} onQ={setQ}
    toolbar={<>
      {(st?.items ?? []).some(d => d.dangerous || d.insecure) && <Button label="Chrome’s downloads" href="chrome://downloads/" />}
      {st?.canDelete && <Button label="Clear finished" disabled={!finished} onClick={() => run('downloads.clear')} />}
    </>}>
    {st?.loaded && items.length === 0 && <Empty text={q ? 'No downloads match' : 'No downloads'} />}
    {items.length > 0 && <Card>{items.map(d => <Row key={d.id} lead={<Lead icon="download" tint={d.status === 'complete' && !d.gone ? 'var(--wb-mint)' : active(d) ? 'var(--wb-ink)' : 'var(--wb-haze)'} />}
      title={d.name} note={detail(d)} progress={active(d) ? (d.total ? d.received / d.total : -1) : undefined}>
      {actions(d, !!st?.canDelete).map(([act, icon, label, danger]) =>
        <RowAction key={label} icon={icon} label={label} danger={danger} onClick={() => run('downloads.act', { id: d.id, act })} />)}
    </Row>)}</Card>}
  </PageFrame>;
}
