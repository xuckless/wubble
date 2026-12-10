// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Profile import, for the Import section of wubble's Settings (chrome://wubble-settings, its import.* ops in pages.cc):
// the sources on this machine and the ones the user picks with Chrome's file chooser, and an import of the data the
// user chose from one of them. Nothing is looked for before Settings' Import section first comes into view (then only
// which profiles each browser has), nothing is imported before the user chooses it, and nothing leaves the machine.
// The store keeps when each source was last imported (Saved::imported), and Arc's spaces it took, so an Arc profile
// imported again adds only what is new.
//
// - Arc (StorableSidebar.json: one source per Arc profile): its spaces with their names, emoji and colours, pinned tabs,
//   folders, open tabs, Favorites and Air Traffic Control rules into the store (wubble-core arc.rs, Action::Import);
//   bookmarks and history of its Chromium profile beside it (User Data/<profile>) as a Chrome profile's. Arc runs on
//   macOS and Windows only, so its passwords (locked to that machine's Keychain or DPAPI) stay behind.
// - Chrome-family browsers and Firefox: Chrome's own importer (ImporterList finds them, ExternalProcessImporterHost and
//   ProfileWriter write bookmarks and history into Chrome's stores): Helium's tree carries Brave's Chrome-family
//   importer (chrome/browser/importer/chrome_importer_list.cc, chrome/utility/importer/chrome_importer.cc, MPL-2.0),
//   which this reuses. Passwords of a Chrome-family profile on this machine are read here (Login Data and Login Data
//   For Account, decrypted with the key Chromium's os_crypt keeps in the desktop keyring, or its fixed v10 key) into
//   Chrome's password store; a login saved here already keeps its password, as Chrome's CSV import does.
// - A bookmarks .html file: Chrome's importer.

#ifndef WUBBLE_IMPORT_H_
#define WUBBLE_IMPORT_H_

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "base/callback_list.h"
#include "base/files/file_path.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/supports_user_data.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "chrome/browser/importer/importer_progress_observer.h"
#include "components/password_manager/core/browser/password_store/password_store_consumer.h"
#include "components/user_data_importer/common/importer_data_types.h"
#include "ui/shell_dialogs/select_file_dialog.h"

class ExternalProcessImporterHost;
class ImporterList;
class Profile;

namespace content {
class WebContents;
}

namespace wubble {

// An import's steps, in this order: Chrome's importer, the passwords, then the store (every import: it records the
// source as imported, and takes Arc's sidebar when its spaces were chosen).
enum class ImportStep { kChrome, kPasswords, kStore };

// The passwords read from a source (import.cc).
struct Logins;

// One thing to import from, and how each of its parts comes in.
struct ImportSource {
  ImportSource();
  ImportSource(const ImportSource&);
  ImportSource& operator=(const ImportSource&);
  ~ImportSource();

  // Stable while it is listed, and the key of the store's record of imports: its path, and for Arc the profile folder.
  std::string id;
  // The browser ("Arc", "Google Chrome", "Firefox", "Bookmarks file") and its profile's name (or none).
  std::string name;
  std::string profile;
  // Where it is.
  base::FilePath path;
  // Chosen with the file chooser: kept when the machine is searched again.
  bool picked = false;
  // Arc: its sidebar, its routing file (or none) and the profile folder whose spaces these are.
  base::FilePath sidebar;
  base::FilePath routing;
  std::string arc_profile;
  // Why its spaces cannot come, when it has an Arc sidebar wubble cannot read.
  std::string_view no_spaces;
  // Bookmarks and history through Chrome's importer.
  std::optional<user_data_importer::SourceProfile> chrome;
  // Passwords: a Chrome-family profile's Login Data files (the profile's, the account's), and the keyring entries its
  // key may be under (in turn).
  std::vector<base::FilePath> logins;
  std::vector<std::string> keyring;
  // Why its passwords cannot come, when it has some wubble cannot read.
  std::string_view no_passwords;
};

// Opens Chrome's file chooser of `type` over `contents`' window, at the home folder, for `listener`; `extensions`
// filters a file pick (none: any file). Import's and Extensions' picks.
scoped_refptr<ui::SelectFileDialog> ChooseFile(ui::SelectFileDialog::Listener* listener,
                                               ui::SelectFileDialog::Type type,
                                               std::u16string_view title,
                                               std::vector<base::FilePath::StringType> extensions,
                                               content::WebContents* contents);

class ProfileImport : public base::SupportsUserData::Data,
                      public ui::SelectFileDialog::Listener,
                      public importer::ImporterProgressObserver,
                      public password_manager::PasswordStoreConsumer {
 public:
  static ProfileImport& Of(Profile* profile);

  explicit ProfileImport(Profile* profile);
  ProfileImport(const ProfileImport&) = delete;
  ProfileImport& operator=(const ProfileImport&) = delete;
  ~ProfileImport() override;

  // What Settings shows: {detection, sources: [{id, name, profile, path, picked, imported?, items: [{id, why?}]}],
  // notice, job: {phase, source: {name, profile}, step, report: [{item, ...}]}}; `imported` is when the store last
  // recorded an import from the source (ms since the Unix epoch).
  base::Value Status() const;
  // Runs `changed` after each change of the Status while the subscription lives.
  base::CallbackListSubscription Subscribe(base::RepeatingClosure changed) {
    return listeners_.Add(std::move(changed));
  }

  // Looks for sources on this machine (again; the picked ones stay).
  void Detect();
  // Opens Chrome's file chooser of kind `picker` (kPickers) over `contents`' window: what the pick holds joins the
  // sources.
  base::expected<void, std::string> Choose(std::string_view picker, content::WebContents* contents);
  // Imports `items` (ids of kItems) of the source with id `source`; `contents` hosts Chrome's dialog asking to close
  // Firefox.
  base::expected<void, std::string> Run(std::string_view source,
                                        const base::ListValue& items,
                                        content::WebContents* contents);
  // The store's answer to the import's Action::Import (Effect::Imported {source, report}).
  void Imported(const base::DictValue& effect);

 private:
  enum class Detection { kNone, kDetecting, kReady };
  enum class Phase { kIdle, kRunning, kDone };

  struct Job {
    Job();
    Job(Job&&);
    Job& operator=(Job&&);
    ~Job();
    Phase phase = Phase::kIdle;
    ImportSource source;
    // What Chrome's importer imports, and what of that it reported finished.
    uint16_t chrome_items = 0;
    uint16_t chrome_done = 0;
    // Whether Arc's spaces were chosen (the store step takes the sidebar).
    bool spaces = false;
    // The passwords step's logins, while it runs.
    std::unique_ptr<Logins> logins;
    // The step running, and those still to run.
    std::optional<ImportStep> step;
    std::vector<ImportStep> steps;
    // A row per item: {item, count, skipped, note} or {item, error}.
    base::ListValue report;
    base::WeakPtr<content::WebContents> contents;
  };

  void Detected(std::vector<ImportSource> found);
  void Picked(std::vector<ImportSource> found);
  // Runs the job's next step, or ends it.
  void Next();
  // Asks the store to record the import, with Arc's sidebar (`arc`, null without one); it answers with Imported.
  void Record(base::Value arc);
  void Changed();

  // ui::SelectFileDialog::Listener:
  void FileSelected(const ui::SelectedFileInfo& file, int index) override;
  void FileSelectionCanceled() override;
  // importer::ImporterProgressObserver:
  void ImportStarted() override {}
  void ImportItemStarted(user_data_importer::ImportItem item) override {}
  void ImportItemEnded(user_data_importer::ImportItem item) override;
  void ImportEnded() override;
  // password_manager::PasswordStoreConsumer: the profile's logins, before and after the import adds its own.
  void OnGetPasswordStoreResultsOrErrorFrom(
      password_manager::PasswordStoreInterface* store,
      base::expected<std::vector<password_manager::StoredCredential>, password_manager::PasswordStoreBackendError>
          results) override;

  raw_ptr<Profile> profile_;
  Detection detection_ = Detection::kNone;
  std::unique_ptr<ImporterList> list_;
  std::vector<ImportSource> sources_;
  // What the last pick held when it held nothing to import.
  std::string notice_;
  scoped_refptr<ui::SelectFileDialog> dialog_;
  Job job_;
  // Chrome's importer while it runs (it deletes itself when it ends).
  raw_ptr<ExternalProcessImporterHost> host_ = nullptr;
  base::RepeatingClosureList listeners_;
  base::WeakPtrFactory<ProfileImport> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_IMPORT_H_
