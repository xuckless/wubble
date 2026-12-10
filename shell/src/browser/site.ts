// Part of wubble, GPL-3.0-only.
//
// The address field's site button is where Chrome's location icon would be: the host keeps a view on it (anchor.site),
// and Chrome's bubbles of that icon hang from it (page info, the zoom bubble); wubble's permission prompt (./prompt.tsx)
// hangs under it in TOP (the host's overlay state, siteIcon). A click on it opens the site menu (./boosts.tsx SiteMenu,
// Safari's and Arc's site controls), whose first row is Chrome's page info (page.info; the command bar has it too). The
// design has no site control: the icon is the design's, the behaviour Chrome's and the menu 0.6.6's. In the icon rail the
// address is a search button, which stands for it; while the sidebar is hidden there is none, and Chrome's bubbles keep
// their own place.
import { box, request } from '../bridge';
import type { State } from './model';

/** The site button in the address field, or the rail's address button. */
export const SITE = '.wb-address-site, .wb-rail-addr';

/** The site button's look by the page's scheme, and the site menu's page info row: its glyph and what it says. By scheme
 *  only (todo/ui-port-inventory.md E10): Chrome's security level shows in page info. */
const SECURITY = {
  secure: { icon: 'lock', says: 'Connection is secure' },
  plain: { icon: 'lockOpen', says: 'Not secure' },
  own: { icon: 'bubble', says: 'Site information' },
} as const;
export type Security = keyof typeof SECURITY;
export const securityOf = (url = '') => {
  const kind: Security = url.startsWith('https:') ? 'secure' : url.startsWith('http:') ? 'plain' : 'own';
  return { kind, ...SECURITY[kind] };
};

/** The site button's box as last told. */
let told = '';

/** Tells the host where the site icon under `sidebar` is now, when it moved or went (from the window's layout loop). */
export function followSite(sidebar: Element | null) {
  const icon = sidebar && !sidebar.closest('[inert]') ? sidebar.querySelector(SITE) : null;
  const args = icon ? { rect: box(icon).rect } : {};
  const key = JSON.stringify(args);
  if (key !== told) { told = key; request('anchor.site', args); }
}

/** Chrome's page info for the active page. */
export const pageInfo = () => request('page.info').catch(() => {});

/** The site menu (Surface::SiteMenu) under `el`, or closed while it is open: from the site button, a badge, Boost. */
export const toggleSiteMenu = (s: State, el: Element) => s.surfaces.SiteMenu
  ? request('overlay.close', { surface: 'SiteMenu' })
  : request('overlay.open', { surface: 'SiteMenu', anchor: box(el).rect });
