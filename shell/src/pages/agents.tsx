// wubble 0.6.6's Agent activity page (tag v0.6.6, pages.slint AgentLogPage: read only, its empty text), in the design's
// settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// What the store knows of agents (chrome://wubble-agent's handler, //wubble/pages_agents.cc): whether wubble hosts
// them, the agent apps connected now, the tabs their sessions opened, and the log of each call (the relay's, crates/
// wubble-mcp activity.rs: the tool, the agent app, the site, how it ended; never an argument's value).
import { Button, Card, Empty, Group, Lead, PageFrame, Row, dayOf, runs, timeOf, usePage } from './list-kit';

interface Call { at: number; client: string; tool: string; target: string; failed: boolean }
interface AgentsState { host: boolean; connections: number; tabs: { title: string; url: string }[]; log: Call[] }

export function AgentsPage() {
  const st = usePage<AgentsState>();
  if (!st) return <PageFrame title="Agent activity">{null}</PageFrame>;
  const status = !st.host ? 'Wubble is not hosting agents.' : st.connections ? `${st.connections} agent app${st.connections === 1 ? '' : 's'} connected now.` : 'Hosting; no agent app is connected now.';
  return <PageFrame space={st?.space} title="Agent activity" note={status} toolbar={<Button label="Agents (MCP) settings" href="chrome://wubble-settings/#agents" />}>
    {st.log.length === 0 && st.tabs.length === 0
      ? <Empty text="No agent has used Wubble yet. Sessions appear here once you turn agents on in Settings and approve one." />
      : <>
        {runs(st.log, c => dayOf(c.at)).map(day => <div key={day.key}>
          <Group text={day.key} />
          <Card>{day.items.map(c => <Row key={`${c.at}-${c.tool}-${c.target}`} lead={<Lead icon="agent" tint={c.failed ? 'var(--wb-coral)' : undefined} />}
            title={c.target ? `${c.tool}  ${c.target}` : c.tool}
            note={`${c.client || 'An agent app'} · ${timeOf(c.at)} · ${c.failed ? 'failed' : 'done'}`} />)}</Card>
        </div>)}
        {st.tabs.length > 0 && <><Group text="Tabs agents opened" /><Card>{st.tabs.map((t, i) => <Row key={i} lead={<Lead url={t.url} />} title={t.title || t.url} note={t.url} />)}</Card></>}
      </>}
  </PageFrame>;
}
