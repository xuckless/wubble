// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Boosts in the shell, all of it the store's (wubble-core boosting.rs; model.ts State editor, site): the address field's
// site button and its Boost button (BOTTOM, ./chrome.tsx Address) open the site menu (Surface::SiteMenu) in TOP; its rows are
// 0.6.6's (tag v0.6.6, crates/wubble/src/host/boost.rs boost_entries: "Boosts for this site", each Boost's toggle and
// its "Edit", "New Boost for this site"). The editor (Surface::Boost; ./boost-panel.tsx) docks at the page's right
// edge; every change is a BoostEdit the store echoes back. SponsorBlock's skip shows in the window's toast
// (notices.rs) with Undo. The design has neither: the menu is the one popover (./popover.tsx), below its button.
// Their lives follow the store's phases (driven by ../overlay.tsx): in, they report their panels (`onDone`); out, they
// say so.
// The site menu has 0.6.6's other site rows too (crates/wubble/src/menu.rs): first Chrome's page info, the row saying how
// the page is reached (./site.ts securityOf), then above the Boosts, the page's location-bar
// icons (Chrome's, ./prompt.tsx KINDS: what each says, its acts, Chrome's site settings), the content blocker (uBlock
// Origin's action: its count, and its popup, where blocking on the site is turned off) and the page theme for the site
// (pagetools.rs Tool::Theme, the row checked as the store has it; page_theme_entries).
import type { RefObject } from 'preact';
import { request } from '../bridge';
import { tipOf, useEntered, useGone } from './notices';
import { chrome, size } from '../core/tokens';
import { BoostPanel, type BoostDraft } from './boost-panel';
import { Icon } from './icons';
import { act, current, dispatch, type Store } from './model';
import { Popover, type Rect } from './popover';
import { actions } from './extensions';
import { glyphOf, KINDS } from './prompt';
import { pageInfo, securityOf } from './site';

/** uBlock Origin, the blocker wubble ships (Helium's components/helium_services/extension_ids.h). */
const BLOCKER = 'blockjmkbacgjkknlgpkjjiijinjdanf';
/** The page theme's choices for a site (pagetheme.rs PageTheme), as Settings words them. */
const THEMES = [['auto', 'Auto'], ['dark', 'Dark'], ['light', 'Light']] as const;

/** TOP: the site menu, opened from the address field's site button, a badge or Boost (`anchor`). A pick closes it. A
 *  private window has it too, without the Boosts' rows: its store refuses their toggles and editor (the table is its
 *  profile's). */
export function SiteMenu({ store, anchor, leaving, panel, onDone }: {
  store: Store; anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const s = store.state.value;
  const pick = (run: () => unknown) => () => { run(); request('overlay.close', { surface: 'SiteMenu' }); };
  const site = s.site ?? { boosts: [], boostable: false, boosting: true, theme: null };
  const blocker = actions.value.find(a => a.id === BLOCKER);
  const siteAct = (act: string) => pick(() => dispatch({ type: 'SiteAct', window: s.window, act }));
  const security = securityOf(current(s).tab?.url);
  let i = 0;
  return <Popover surface="SiteMenu" label="This site" anchor={anchor} leaving={leaving} panel={panel} onDone={onDone}>
    {delay => <>
      <button role="menuitem" class="tp-mrow" data-security={security.kind} style={delay(i++)} onClick={pick(pageInfo)}>
        <Icon name={security.icon} /><span class="wb-pop-name">{security.says}</span>
      </button>
      <div class="wb-mrule" aria-hidden="true" style={delay(i++)} />
      {s.indicators.length > 0 && <>
        {s.indicators.flatMap(ind => [
          <div key={ind.kind} class="tp-mrow" style={delay(i++)}><Icon name={glyphOf(ind.kind)} /><span class="wb-pop-name" {...tipOf(ind.tip)}>{ind.tip}</span></div>,
          ...(KINDS[ind.kind]?.acts ?? []).map(([label, act]) => <button key={act} role="menuitem" class="tp-mrow" style={delay(i++)} onClick={siteAct(act)}>
            <span class="st-mcheck" /><span class="wb-pop-name">{label}</span>
          </button>),
        ])}
        <button role="menuitem" class="tp-mrow" style={delay(i++)} onClick={siteAct('SiteSettings')}>
          <Icon name="settings" /><span class="wb-pop-name">Site settings</span>
        </button>
        <div class="wb-mrule" aria-hidden="true" style={delay(i++)} />
      </>}
      {blocker && <>
        <button role="menuitem" class="tp-mrow" style={delay(i++)} {...tipOf(blocker.title || blocker.name)}
          onClick={pick(() => request('extensions.run', { id: BLOCKER, rect: anchor }))}>
          <Icon name="shield" /><span class="wb-pop-name">{blocker.badge ? `Blocked on this page: ${blocker.badge}` : 'Content blocker'}</span>
        </button>
        <div class="wb-mrule" aria-hidden="true" style={delay(i++)} />
      </>}
      {site.theme && <>
        <div class="tp-mrow wb-pop-head" style={delay(i++)}>Page theme for this site</div>
        {THEMES.map(([theme, label]) => <button key={theme} role="menuitemradio" aria-checked={site.theme === theme} class="tp-mrow" style={delay(i++)}
          onClick={pick(() => act.tool(s, { Theme: theme }))}>
          <span class="st-mcheck">{site.theme === theme && <Icon name="check" />}</span><span class="wb-pop-name">{label}</span>
        </button>)}
        <div class="wb-mrule" aria-hidden="true" style={delay(i++)} />
      </>}
      {/* a private window's store refuses the Boosts: their rows only go */}
      {!s.private && <>
      <div class="tp-mrow wb-pop-head" style={delay(i++)}>Boosts for this site</div>
      <div class="wb-pop-list">
        {site.boosts.map(b => <div key={b.id} class="tp-mrow wb-ext-row" style={delay(i++)}>
          <button role="menuitemcheckbox" aria-checked={b.enabled} class={`wb-ext-run${site.boosting ? '' : ' wb-ext-off'}`}
            disabled={!site.boosting} onClick={pick(() => act.toggleBoost(s, b.id))}>
            <span class="st-mcheck">{b.enabled && <Icon name="check" />}</span><span class="wb-pop-name">{b.name}</span>
          </button>
          <button class="wb-ib wb-press" aria-label={`Edit “${b.name}”`} {...tipOf(`Edit “${b.name}”`)} onClick={pick(() => act.editBoost(s, b.id))}>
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
  useGone(panel, leaving, onDone);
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
