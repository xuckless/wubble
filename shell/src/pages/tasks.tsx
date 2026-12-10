// wubble 0.6.6's Task manager (tag v0.6.6, pages.slint TasksPage: Name, State, Memory, CPU, End held), in the
// design's settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// Chrome's task manager through chrome://wubble-tasks' handler (//wubble/pages_tasks.cc), refreshed each second while
// the page is open: each task with its process, memory and CPU, a tab's state from the store and what keeps it awake
// (0.6.6's note), and End where Chrome lets the user end it. 0.6.6's "Never sleep" and Discard columns are not here
// (the store has neither for one tab).
import { Card, Empty, HoldButton, PageFrame, Row, bytes, run, usePage } from './list-kit';
import { Icon } from '../browser/icons';

interface TabFacts { liveness: 'Awake' | 'Frozen' | 'Discarded'; busy?: string[] }
interface Task { id?: number; title: string; kind: string; pid?: number; memory?: number | null; cpu?: number | null; end: boolean; tab?: TabFacts }

/** Why a tab stays awake (core sleep.rs Busy), as the row's note says it. */
const BUSY: Record<string, string> = {
  Loading: 'Loading', Download: 'Downloading', Audible: 'Playing sound', Capture: 'Using the camera, microphone or screen',
  WebRtc: 'In a call', UnsavedInput: 'Unsaved form', BeforeUnload: 'Asks before it is left', DevTools: 'DevTools attached',
  PictureInPicture: 'Picture in picture',
};
const ICON: Record<string, string> = { tab: 'globe', extension: 'puzzle', browser: 'bubble', gpu: 'room', worker: 'code', utility: 'settings' };
const STATE: Record<TabFacts['liveness'], string> = { Awake: 'Awake', Frozen: 'Frozen', Discarded: 'Asleep' };

const note = (t: Task) => t.tab?.busy?.length ? t.tab.busy.map(b => BUSY[b] ?? b).join(', ') : t.pid ? `${t.kind} · process ${t.pid}` : t.kind;

export function TasksPage() {
  const st = usePage<{ rows: Task[] }>();
  const rows = st?.rows ?? [];
  const total = rows.reduce((sum, t) => sum + (t.memory ?? 0), 0);
  return <PageFrame title="Task manager" note={rows.length ? `${rows.length} tasks · ${bytes(total)} memory` : undefined}>
    {st && rows.length === 0 && <Empty text="No tasks" />}
    {rows.length > 0 && <>
      <div class="lp-cells lp-head st-row-note"><span class="lp-open" />
        <span class="lp-cell">State</span><span class="lp-cell">Memory</span><span class="lp-cell">CPU</span><span class="lp-slot" /></div>
      <Card>{rows.map((t, i) => <Row key={t.id ?? `tab ${i}`} lead={<Icon name={ICON[t.kind] ?? 'code'} size={16} />} title={t.title} note={note(t)}>
        <span class="lp-cells wb-num">
          <span class="lp-cell">{t.tab ? STATE[t.tab.liveness] : ''}</span>
          <span class="lp-cell">{t.memory != null ? bytes(t.memory) : '–'}</span>
          <span class="lp-cell">{t.cpu != null ? `${t.cpu.toFixed(1)}%` : '–'}</span>
          <span class="lp-slot">{t.end && t.id !== undefined && <HoldButton compact label="End" doneLabel="Ended" onDone={() => run('tasks.end', { id: t.id })} />}</span>
        </span>
      </Row>)}</Card>
    </>}
  </PageFrame>;
}
