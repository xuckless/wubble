// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The sheet that asks the user to let an agent app's connection through: ported from wubble 0.6.6
// (crates/wubble-ui/ui/components/agent-sheet.slint and the kit Sheet it frames, kit/controls/sheet.slint): a scrim
// over the page, thick glass at the command bar's top, the title as a settings section heading, the message, notes,
// and Deny and Allow on the right. The design has no sheet (0.6.6 derived it from the design's parts the same way).
// Left out with what they need: 0.6.6's Secrets and Sites lists, its sign-ins and its Windowed / Headless choice (an
// agent session asks for none of them here: the relay scopes sites per session, after the connection).
// Its life is the store's (Surface::AgentSheet, Session::asks): it shows while the window has an ask; Allow and Deny
// are AgentAnswered with the ask's id, Escape is the host's (it denies). Enter never allows (the sheet may appear while
// the user types: keyjacking), so the panel takes the focus, not a button.
import type { RefObject } from 'preact';
import { useEffect } from 'preact/hooks';
import { request } from '../bridge';
import '../pages/touch.css';

/** The ask the window's sheet shows (wubble-core state.rs Ask). */
export interface AgentAsk { ask: number; client: string }

export function AgentSheet({ ask, leaving, panel, onDone }: {
  ask: AgentAsk; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  useEffect(() => { panel.current?.focus(); }, []);
  const answer = (allow: boolean) => request('store.dispatch', { action: { type: 'AgentAnswered', ask: ask.ask, allow } });
  return <div class="wb-sheet-layer">
    <div class={`wb-scrim${leaving ? ' wb-scrim-out' : ''}`} />
    <div ref={panel} tabIndex={-1} role="alertdialog" aria-modal="true" aria-labelledby="wb-sheet-title" aria-describedby="wb-sheet-msg"
      class={`wb-sheet wb-thick wb-glass${leaving ? ' wb-sheet-out' : ''}`}
      onAnimationEnd={e => { if (e.target === e.currentTarget) onDone(); }}>
      <h2 id="wb-sheet-title" class="wb-sheet-title">Let an agent use Wubble?</h2>
      <p id="wb-sheet-msg" class="wb-sheet-msg">
        <b>{ask.client}</b> asks to browse in a Space of its own. It reads the pages it opens and can click and type there.
      </p>
      <p class="wb-sheet-note">The name is the one the connecting program gave. Once allowed, the connection reaches
        what DevTools reaches; wubble-mcp keeps its agent to the tabs it opens.</p>
      <p class="wb-sheet-note">Stop agents by turning off Settings › Agents (MCP) › Host Wubble’s MCP server, or by
        closing Wubble.</p>
      <div class="wb-sheet-btns">
        <button class="tp-btn wb-press" disabled={leaving} onClick={() => answer(false)}><span class="tp-btn-body ghost">Deny</span></button>
        <button class="tp-btn wb-press" disabled={leaving} onClick={() => answer(true)}><span class="tp-btn-body pri">Allow</span></button>
      </div>
    </div>
  </div>;
}
