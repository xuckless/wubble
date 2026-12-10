// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The sheet over the page: one modal surface for every question the user answers, ported from wubble 0.6.6's kit
// Sheet (crates/wubble-ui/ui/kit/controls/sheet.slint, which framed its agent, dialog and extension sheets): a scrim
// over the page, thick glass at the command bar's top, the title as a settings section heading, the message, the
// sheet's own fields, notes, and the buttons on the right. The design has no sheet (0.6.6 derived it from the design's
// parts the same way). What it asks is the window's first ask (wubble-core state.rs Ask, Asking):
// - an agent app's (agent-sheet.slint), worded here:
//   - Connect: let an agent app's connection through. Left out with what they need: 0.6.6's Secrets and Sites lists,
//     its sign-ins and its Windowed / Headless choice (an agent session asks for none of them here: the relay scopes
//     sites per session, after the connection).
//   - Fill: fill_secret on a site: the browser fills the site's saved login (Chrome's password store) where the agent
//     asks. 0.6.6 bound each secret name to a saved login with a Select on its sheet; here the login is picked from
//     the site's own (a Segmented, the settings pages' choice) when there is more than one.
//   - MoreSites: request_more, sites for the agent's session (where its tabs may go), as 0.6.6's sheet asked for them.
// - a page's (Page: a Question the host worded, //wubble/sheets.h): 0.6.6's dialog sheet (dialog-sheet.slint: a
//   prompt's field with its text selected, a sign-in's labelled Username and Password, Enter going from one to the
//   other), its bookmark sheet (bookmark-sheet.slint: Ctrl+D and the star: name, a flat list of Chrome's folders, Remove
//   when the page is bookmarked already; Save, Cancel), its extension sheet and its permission prompt's link and download rows (the switch that remembers).
// Its life is the store's (Surface::Sheet, Session::asks): it shows while the window has an ask. Its buttons answer
// through the host (sheet.answer, with the login picked, the text typed, the switch), which tells the store
// (SheetAnswered); Escape is the host's (it cancels). Enter accepts only a question that says so (a page's own dialog,
// a sign-in): never an agent's, another app's, a download's or an extension's (the sheet may appear while the user
// types: keyjacking), and those focus the panel, not a button. Accept takes no click before the sheet is in and
// Chrome's input protection has passed (useArmed, as the permission prompt's).
import type { ComponentChildren, RefObject } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { request } from '../bridge';
import { Segmented, Toggle } from '../pages/touch-kit';
import { Icon } from './icons';
import { useArmed } from './notices';
import '../pages/touch.css';
import '../pages/list.css';

/** A folder the bookmark sheet offers (wubble-core state.rs FolderChoice). */
export interface FolderChoice { id: number; label: string; depth: number }
/** What the user types into a page's question (wubble-core state.rs Field). */
export type Field = 'None' | 'SignIn' | { Text: { text: string } }
  | { Bookmark: { name: string; folder: number; folders: FolderChoice[]; can_remove: boolean } };
/** A page's question as the host words it (wubble-core state.rs Question). */
export interface Question {
  title: string; message: string; lines: string[]; note: string; accept: string; cancel: string; field: Field;
  remember: string; enter: boolean;
}
/** What is asked (wubble-core state.rs Asking, serde's external tagging). */
export type Asking = 'Connect' | { Fill: { site: string; logins: string[] } } | { MoreSites: { sites: string[] } } | { Page: Question };
/** The ask the window's sheet shows (wubble-core state.rs Ask). */
export interface Ask { ask: number; client: string; asking?: Asking }

/** A saved login as the sheet names it. */
const loginName = (username: string) => username || '(no username)';

/** What the sheet shows for an ask: title, body, buttons, and whether Enter accepts. */
interface Face { title: string; body: ComponentChildren; accept: string; cancel: string; enter: boolean }

export function Sheet({ ask, leaving, panel, onDone }: {
  ask: Ask; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const asking = typeof ask.asking === 'object' ? ask.asking : null;
  const page = asking && 'Page' in asking ? asking.Page : null;
  const field = page?.field ?? 'None';
  const bookmark = typeof field === 'object' && 'Bookmark' in field ? field.Bookmark : null;
  const typed = typeof field === 'object' && 'Text' in field ? field.Text.text : null;
  const [login, setLogin] = useState(0);
  const [text, setText] = useState(typed ?? bookmark?.name ?? '');
  const [folder, setFolder] = useState(bookmark?.folder ?? -1);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(false);
  // no click on Accept before the sheet is in and ARM_MS have passed, counted again for each ask (./notices.tsx)
  const armed = useArmed(panel, !leaving, ask.ask);
  const first = useRef<HTMLInputElement>(null), second = useRef<HTMLInputElement>(null);
  // the first field takes the keys, its text selected; else the panel
  useEffect(() => { first.current ? first.current.select() : panel.current?.focus(); }, []);
  const answer = (allow: boolean, remove = false) =>
    request('sheet.answer', { ask: ask.ask, allow, login, text, username, password, remember, folder, remove });
  const face = page ? pageFace(page) : agentFace(ask, asking, login, setLogin);
  const input = (ref: RefObject<HTMLInputElement>, value: string, set: (v: string) => void, label: string, secret = false) =>
    <input ref={ref} class="lp-field" value={value} type={secret ? 'password' : 'text'} spellcheck={false} aria-label={label}
      autocomplete="off" onInput={e => set(e.currentTarget.value)} />;
  return <div class="wb-sheet-layer">
    <div class={`wb-scrim${leaving ? ' wb-scrim-out' : ''}`} />
    <div ref={panel} tabIndex={-1} role="alertdialog" aria-modal="true" aria-labelledby="wb-sheet-title" aria-describedby="wb-sheet-msg"
      class={`wb-sheet wb-thick wb-glass${leaving ? ' wb-sheet-out' : ''}`}
      onAnimationEnd={e => { if (e.target === e.currentTarget) onDone(); }}
      onKeyDown={e => {
        if (e.key !== 'Enter' || !face.enter || leaving || e.target instanceof HTMLButtonElement) return;
        e.preventDefault();
        // a sign-in's Enter goes from the username to the password, as 0.6.6's
        if (e.target === first.current && second.current) second.current.focus();
        else answer(true);
      }}>
      <h2 id="wb-sheet-title" class="wb-sheet-title">{face.title}</h2>
      {face.body}
      {(typed !== null || bookmark) && input(first, text, setText, bookmark ? 'Name' : page?.message || face.title)}
      {bookmark && <div class="wb-sheet-group">Folder
        <div class="wb-sheet-folders" role="radiogroup" aria-label="Folder">
          {bookmark.folders.map(f => <button class="wb-sheet-folder wb-press" role="radio" aria-checked={f.id === folder}
            style={{ paddingLeft: `calc(var(--wb-s-4) + ${f.depth} * var(--wb-s-6))` }} onClick={() => setFolder(f.id)}>
            <Icon name="folder" size="sm" /><span>{f.label}</span>{f.id === folder && <Icon name="check" size="sm" />}
          </button>)}
        </div>
      </div>}
      {field === 'SignIn' && <>
        <label class="wb-sheet-group">Username{input(first, username, setUsername, 'Username')}</label>
        <label class="wb-sheet-group">Password{input(second, password, setPassword, 'Password', true)}</label>
      </>}
      {page?.remember && <div class="wb-sheet-remember">
        <span>{page.remember}</span><Toggle on={remember} onChange={setRemember} label={page.remember} size="sm" />
      </div>}
      {page?.note && <p class="wb-sheet-note">{page.note}</p>}
      <div class="wb-sheet-btns">
        {bookmark?.can_remove && <button class="tp-btn wb-press wb-sheet-remove" disabled={leaving} onClick={() => answer(false, true)}>
          <span class="tp-btn-body ghost">Remove bookmark</span></button>}
        {face.cancel && <button class="tp-btn wb-press" disabled={leaving} onClick={() => answer(false)}><span class="tp-btn-body ghost">{face.cancel}</span></button>}
        <button class="tp-btn wb-press" disabled={leaving || !armed} onClick={() => answer(true)}><span class="tp-btn-body pri">{face.accept}</span></button>
      </div>
    </div>
  </div>;
}

/** A page's question, as the host worded it: its message, and the lines under it (a link, an extension's rights). */
function pageFace(q: Question): Face {
  return {
    title: q.title, accept: q.accept, cancel: q.cancel, enter: q.enter,
    body: <>
      {q.message && <p id="wb-sheet-msg" class="wb-sheet-msg">{q.message}</p>}
      {q.lines.length > 0 && <ul class="wb-sheet-lines">{q.lines.map(line => <li>{line}</li>)}</ul>}
    </>,
  };
}

/** An agent app's ask, worded as 0.6.6's agent sheet; Deny and Allow, never on Enter. */
function agentFace(ask: Ask, asking: Exclude<Asking, string> | null, login: number, setLogin: (login: number) => void): Face {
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
  return {
    title, accept: 'Allow', cancel: 'Deny', enter: false,
    body: <>{body}<p class="wb-sheet-note">Stop agents by turning off Settings › Agents (MCP) › Host Wubble’s MCP server, or
      by closing Wubble.</p></>,
  };
}
