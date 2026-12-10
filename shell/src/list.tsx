// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The list pages' entry (list.html): one document for chrome://wubble-history/ and the other hosts //wubble/webui.cc
// serves it at, the page picked by the host it loaded on. Mounted as settings.tsx mounts the settings page.
import './core/type.css';
import './core/wubble.css';
import type { ComponentType } from 'preact';
import { render } from 'preact';
import { squeeze } from './core/squeeze';
import { tokenCss } from './core/tokens';
import { Scroller } from './browser/scroller';
import { pageOf, type PageId } from './browser/model';
import { HistoryPage } from './pages/history';
import { BookmarksPage } from './pages/bookmarks';
import { DownloadsPage } from './pages/downloads';
import { PasswordsPage } from './pages/passwords';
import { ArchivePage } from './pages/archive';
import { TasksPage } from './pages/tasks';
import { AgentsPage } from './pages/agents';

const PAGES: Partial<Record<PageId, ComponentType>> = {
  history: HistoryPage, bookmarks: BookmarksPage, downloads: DownloadsPage, passwords: PasswordsPage, archive: ArchivePage,
  tasks: TasksPage, agent: AgentsPage,
};

const Page = PAGES[pageOf(location.href)!];
const host = document.body;
host.className = 'wb';
host.style.cssText = tokenCss();
if (Page) render(<div class="st-scroll"><Scroller><Page /></Scroller></div>, host);
squeeze(host);
