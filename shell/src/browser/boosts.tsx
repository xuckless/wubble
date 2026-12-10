// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Boosts in the shell, all of it the store's (wubble-core boosting.rs; model.ts State editor, site): the site button beside the address (BOTTOM) opens the site menu (Surface::SiteMenu) in TOP; its rows are
// 0.6.6's (tag v0.6.6, crates/wubble/src/host/boost.rs boost_entries: "Boosts for this site", each Boost's toggle and
// its "Edit", "New Boost for this site"). The editor (Surface::Boost; ./boost-panel.tsx) docks at the page's right
// edge; every change is a BoostEdit the store echoes back. SponsorBlock's skip shows in the window's toast
// (notices.rs) with Undo. The design has neither: the menu is the one popover (./popover.tsx), below its button.
// Their lives follow the store's phases (driven by ../overlay.tsx): in, they report their panels (`onDone`); out, they
// say so.
import type { RefObject } from 'preact';
import { box, request } from '../bridge';
import { useEntered } from './notices';
import { chrome, size } from '../core/tokens';
import { BoostPanel, type BoostDraft } from './boost-panel';
import { Icon } from './icons';
import { act, type State, type Store } from './model';
import { Popover, type Rect } from './popover';

/** BOTTOM: the site button beside the address; the site menu opens below it, and closes while open. A private window
 *  has none: its store refuses the Boosts' toggles and editor (the table is its profile's), and the menu holds only
 *  them. */
export function SiteButton({ s }: { s: State }) {
  const open = !!s.surfaces.SiteMenu;
  if (s.private) return null;
  return <button class={`wb-ib wb-press${open ? ' wb-ib-on' : ''}`} aria-label="Boosts for this site" title="Boosts for this site"
    aria-expanded={open}
    onClick={e => open ? request('overlay.close', { surface: 'SiteMenu' }) : request('overlay.open', { surface: 'SiteMenu', anchor: box(e.currentTarget).rect })}>
    <Icon name="code" />
  </button>;
}

/** TOP: the site menu, opened from the site button (`anchor`). A pick closes it. */
export function SiteMenu({ store, anchor, leaving, panel, onDone }: {
  store: Store; anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const s = store.state.value;
  const pick = (run: () => unknown) => () => { run(); request('overlay.close', { surface: 'SiteMenu' }); };
  const site = s.site ?? { boosts: [], boostable: false, boosting: true };
  let i = 0;
  return <Popover surface="SiteMenu" label="Boosts for this site" anchor={anchor} leaving={leaving} panel={panel} onDone={onDone}>
    {delay => <>
      {/* a private window's store refuses the Boosts (SiteButton) */}
      {!s.private && <>
      <div class="tp-mrow wb-pop-head" style={delay(i++)}>Boosts for this site</div>
      <div class="wb-pop-list">
        {site.boosts.map(b => <div key={b.id} class="tp-mrow wb-ext-row" style={delay(i++)}>
          <button role="menuitemcheckbox" aria-checked={b.enabled} class={`wb-ext-run${site.boosting ? '' : ' wb-ext-off'}`}
            disabled={!site.boosting} onClick={pick(() => act.toggleBoost(s, b.id))}>
            <span class="st-mcheck">{b.enabled && <Icon name="check" />}</span><span class="wb-pop-name">{b.name}</span>
          </button>
          <button class="wb-ib wb-press" aria-label={`Edit “${b.name}”`} title={`Edit “${b.name}”`} onClick={pick(() => act.editBoost(s, b.id))}>
            <Icon name="code" size="sm" />
          </button>
        </div>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(i++)} />
      <button role="menuitem" class="tp-mrow" style={delay(i++)} disabled={!site.boostable} onClick={pick(() => act.newBoost(s))}>
        <span class="st-mcheck" /><Icon name="plus" /><span class="wb-pop-name">New Boost for this site</span>
      </button>
      </>}
    </>}
  </Popover>;
}

/** The panel's intents as the store's edits (boosting.rs Edit, as serde reads it). */
const TEXT = { name: 'Name', site: 'Site', css: 'Css', js: 'Js', font: 'Font' } as const;
const ACT = { enabled: 'Enabled', zap: 'Zap', done: 'Done', delete: 'Delete', close: 'Close' } as const;

/** The editor's dock: `.wb-boost`'s width and its margins. */
const DOCK = size.panel + 2 * chrome.inset;

/** TOP: the Boost editor at the page's right edge (`content`: the page's rect); the dock is its panel. */
export function BoostEditor({ store, draft, content, leaving, panel, onDone }: {
  store: Store; draft: BoostDraft; content: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const shown = useEntered() && !leaving;
  const edit = (e: object | string) => act.boostEdit(store.get(), e);
  return <div ref={panel} class={`wb-boost-dock${shown ? ' shown' : ''}`}
    style={{ left: content.x + Math.max(0, content.width - DOCK), top: content.y, width: Math.min(DOCK, content.width), height: content.height }}
    onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'transform') onDone(); }}>
    <BoostPanel draft={draft} shown
      onText={(field, text) => edit({ [TEXT[field]]: text })}
      onRuns={at => edit({ Runs: at })}
      onTint={tint => edit({ Tint: tint })}
      onAct={name => edit(ACT[name])} />
  </div>;
}
