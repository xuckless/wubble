// wubble 0.6.6's Archive page (tag v0.6.6, pages.slint HistoryPage as app.slint's archive-ui: its texts, no clear),
// in the design's settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// The rows the store archived after they went unvisited (chrome://wubble-archive's handler,
// //wubble/pages_archive.cc: the store's archive, newest first), searched here, under the day each was archived. A
// row opens again in this window, in its own Space when that still exists (`archive.open`), or is forgotten.
import { useState } from 'preact/hooks';
import { Empty, Lead, PageFrame, Row, RowAction, matches, run, timeOf, usePage } from './list-kit';
import { Dated } from './history';

interface Archived { url: string; title: string; archived_at_ms: number; row: number }

export function ArchivePage() {
  const st = usePage<{ archived: Archived[] }>();
  const [q, setQ] = useState('');
  const rows = (st?.archived ?? []).filter(a => matches(q, a.title, a.url));
  return <PageFrame space={st?.space} title="Archive" search="Search archived tabs" q={q} onQ={setQ}>
    {st && rows.length === 0 && <Empty text={q ? 'No archived tab matches' : 'Nothing archived yet. Tabs you have not visited for a while end up here.'} />}
    <Dated items={rows} time={a => a.archived_at_ms} row={a => <Row key={a.row} lead={<Lead url={a.url} />} title={a.title || a.url}
      note={`${timeOf(a.archived_at_ms)} · ${a.url}`} onOpen={() => run('archive.open', { row: a.row })}>
      <RowAction icon="close" label="Delete" danger onClick={() => run('archive.delete', { row: a.row })} />
    </Row>} />
  </PageFrame>;
}
