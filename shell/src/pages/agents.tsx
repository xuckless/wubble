// wubble 0.6.6's Agent activity page (tag v0.6.6, pages.slint AgentLogPage: read only, its empty text), in the design's
// settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// What the store knows of agents (chrome://wubble-agent's handler, //wubble/pages_agents.cc): whether wubble hosts
// them, the agent apps connected now, and the tabs their sessions opened. 0.6.6's log of each call has no source in
// the browser now (the relay keeps none), so the page shows sessions as they are, not what they did.
import { Button, Card, Empty, Group, Lead, PageFrame, Row, usePage } from './list-kit';

interface AgentsState { host: boolean; connections: number; tabs: { title: string; url: string }[] }

export function AgentsPage() {
  const st = usePage<AgentsState>();
  if (!st) return <PageFrame title="Agent activity">{null}</PageFrame>;
  const status = !st.host ? 'Wubble is not hosting agents.' : st.connections ? `${st.connections} agent app${st.connections === 1 ? '' : 's'} connected now.` : 'Hosting; no agent app is connected now.';
  return <PageFrame title="Agent activity" note={status} toolbar={<Button label="Agents (MCP) settings" href="chrome://wubble-settings/#agents" />}>
    {st.tabs.length === 0
      ? <Empty text="No agent has used Wubble yet. Sessions appear here once you turn agents on in Settings and approve one." />
      : <><Group text="Tabs agents opened" /><Card>{st.tabs.map((t, i) => <Row key={i} lead={<Lead url={t.url} />} title={t.title || t.url} note={t.url} />)}</Card></>}
  </PageFrame>;
}
