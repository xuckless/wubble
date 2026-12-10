// wubble 0.6.6's History page (tag v0.6.6, crates/wubble-ui/ui/components/pages.slint HistoryPage), in the
// design's settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// Chrome's history through chrome://wubble-history's handler (//wubble/pages_history.cc): it searches and pages on
// (`history.query`), deletes a page's visits or a range, and lists the store's undo list as "Recently closed", which
// reopens in this window or is forgotten. Rows are links: a click goes there in this tab, a middle click opens a new
// one. The clear sheet is 0.6.6's (its ranges as a segmented control under the toolbar).
import type { ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { Segmented } from './touch-kit';
import { Button, Card, Empty, Group, Lead, PageFrame, Row, RowAction, dayOf, matches, run, runs, timeOf, usePage } from './list-kit';

interface Visit { url: string; title: string; time: number }
interface Closed { row: number; page: { url: string; title: string }; group?: { kind: 'Folder' | 'Space'; members: unknown[] } }
interface HistoryState { q: string; rows: Visit[]; more: boolean; loaded: boolean; closed: Closed[]; canDelete: boolean }

/** 0.6.6 ClearRange. */
const RANGES = [{ id: 'hour', label: 'Last hour' }, { id: 'day', label: 'Last 24 hours' }, { id: 'all', label: 'All time' }];

/** A closed folder's or Space's lead (core state.rs GroupKind). */
const GROUP_ICON = { Folder: 'folder', Space: 'stack' } as const;

/** Rows newest first under their local day's header (0.6.6 history_lines). */
export function Dated<T>({ items, time, row }: { items: T[]; time(item: T): number; row(item: T): ComponentChildren }) {
  return <>{runs(items, item => dayOf(time(item))).map(day => <div key={day.key}>
    <Group text={day.key} />
    <Card>{day.items.map(row)}</Card>
  </div>)}</>;
}

export function HistoryPage() {
  const st = usePage<HistoryState>();
  const [q, setQ] = useState(() => new URLSearchParams(location.search).get('q') ?? '');
  const [clearing, setClearing] = useState(false);
  const [range, setRange] = useState('hour');
  const query = (more = false) => run('history.query', { q, more });
  // Each search, and each time the tab is shown again (visits came meanwhile).
  useEffect(() => { query(); }, [q]);
  useEffect(() => {
    const shown = () => { if (document.visibilityState === 'visible') query(); };
    document.addEventListener('visibilitychange', shown);
    return () => document.removeEventListener('visibilitychange', shown);
  }, [q]);
  const closed = (st?.closed ?? []).filter(c => matches(q, c.page.title, c.page.url)).reverse();
  const rows = st?.q === q.slice(0, 256) ? st.rows : [];
  return <PageFrame space={st?.space} title="History" search="Search history" q={q} onQ={setQ}
    toolbar={st?.canDelete && <Button label="Clear history" onClick={() => { setRange('hour'); setClearing(c => !c); }} />}>
    {clearing && <Card>
      <div class="st-row">
        <span class="st-row-text">
          <span class="st-row-title">Clear history</span>
          <span class="st-row-note">Forgets the visits in the range. Bookmarks and downloads stay.</span>
        </span>
      </div>
      <div class="lp-form">
        <Segmented class="st-seg" items={RANGES} value={range} onChange={setRange} label="Range" />
        <Button label="Cancel" onClick={() => setClearing(false)} />
        <Button pri label="Clear" onClick={() => { setClearing(false); run('history.clear', { range }); }} />
      </div>
    </Card>}
    {closed.length > 0 && <>
      <Group text="Recently closed" />
      <Card>{closed.map(c => <Row key={c.row} lead={<Lead url={c.page.url} icon={c.group ? GROUP_ICON[c.group.kind] : undefined} />} title={c.page.title || c.page.url}
        note={c.group ? `${c.group.kind} · ${c.group.members.length} ${c.group.members.length === 1 ? 'tab' : 'tabs'}` : c.page.url}
        onOpen={() => run('history.reopen', { row: c.row })}>
        <RowAction icon="close" label="Delete" danger onClick={() => run('history.forget', { row: c.row })} />
      </Row>)}</Card>
    </>}
    {st?.loaded && rows.length === 0 && closed.length === 0 && <Empty text={q ? 'No visits match' : 'No history yet'} />}
    <Dated items={rows} time={v => v.time} row={v => <Row key={`${v.url} ${v.time}`} lead={<Lead url={v.url} />} title={v.title || v.url}
      note={`${timeOf(v.time)} · ${v.url}`} href={v.url}>
      {st?.canDelete && <RowAction icon="close" label="Delete" danger onClick={() => run('history.delete', { url: v.url })} />}
    </Row>} />
    {st?.more && rows.length > 0 && <div class="lp-foot"><Button label="Show more" onClick={() => query(true)} /></div>}
  </PageFrame>;
}
