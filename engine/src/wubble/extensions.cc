// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/extensions.h"

#include <algorithm>
#include <vector>

#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/extensions/extension_context_menu_model.h"
#include "chrome/browser/extensions/extension_install_prompt.h"
#include "chrome/browser/extensions/extension_tab_util.h"
#include "chrome/browser/extensions/extension_util.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/toolbar/toolbar_actions_model.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/extensions/extension_action_view_model.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/toolbar/toolbar_action_view_model.h"
#include "chrome/browser/ui/views/extensions/extensions_toolbar_desktop.h"
#include "components/sessions/content/session_tab_helper.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/crx_installer.h"
#include "extensions/browser/disable_reason.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_registrar.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/extension_system.h"
#include "extensions/browser/extension_util.h"
#include "extensions/browser/install_prompt_data.h"
#include "extensions/browser/management_policy.h"
#include "extensions/browser/ui_util.h"
#include "extensions/browser/uninstall_reason.h"
#include "extensions/browser/unpacked_installer.h"
#include "extensions/common/extension.h"
#include "extensions/common/manifest_handlers/options_page_info.h"
#include "extensions/common/permissions/permission_message.h"
#include "extensions/common/permissions/permissions_data.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/base/webui/web_ui_util.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"
#include "ui/shell_dialogs/selected_file_info.h"
#include "wubble/import.h"

namespace wubble {

namespace {

// A badge colour as CSS; empty when the extension set none (Chrome's default is the shell's then). Opaque, as Chrome
// draws it (IconWithBadgeImageSource).
std::string Css(SkColor color) {
  return SkColorGetA(color) == SK_AlphaTRANSPARENT
             ? std::string()
             : base::StringPrintf("#%02x%02x%02x", SkColorGetR(color), SkColorGetG(color), SkColorGetB(color));
}

const char kInstalledKey[] = "wubble.extensions";

// The two ways to install from Settings: Chrome's chooser of each kind, and what it does with the pick.
struct Picker {
  std::string_view id;
  ui::SelectFileDialog::Type type;
  std::u16string_view title;
  const base::FilePath::CharType* extension;
};
constexpr Picker kPickers[] = {
    {"file", ui::SelectFileDialog::SELECT_OPEN_FILE, u"Choose an extension (.crx)", FILE_PATH_LITERAL("crx")},
    {"folder", ui::SelectFileDialog::SELECT_FOLDER, u"Choose an unpacked extension's folder", nullptr},
};

}  // namespace

ExtensionsStrip::ExtensionsStrip(BrowserWindowInterface* browser,
                                 ExtensionsToolbarDesktop* toolbar,
                                 base::RepeatingCallback<float()> scale,
                                 base::RepeatingCallback<void(base::Value)> emit)
    : browser_(browser),
      model_(toolbar->GetToolbarViewModel()),
      scale_(std::move(scale)),
      emit_(std::move(emit)) {
  observation_.Observe(model_.get());
  toolbar_observation_.Observe(toolbar);
}

ExtensionsStrip::~ExtensionsStrip() = default;

base::Value ExtensionsStrip::List() {
  base::ListValue list;
  content::WebContents* contents = browser_->GetTabStripModel()->GetActiveWebContents();
  if (!model_ || !model_->AreActionsInitialized() || !contents) {
    return base::Value(std::move(list));
  }
  const int tab = sessions::SessionTabHelper::IdForTab(contents).id();
  const base::span<const ToolbarActionsModel::ActionId> pinned = model_->GetPinnedActionIds();
  std::vector<ToolbarActionsModel::ActionId> order(pinned.begin(), pinned.end());
  for (const ToolbarActionsModel::ActionId& id : model_->GetAllActionIds()) {
    if (!std::ranges::contains(pinned, id)) {
      order.push_back(id);
    }
  }
  for (const ToolbarActionsModel::ActionId& id : order) {
    auto* view = static_cast<ExtensionActionViewModel*>(model_->GetActionModelForId(id));
    const extensions::Extension* extension = view ? view->GetExtension() : nullptr;
    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(browser_->GetProfile())->GetExtensionAction(*extension)
                  : nullptr;
    if (!action) {
      continue;
    }
    list.Append(base::DictValue()
                    .Set("id", id)
                    .Set("name", view->GetActionName())
                    .Set("title", view->GetTooltip(contents))
                    .Set("icon", IconOf(id, extension, action, tab))
                    .Set("badge", action->GetDisplayBadgeText(tab))
                    .Set("badgeColor", Css(action->GetBadgeTextColor(tab)))
                    .Set("badgeBackground", Css(action->GetBadgeBackgroundColor(tab)))
                    .Set("enabled", view->IsEnabled(contents))
                    .Set("pinned", std::ranges::contains(pinned, id)));
  }
  return base::Value(std::move(list));
}

bool ExtensionsStrip::Run(const std::string& id) {
  if (!model_ || !model_->GetActionModelForId(id)) {
    return false;
  }
  model_->ExecuteUserAction(id, ToolbarActionViewModel::InvocationSource::kToolbarButton);
  return true;
}

bool ExtensionsStrip::Pin(const std::string& id, bool pinned) {
  ToolbarActionsModel* actions = ToolbarActionsModel::Get(browser_->GetProfile());
  if (!model_ || !model_->GetActionModelForId(id) || !actions) {
    return false;
  }
  actions->SetActionVisibility(id, pinned);
  return true;
}

ui::MenuModel* ExtensionsStrip::Menu(const std::string& id) {
  ToolbarActionViewModel* action = model_ ? model_->GetActionModelForId(id) : nullptr;
  return action ? action->GetContextMenu(extensions::ExtensionContextMenuModel::ContextMenuSource::kMenuItem) : nullptr;
}

void ExtensionsStrip::Changed() {
  if (!send_.IsRunning()) {
    send_.Start(FROM_HERE, base::TimeDelta(), base::BindOnce(&ExtensionsStrip::Send, base::Unretained(this)));
  }
}

void ExtensionsStrip::Send() {
  base::Value list = List();
  if (list == sent_) {
    return;
  }
  sent_ = list.Clone();
  emit_.Run(std::move(list));
}

std::string ExtensionsStrip::IconOf(const std::string& id,
                                    const extensions::Extension* extension,
                                    extensions::ExtensionAction* action,
                                    int tab) {
  std::unique_ptr<extensions::ExtensionActionIconFactory>& factory = icons_[id];
  if (!factory) {
    factory = std::make_unique<extensions::ExtensionActionIconFactory>(extension, action, this);
  }
  const gfx::Image image = factory->GetIcon(tab);
  const SkBitmap bitmap = image.IsEmpty() ? SkBitmap() : image.AsImageSkia().GetRepresentation(scale_.Run()).GetBitmap();
  if (bitmap.drawsNothing()) {
    return std::string();
  }
  auto& [generation, url] = encoded_[id];
  if (url.empty() || generation != bitmap.getGenerationID()) {
    generation = bitmap.getGenerationID();
    url = webui::GetBitmapDataUrl(bitmap);
  }
  return url;
}

void ExtensionsStrip::OnActionsInitialized() {
  Changed();
}

void ExtensionsStrip::OnActionAdded(const ToolbarActionsModel::ActionId& action_id) {
  Changed();
}

void ExtensionsStrip::OnActionRemoved(const ToolbarActionsModel::ActionId& action_id) {
  icons_.erase(action_id);
  encoded_.erase(action_id);
  Changed();
}

void ExtensionsStrip::OnActionUpdated(const ToolbarActionsModel::ActionId& action_id) {
  Changed();
}

void ExtensionsStrip::OnPinnedActionsChanged() {
  Changed();
}

void ExtensionsStrip::OnActiveWebContentsChanged(bool is_same_document, content::WebContents* web_contents) {
  Changed();
}

void ExtensionsStrip::OnIconUpdated() {
  Changed();
}

void ExtensionsStrip::OnViewIsDeleting(views::View* observed_view) {
  send_.Stop();
  icons_.clear();
  observation_.Reset();
  toolbar_observation_.Reset();
  model_ = nullptr;
}

InstalledExtensions& InstalledExtensions::Of(Profile* profile) {
  if (auto* found = static_cast<InstalledExtensions*>(profile->GetUserData(kInstalledKey))) {
    return *found;
  }
  auto owned = std::make_unique<InstalledExtensions>(profile);
  InstalledExtensions& made = *owned;
  profile->SetUserData(kInstalledKey, std::move(owned));
  return made;
}

InstalledExtensions::InstalledExtensions(Profile* profile) : profile_(profile) {
  registry_.Observe(extensions::ExtensionRegistry::Get(profile));
}

InstalledExtensions::~InstalledExtensions() {
  if (dialog_) {
    dialog_->ListenerDestroyed();
  }
}

base::Value InstalledExtensions::Status() const {
  const extensions::ExtensionRegistry* registry = extensions::ExtensionRegistry::Get(profile_);
  extensions::ManagementPolicy* policy = extensions::ExtensionSystem::Get(profile_)->management_policy();
  std::vector<scoped_refptr<const extensions::Extension>> shown;
  for (const scoped_refptr<const extensions::Extension>& extension : registry->GenerateInstalledExtensionsSet()) {
    if (extensions::ui_util::ShouldDisplayInExtensionSettings(*extension)) {
      shown.push_back(extension);
    }
  }
  std::ranges::sort(shown, {}, [](const auto& extension) { return extension->name(); });
  base::ListValue list;
  for (const scoped_refptr<const extensions::Extension>& extension : shown) {
    base::ListValue permissions;
    for (const extensions::PermissionMessage& message : extension->permissions_data()->GetPermissionMessages()) {
      permissions.Append(message.message());
    }
    const bool enabled = registry->enabled_extensions().Contains(extension->id());
    list.Append(base::DictValue()
                    .Set("id", extension->id())
                    .Set("name", extension->name())
                    .Set("version", extension->VersionString())
                    .Set("permissions", std::move(permissions))
                    .Set("options", extensions::OptionsPageInfo::HasOptionsPage(extension.get()))
                    .Set("enabled", enabled)
                    .Set("private", extensions::util::IsIncognitoEnabled(extension->id(), profile_))
                    .Set("canPrivate", extensions::util::CanBeIncognitoEnabled(extension.get()))
                    .Set("locked", !policy->UserMayModifySettings(extension.get(), nullptr) ||
                                       (enabled && policy->MustRemainEnabled(extension.get(), nullptr))));
  }
  return base::Value(base::DictValue().Set("list", std::move(list)).Set("notice", notice_));
}

const extensions::Extension* InstalledExtensions::Find(const std::string& id) const {
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(profile_)->GetInstalledExtension(id);
  return extension && extensions::ui_util::ShouldDisplayInExtensionSettings(*extension) ? extension : nullptr;
}

InstalledExtensions::Result InstalledExtensions::Enable(const std::string& id, bool on) {
  const extensions::Extension* extension = Find(id);
  extensions::ManagementPolicy* policy = extensions::ExtensionSystem::Get(profile_)->management_policy();
  if (!extension || !policy->UserMayModifySettings(extension, nullptr) ||
      (!on && policy->MustRemainEnabled(extension, nullptr))) {
    return base::unexpected("not one the user may change");
  }
  extensions::ExtensionRegistrar* registrar = extensions::ExtensionRegistrar::Get(profile_);
  if (on) {
    registrar->EnableExtension(id);
  } else {
    registrar->DisableExtension(id, {extensions::disable_reason::DISABLE_USER_ACTION});
  }
  Changed();
  return base::ok();
}

InstalledExtensions::Result InstalledExtensions::Private(const std::string& id, bool on) {
  const extensions::Extension* extension = Find(id);
  if (!extension || !extensions::util::CanBeIncognitoEnabled(extension)) {
    return base::unexpected("not one that runs in private windows");
  }
  extensions::util::SetIsIncognitoEnabled(id, profile_, on);
  Changed();
  return base::ok();
}

InstalledExtensions::Result InstalledExtensions::Remove(const std::string& id, content::WebContents* contents) {
  const extensions::Extension* extension = Find(id);
  if (!extension) {
    return base::unexpected("no such extension");
  }
  if (uninstall_) {
    return base::unexpected("already asking");
  }
  uninstall_ = extensions::ExtensionUninstallDialog::Create(profile_, contents->GetTopLevelNativeWindow(), this);
  uninstall_->ConfirmUninstall(extension, extensions::UNINSTALL_REASON_USER_INITIATED,
                               extensions::UNINSTALL_SOURCE_CHROME_EXTENSIONS_PAGE);
  return base::ok();
}

InstalledExtensions::Result InstalledExtensions::Options(const std::string& id, BrowserWindowInterface* browser) {
  const extensions::Extension* extension = Find(id);
  if (!extension || !browser || !extensions::ExtensionTabUtil::OpenOptionsPage(extension, browser)) {
    return base::unexpected("no options page");
  }
  return base::ok();
}

InstalledExtensions::Result InstalledExtensions::Install(std::string_view picker, content::WebContents* contents) {
  const auto* row = std::ranges::find(kPickers, picker, &Picker::id);
  if (row == std::end(kPickers)) {
    return base::unexpected("no such picker");
  }
  if (dialog_) {
    return base::unexpected("already choosing");
  }
  picking_ = std::string(row->id);
  chooser_ = contents->GetWeakPtr();
  std::vector<base::FilePath::StringType> extensions;
  if (row->extension) {
    extensions.push_back(row->extension);
  }
  dialog_ = ChooseFile(this, row->type, row->title, std::move(extensions), contents);
  return base::ok();
}

void InstalledExtensions::FileSelected(const ui::SelectedFileInfo& file, int) {
  dialog_ = nullptr;
  notice_.clear();
  // A .crx: Chrome's install dialog asks with the extension's permissions, as for one dropped on chrome://extensions
  // (DeveloperPrivateInstallDroppedFileFunction).
  if (picking_ == "file") {
    auto data = std::make_unique<extensions::InstallPromptData>(extensions::InstallPromptData::UNSET_PROMPT_TYPE);
    auto prompt = chooser_ ? std::make_unique<ExtensionInstallPrompt>(chooser_.get(), std::move(data))
                           : std::make_unique<ExtensionInstallPrompt>(profile_, gfx::NativeWindow(), std::move(data));
    scoped_refptr<extensions::CrxInstaller> installer = extensions::CrxInstaller::Create(profile_, std::move(prompt));
    installer->set_error_on_unsupported_requirements(true);
    installer->set_off_store_install_allow_reason(extensions::CrxInstaller::OffStoreInstallAllowedFromSettingsPage);
    installer->set_install_immediately(true);
    installer->InstallCrx(file.path());
    Changed();
    return;
  }
  // A folder loads as an unpacked extension, as chrome://extensions' "Load unpacked" does
  // (DeveloperPrivateLoadUnpackedFunction); the notice says how it went. That button is developer mode's, and Chrome
  // keeps an unpacked extension off outside it (ExtensionManagement::IsAllowedByUnpackedDeveloperModePolicy): loading
  // one from here turns developer mode on, as using the button does.
  profile_->GetPrefs()->SetBoolean(prefs::kExtensionsUIDeveloperMode, true);
  scoped_refptr<extensions::UnpackedInstaller> installer = extensions::UnpackedInstaller::Create(profile_);
  installer->set_be_noisy_on_failure(false);
  installer->set_completion_callback(base::BindOnce(
      [](base::WeakPtr<InstalledExtensions> self, const extensions::Extension* extension, const base::FilePath& path,
         const std::u16string& error) {
        if (self) {
          self->notice_ = extension ? "Installed " + extension->name() + "."
                                    : "Could not load " + path.BaseName().AsUTF8Unsafe() + ": " +
                                          base::UTF16ToUTF8(error);
          self->Changed();
        }
      },
      weak_factory_.GetWeakPtr()));
  installer->Load(file.path());
}

void InstalledExtensions::FileSelectionCanceled() {
  dialog_ = nullptr;
}

void InstalledExtensions::OnExtensionUninstallDialogClosed(bool did_start_uninstall, const std::u16string& error) {
  uninstall_.reset();
  if (!did_start_uninstall && !error.empty()) {
    notice_ = base::UTF16ToUTF8(error);
  }
  Changed();
}

void InstalledExtensions::Changed() {
  listeners_.Notify();
}

void InstalledExtensions::OnExtensionLoaded(content::BrowserContext*, const extensions::Extension*) {
  Changed();
}
void InstalledExtensions::OnExtensionUnloaded(content::BrowserContext*,
                                              const extensions::Extension*,
                                              extensions::UnloadedExtensionReason) {
  Changed();
}
void InstalledExtensions::OnExtensionUninstalled(content::BrowserContext*,
                                                 const extensions::Extension*,
                                                 extensions::UninstallReason) {
  Changed();
}
void InstalledExtensions::OnShutdown(extensions::ExtensionRegistry*) {
  registry_.Reset();
}

}  // namespace wubble
