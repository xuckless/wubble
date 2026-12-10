// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A window's extension actions, for the shell's strip: Chrome's own model of its toolbar's actions
// (ExtensionsToolbarViewModel, owned by the hidden toolbar's ExtensionsToolbarDesktop), each with what the toolbar
// button shows on the active page: its icon (a PNG data: URL; the badge is not drawn into it), its badge text and
// colours, its title, whether it is enabled there, and whether it is pinned. A burst of changes (a blocker counting
// on its badge) goes out once, and only when the list changed. Clicks run through the same model, so a popup opens as
// from the toolbar (anchored by the host, engine/patches/extension-popup.patch) and an action without one runs.
//
// And the profile's installed extensions, for Settings > Extensions (InstalledExtensions, its extensions.* ops in
// pages.cc): Chrome's own registry, prefs and installers do the work, so a change applies at once, as on
// chrome://extensions. Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/host/extensions.rs and
// crates/wubble-core/src/extensions/shell.rs), the owner's own: there the list and its changes were wubble's, applied at
// the next start.

#ifndef WUBBLE_EXTENSIONS_H_
#define WUBBLE_EXTENSIONS_H_

#include <map>
#include <memory>
#include <string>
#include <utility>

#include "base/callback_list.h"
#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/supports_user_data.h"
#include "base/types/expected.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "chrome/browser/ui/extensions/extensions_toolbar_view_model.h"
#include "chrome/browser/extensions/extension_uninstall_dialog.h"
#include "extensions/browser/extension_action_icon_factory.h"
#include "extensions/browser/extension_registry_observer.h"
#include "ui/shell_dialogs/select_file_dialog.h"
#include "ui/views/view_observer.h"

class BrowserWindowInterface;
class ExtensionsToolbarDesktop;
class Profile;

namespace ui {
class MenuModel;
}  // namespace ui

namespace wubble {

class ExtensionsStrip : public ExtensionsToolbarViewModel::Observer,
                        public extensions::ExtensionActionIconFactory::Observer,
                        public views::ViewObserver {
 public:
  // The model of `toolbar`, followed until the toolbar goes. `scale`: the window's device scale factor, for the
  // icons. `emit` gets each new list (List()).
  ExtensionsStrip(BrowserWindowInterface* browser,
                  ExtensionsToolbarDesktop* toolbar,
                  base::RepeatingCallback<float()> scale,
                  base::RepeatingCallback<void(base::Value)> emit);
  ExtensionsStrip(const ExtensionsStrip&) = delete;
  ExtensionsStrip& operator=(const ExtensionsStrip&) = delete;
  ~ExtensionsStrip() override;

  // [{id, name, title, icon, badge, badgeColor, badgeBackground, enabled, pinned}], pinned ones first in their order,
  // then the rest by name. Colours are CSS, empty for Chrome's defaults.
  base::Value List();
  // A click on action `id`: its popup, or its click event when it has none.
  bool Run(const std::string& id);
  // Pins action `id` to the strip, or unpins it (the extensions popover's pin).
  bool Pin(const std::string& id, bool pinned);
  // Chrome's menu of action `id` as its row in Chrome's extensions menu has it (pin, site access, options, removal),
  // or null: the action's model, made again each time.
  ui::MenuModel* Menu(const std::string& id);

 private:
  // Something changed: one List() goes out after the current task.
  void Changed();
  void Send();
  // The icon of action `id` (`extension`'s `action`) on tab `tab` as a data: URL, encoded again only when its
  // pixels changed.
  std::string IconOf(const std::string& id,
                     const extensions::Extension* extension,
                     extensions::ExtensionAction* action,
                     int tab);

  // ExtensionsToolbarViewModel::Observer:
  void OnActionsInitialized() override;
  void OnActionAdded(const ToolbarActionsModel::ActionId& action_id) override;
  void OnActionRemoved(const ToolbarActionsModel::ActionId& action_id) override;
  void OnActionUpdated(const ToolbarActionsModel::ActionId& action_id) override;
  void OnPinnedActionsChanged() override;
  void OnActiveWebContentsChanged(bool is_same_document, content::WebContents* web_contents) override;
  // extensions::ExtensionActionIconFactory::Observer (an icon finished loading):
  void OnIconUpdated() override;
  // views::ViewObserver (the toolbar, which owns the model):
  void OnViewIsDeleting(views::View* observed_view) override;

  raw_ptr<BrowserWindowInterface> browser_;
  // Null once the toolbar goes.
  raw_ptr<ExtensionsToolbarViewModel> model_;
  base::RepeatingCallback<float()> scale_;
  base::RepeatingCallback<void(base::Value)> emit_;
  // Per action: its icon factory, and its icon as last encoded (the bitmap's generation, the data: URL).
  std::map<std::string, std::unique_ptr<extensions::ExtensionActionIconFactory>> icons_;
  std::map<std::string, std::pair<uint32_t, std::string>> encoded_;
  base::OneShotTimer send_;
  base::Value sent_;
  base::ScopedObservation<ExtensionsToolbarViewModel, ExtensionsToolbarViewModel::Observer> observation_{this};
  base::ScopedObservation<views::View, views::ViewObserver> toolbar_observation_{this};
};

// The profile's installed extensions as Settings shows them, and the user's changes to them through Chrome.
class InstalledExtensions : public base::SupportsUserData::Data,
                            public extensions::ExtensionRegistryObserver,
                            public extensions::ExtensionUninstallDialog::Delegate,
                            public ui::SelectFileDialog::Listener {
 public:
  using Result = base::expected<void, std::string>;

  static InstalledExtensions& Of(Profile* profile);

  explicit InstalledExtensions(Profile* profile);
  InstalledExtensions(const InstalledExtensions&) = delete;
  InstalledExtensions& operator=(const InstalledExtensions&) = delete;
  ~InstalledExtensions() override;

  // {list: [{id, name, version, permissions: [text], options, enabled, private, canPrivate, locked}], notice}: those
  // Chrome's own page lists, by name; `permissions` are Chrome's warnings for what each may do; `locked`: a policy
  // keeps it as it is; `notice`: how the last install from Settings went.
  base::Value Status() const;
  base::CallbackListSubscription Subscribe(base::RepeatingClosure changed) {
    return listeners_.Add(std::move(changed));
  }

  Result Enable(const std::string& id, bool on);
  // "Allow in private windows" (Chrome's "Allow in Incognito").
  Result Private(const std::string& id, bool on);
  // Chrome's confirmation, over `contents`' window, then the uninstall.
  Result Remove(const std::string& id, content::WebContents* contents);
  // Its options page, in a tab of `browser`.
  Result Options(const std::string& id, BrowserWindowInterface* browser);
  // Chrome's file chooser for a .crx file (`picker` "file": Chrome's install dialog asks next) or an unpacked folder
  // ("folder").
  Result Install(std::string_view picker, content::WebContents* contents);

 private:
  const extensions::Extension* Find(const std::string& id) const;
  void Changed();

  // extensions::ExtensionRegistryObserver:
  void OnExtensionLoaded(content::BrowserContext* context, const extensions::Extension* extension) override;
  void OnExtensionUnloaded(content::BrowserContext* context,
                           const extensions::Extension* extension,
                           extensions::UnloadedExtensionReason reason) override;
  void OnExtensionUninstalled(content::BrowserContext* context,
                              const extensions::Extension* extension,
                              extensions::UninstallReason reason) override;
  void OnShutdown(extensions::ExtensionRegistry* registry) override;
  // extensions::ExtensionUninstallDialog::Delegate:
  void OnExtensionUninstallDialogClosed(bool did_start_uninstall, const std::u16string& error) override;
  // ui::SelectFileDialog::Listener:
  void FileSelected(const ui::SelectedFileInfo& file, int index) override;
  void FileSelectionCanceled() override;

  raw_ptr<Profile> profile_;
  std::string notice_;
  // The pick's kind while the chooser is open ("file", "folder").
  std::string picking_;
  // The Settings page that asked, which Chrome's install dialog goes over.
  base::WeakPtr<content::WebContents> chooser_;
  scoped_refptr<ui::SelectFileDialog> dialog_;
  std::unique_ptr<extensions::ExtensionUninstallDialog> uninstall_;
  base::RepeatingClosureList listeners_;
  base::ScopedObservation<extensions::ExtensionRegistry, extensions::ExtensionRegistryObserver> registry_{this};
  base::WeakPtrFactory<InstalledExtensions> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_EXTENSIONS_H_
