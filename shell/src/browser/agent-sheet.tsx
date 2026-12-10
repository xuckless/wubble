// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The sheet that asks the user about an agent app: ported from wubble 0.6.6
// (crates/wubble-ui/ui/components/agent-sheet.slint and the kit Sheet it frames, kit/controls/sheet.slint): a scrim
// over the page, thick glass at the command bar's top, the title as a settings section heading, the message, notes,
// and Deny and Allow on the right. The design has no sheet (0.6.6 derived it from the design's parts the same way).
// It asks for one of three things (wubble-core state.rs Asking):
// - Connect: let an agent app's connection through. Left out with what they need: 0.6.6's Secrets and Sites lists,
//   its sign-ins and its Windowed / Headless choice (an agent session asks for none of them here: the relay scopes
//   sites per session, after the connection).
// - Fill: fill_secret on a site: the browser fills the site's saved login (Chrome's password store) where the agent
//   asks. 0.6.6 bound each secret name to a saved login with a Select on its sheet; here the login is picked from the
//   site's own (a Segmented, the settings pages' choice) when there is more than one.
// - MoreSites: request_more, sites for the agent's session (where its tabs may go), as 0.6.6's sheet asked for them.
// Its life is the store's (Surface::AgentSheet, Session::asks): it shows while the window has an ask; Allow and Deny
// are AgentAnswered with the ask's id (and the login picked), Escape is the host's (it denies). Enter never allows (the
// sheet may appear while the user types: keyjacking), so the panel takes the focus, not a button.
import type { ComponentChildren, RefObject } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { Segmented } from '../pages/touch-kit';
import '../pages/touch.css';

/** What an agent app asks for (wubble-core state.rs Asking, serde's external tagging). */
export type Asking = 'Connect' | { Fill: { site: string; logins: string[] } } | { MoreSites: { sites: string[] } };
/** The ask the window's sheet shows (wubble-core state.rs Ask). */
export interface AgentAsk { ask: number; client: string; asking?: Asking }

/** A saved login as the sheet names it. */
const loginName = (username: string) => username || '(no username)';

export function AgentSheet({ ask, leaving, panel, onDone }: {
  ask: AgentAsk; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  useEffect(() => { panel.current?.focus(); }, []);
  const [login, setLogin] = useState(0);
  const answer = (allow: boolean) =>
    request('store.dispatch', { action: { type: 'AgentAnswered', ask: ask.ask, allow, login } });
  const asking = typeof ask.asking === 'object' ? ask.asking : null;
  const fill = asking && 'Fill' in asking ? asking.Fill : null;
  const more = asking && 'MoreSites' in asking ? asking.MoreSites : null;
  const client = <b>{ask.client}</b>;
  const [title, body]: [string, ComponentChildren] = more ? ['Let an agent go to more sites?', <>
    <p id="wb-sheet-msg" class="wb-sheet-msg">
      {client} asks to open {more.sites.map((site, i) => <>{i > 0 && ', '}<b>{site}</b></>)} in its Space.
    </p>
    <p class="wb-sheet-note">Allowed, its session's tabs may load these sites too, until the session ends.</p>
  </>] : fill ? ['Let an agent sign in?', <>
    <p id="wb-sheet-msg" class="wb-sheet-msg">
      {client} asks to fill your saved login for <b>{fill.site}</b>. Wubble fills it into the page; the agent is not
      given it.
    </p>
    {fill.logins.length > 1 && <Segmented label="Saved login" value={String(login)} onChange={id => setLogin(Number(id))}
      items={fill.logins.map((l, i) => ({ id: String(i), label: loginName(l) }))} />}
    {fill.logins.length === 1 && <p class="wb-sheet-msg">As <b>{loginName(fill.logins[0])}</b>.</p>}
    <p class="wb-sheet-note">Allowed, it may fill this login on this site again until it disconnects. What a page shows
      in a field, the agent can read: the username, and the password if the page reveals it.</p>
  </>] : ['Let an agent use Wubble?', <>
    <p id="wb-sheet-msg" class="wb-sheet-msg">
      {client} asks to browse in a Space of its own. It reads the pages it opens and can click and type there.
    </p>
    <p class="wb-sheet-note">The name is the one the connecting program gave. Once allowed, the connection reaches
      what DevTools reaches; wubble-mcp keeps its agent to the tabs it opens.</p>
  </>];
  return <div class="wb-sheet-layer">
    <div class={`wb-scrim${leaving ? ' wb-scrim-out' : ''}`} />
    <div ref={panel} tabIndex={-1} role="alertdialog" aria-modal="true" aria-labelledby="wb-sheet-title" aria-describedby="wb-sheet-msg"
      class={`wb-sheet wb-thick wb-glass${leaving ? ' wb-sheet-out' : ''}`}
      onAnimationEnd={e => { if (e.target === e.currentTarget) onDone(); }}>
      <h2 id="wb-sheet-title" class="wb-sheet-title">{title}</h2>
      {body}
      <p class="wb-sheet-note">Stop agents by turning off Settings › Agents (MCP) › Host Wubble’s MCP server, or by
        closing Wubble.</p>
      <div class="wb-sheet-btns">
        <button class="tp-btn wb-press" disabled={leaving} onClick={() => answer(false)}><span class="tp-btn-body ghost">Deny</span></button>
        <button class="tp-btn wb-press" disabled={leaving} onClick={() => answer(true)}><span class="tp-btn-body pri">Allow</span></button>
      </div>
    </div>
  </div>;
}
