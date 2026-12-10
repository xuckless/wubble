// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The page tools' host half (wubble-core pagetools.rs: reader mode, link hints, screenshots, per-site dark mode, the
// click guard). A tab's PageTools tells the store that its page started and loaded, and measures what a press went
// down on for the click guard; the store's page tool effects run here, a function each (store.cc kEffects); the click
// guard and the page theme reach into Chrome through page_hooks.h.
//
// The page scripts run in Chrome's internal isolated world (page_script.h). Screenshots of what the view shows and of
// a region of it are the page's compositor frame (RenderWidgetHostView::CopyFromSurface); the whole page goes through
// DevTools (Page.captureScreenshot with captureBeyondViewport), as wubble 0.6.6 took every shot: Chrome has no other
// way to paint beyond the viewport. The image waits here, one per window, until the store says to save it.
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/host/builtins.rs: the reader's, hints' and screenshot's
// effects; crates/wubble/src/host/shot.rs: the file and the clipboard), the owner's own.
#ifndef WUBBLE_PAGE_TOOLS_H_
#define WUBBLE_PAGE_TOOLS_H_

#include <string>
#include <string_view>


#include "base/memory/raw_ptr.h"
#include "base/memory/raw_ref.h"
#include "base/values.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/web_contents_observer.h"

class Profile;

namespace wubble {

class Store;

class PageTools : public content::WebContentsObserver, public content::RenderWidgetHost::InputEventObserver {
 public:
  // The page tools of tab `tab` (its handle), into `store`.
  PageTools(content::WebContents* contents, int tab, Store& store);
  PageTools(const PageTools&) = delete;
  PageTools& operator=(const PageTools&) = delete;
  ~PageTools() override;

  // The effects (action.rs Effect), on the tab's page `contents`, tab `tab` of window `window`:
  // ReaderScript and HintScript {call}: a reader or link hints script (`effect`; pagetools.rs ReaderCall, HintCall, as
  // serde writes them), reported as Action::Reader, Hints and HintTargets.
  static void Script(std::string_view effect, content::WebContents* contents, int tab, const base::Value& call);
  // HintClick {x, y}: a real click at this viewport point, CSS px.
  static void Click(content::WebContents* contents, double x, double y);
  // OpenLink {url}: the page's link in a new tab, as the page's own link would open it.
  static void OpenLink(content::WebContents* contents, const std::string& url);
  // Capture {capture}: shot.rs Capture; held for the window, reported as Action::Shot.
  static void Capture(content::WebContents* contents, int window, int tab, const base::Value& capture);
  // SaveShot {output}: the window's image to `profile`'s Downloads and the clipboard, as shot.rs ShotOutput says, named
  // after the page's `title`.
  static void Save(Profile* profile, const std::u16string& title, int window, int tab, std::string_view output);
  // PageTheme: Chrome computes the page's web preferences again, its theme among them (page_hooks.h).
  static void Retheme(content::WebContents* contents);
  // SamplePageColour: the colour of tab `tab`'s page, reported as Action::PageColour: its theme-color, else the commonest
  // colour of its top row of pixels (Phi's page colour, sampled as its detector does: the top of the page); none on an
  // error page or a page not on screen (nothing to copy).
  static void SampleColour(content::WebContents* contents, int tab);

  // Sets the click guard's and the page theme's hooks (page_hooks.h); once, as wubble starts.
  static void Hook();

 private:
  void Observe(content::RenderWidgetHost* widget);
  // Whether the store's link hints show over this tab (Session::pagetools.hints).
  bool Hinting() const;

  // content::WebContentsObserver:
  void PrimaryPageChanged(content::Page& page) override;
  void DocumentOnLoadCompletedInPrimaryMainFrame() override;
  void RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) override;
  void RenderFrameDeleted(content::RenderFrameHost* host) override;
  // content::RenderWidgetHost::InputEventObserver (the page's main frame):
  void OnInputEvent(const content::RenderWidgetHost& widget,
                    const blink::WebInputEvent& event,
                    input::InputEventSource source) override;

  const int tab_;
  raw_ref<Store> store_;
  raw_ptr<content::RenderWidgetHost> widget_ = nullptr;
};

}  // namespace wubble

#endif  // WUBBLE_PAGE_TOOLS_H_
