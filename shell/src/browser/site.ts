// Part of wubble, GPL-3.0-only.
//
// The address field's site icon is where Chrome's location icon would be: the host keeps a view on it (anchor.site),
// and Chrome's bubbles of that icon hang from it (page info, the zoom bubble); wubble's permission prompt (./prompt.tsx)
// hangs under it in TOP (the host's overlay state, siteIcon). A click on it opens
// Chrome's page info, as on Chrome's location icon (page.info; the command bar has it too). The design has no site
// control: the icon is the design's, the behaviour Chrome's. In the icon rail the address is a search button, which
// stands for it; while the sidebar is hidden there is none, and Chrome's bubbles keep their own place.
import { box, request } from '../bridge';

/** The site icon in the address field, or the rail's address button. */
export const SITE = '.wb-address-icon, .wb-rail-addr';

/** The site icon's box as last told. */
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
