// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A window's extension side panels, as panes of its split (engine/patches/extension-side-panel.patch). Chrome builds
// an extension's panel view (an ExtensionViewViews) for its hidden side panel; the hook gives it to ExtPanes, which
// keeps it as a child of the host view, over the pages and under the glass and TOP, and gives Chrome a stand-in. The
// store's row (extpanel.rs, reported from Chrome's entry showing and hiding) says which one shows, and the shell's pane
// says where (layout.content {panel}). A view lives as long as Chrome keeps its stand-in (Chrome's cache of the
// entry's view: dropped when the panel is closed for good), so a panel Chrome replaced and shows again is still there.
// Closing the pane is Chrome's SidePanelUI::Close.
//
// The same pane shows the docked DevTools of the page the window shows (engine/patches/devtools-pane.patch,
// devtools.rs): Chrome owns it (DevToolsWindow), ExtPanes shows its WebContents in a web view of its own, where the
// shell's pane says (layout.content {devtools}).

#ifndef WUBBLE_EXTPANEL_H_
#define WUBBLE_EXTPANEL_H_

#include <map>
#include <memory>
#include <string>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "wubble/edge_mask.h"
#include "wubble/glass.h"

class BrowserWindowInterface;
class Profile;

namespace content {
class WebContents;
}  // namespace content

namespace extensions {
class Extension;
}  // namespace extensions

namespace views {
class View;
}  // namespace views

namespace wubble {

class ExtPanes {
 public:
  // The panes go into `parent`, before its child `before` (the glass), for the store's window `window` of `profile`.
  ExtPanes(views::View* parent, views::View* before, Profile* profile, int window);
  ExtPanes(const ExtPanes&) = delete;
  ExtPanes& operator=(const ExtPanes&) = delete;
  ~ExtPanes();

  // g_wubble_panel_view: `view` is kept, hidden until Place; what Chrome shows in its place is returned.
  std::unique_ptr<views::View> Take(const extensions::Extension& extension, std::unique_ptr<views::View> view);
  // g_wubble_panel_shown: Chrome shows (`shown`) or is hiding `extension`'s entry: Action::ExtPanel.
  void Shown(const extensions::Extension& extension, bool shown);
  // Shows the view of extension `id` (none: empty) in `pane`, hides the others.
  void Place(const std::string& id, const Pane& pane);
  // Effect::CloseExtPanel: Chrome closes its side panel.
  static void Close(BrowserWindowInterface* browser);

  // g_wubble_devtools: Chrome docked, closed or undocked `inspected`'s DevTools: Action::DevTools.
  void Docked(content::WebContents* inspected);
  // Shows `devtools`, the docked DevTools of the page the window shows (none: null), in `pane`; whether a DevTools
  // shown went.
  bool Dock(content::WebContents* devtools, const Pane& pane);
  // Whether the focus is in one of the panes (a side panel or the docked DevTools).
  bool HasFocus() const;
  // Effect::LeaveDevTools: Chrome closes `inspected`'s docked DevTools, or moves it to a window of its own.
  static void Leave(content::WebContents* inspected, bool undock);

 private:
  struct Kept {
    raw_ptr<views::View> view;
    // Tells a stand-in's view from a newer one of the same extension.
    int serial;
    // The mask of its edges while a seam bows them.
    std::unique_ptr<EdgeMask> mask;
  };
  // `view` as a page of the MIDDLE layer, hidden until shown, under the glass.
  views::View* Keep(std::unique_ptr<views::View> view);
  // Shows `kept` in `pane` (none: an empty rect) or hides it.
  static void Show(Kept& kept, const Pane& pane);
  // Chrome let go of `id`'s stand-in number `serial`.
  void Drop(const std::string& id, int serial);

  raw_ptr<views::View> parent_;
  raw_ptr<views::View> before_;
  raw_ptr<Profile> profile_;
  const int window_;
  int serial_ = 0;
  std::map<std::string, Kept> kept_;
  // The docked DevTools' web view, made on first docking.
  Kept devtools_{.serial = 0};
  base::WeakPtrFactory<ExtPanes> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_EXTPANEL_H_
