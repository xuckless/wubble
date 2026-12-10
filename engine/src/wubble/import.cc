// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Secret Service calls (OpenSession "plain", SearchItems by the `application` attribute, GetSecrets of every
// unlocked item found, so the default collection's is among them) and the key derivation (PBKDF2-HMAC-SHA1 of the secret, salt "saltysalt", one round, 128 bits; v10 from "peanuts"; AES-128-CBC
// with an IV of 16 spaces) follow Chromium's os_crypt
// (components/os_crypt/async/browser/freedesktop_secret_key_provider.cc and posix_key_provider.cc, BSD-3-Clause), here
// to read another browser's key instead of making our own. Logins that clash with ones saved here are kept as they are,
// as Chrome's CSV import (components/password_manager/core/browser/import/password_importer.cc,
// GetConflictingCredential: the same site and username with another password) does.

#include "wubble/import.h"

#include <algorithm>
#include <array>
#include <iterator>
#include <map>
#include <memory>
#include <set>
#include <tuple>
#include <utility>

#include "base/containers/span.h"
#include "base/environment.h"
#include "base/files/file_enumerator.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/strings/strcat.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/importer/external_process_importer_host.h"
#include "chrome/browser/importer/importer_list.h"
#include "chrome/browser/importer/profile_writer.h"
#include "chrome/browser/password_manager/factories/profile_password_store_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/select_file_policy/chrome_select_file_policy.h"
#include "chrome/common/importer/chrome_importer_utils.h"
#include "chrome/common/importer/scoped_copy_file.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/password_manager/core/browser/password_form.h"
#include "components/password_manager/core/browser/password_store/password_form_converters.h"
#include "components/password_manager/core/browser/password_store/password_store_interface.h"
#include "components/user_data_importer/common/importer_type.h"
#include "content/public/browser/web_contents.h"
#include "crypto/aes_cbc.h"
#include "crypto/secure_util.h"
#include "dbus/bus.h"
#include "dbus/message.h"
#include "dbus/object_path.h"
#include "dbus/object_proxy.h"
#include "sql/database.h"
#include "sql/statement.h"
#include "third_party/boringssl/src/include/openssl/evp.h"
#include "ui/shell_dialogs/selected_file_info.h"
#include "url/gurl.h"
#include "url/scheme_host_port.h"
#include "wubble/store.h"

namespace wubble {

namespace {

namespace udi = user_data_importer;

const char kImportKey[] = "wubble-import";

// A sidebar past this is no Arc sidebar (a large one is a few MB).
constexpr size_t kMaxSidebar = 64 * 1024 * 1024;

constexpr std::string_view kArcPasswords =
    "Arc keeps them locked to the Mac or PC it ran on. Export them from Arc as a CSV file, then import that in "
    "Passwords.";
constexpr std::string_view kFirefoxPasswords =
    "Export them from Firefox as a CSV file, then import that in Passwords.";
constexpr std::string_view kArcUnreadable =
    "Its StorableSidebar.json holds no spaces Wubble can read: it is damaged, or not Arc's.";

// What can be imported, each with its step, whether a source has it and why not. A new kind of data is a row here.
struct Item {
  std::string_view id;
  // The step that imports it, and its bit for Chrome's importer (kChrome).
  ImportStep step;
  uint16_t chrome;
  bool (*offered)(const ImportSource& source);
  // Why a source that has it cannot give it (shown when not empty), or null.
  std::string_view ImportSource::* why;
};
constexpr Item kItems[] = {
    {"spaces", ImportStep::kStore, udi::NONE, [](const ImportSource& s) { return !s.sidebar.empty(); },
     &ImportSource::no_spaces},
    {"bookmarks", ImportStep::kChrome, udi::FAVORITES,
     [](const ImportSource& s) { return s.chrome && (s.chrome->services_supported & udi::FAVORITES); }, nullptr},
    {"history", ImportStep::kChrome, udi::HISTORY,
     [](const ImportSource& s) { return s.chrome && (s.chrome->services_supported & udi::HISTORY); }, nullptr},
    {"passwords", ImportStep::kPasswords, udi::NONE, [](const ImportSource& s) { return !s.logins.empty(); },
     &ImportSource::no_passwords},
};

// A Chrome-family profile's password databases (same schema): the profile's own and the account's, read in this order.
constexpr std::string_view kLoginFiles[] = {"Login Data", "Login Data For Account"};

// A profile folder's name taken from a file (Arc's directoryBasename, Local State's profile ids) is appended to a path:
// only one plain component, so it names a folder beside the file and never one elsewhere.
bool PlainName(std::string_view name) {
  constexpr std::string_view kSeparators("/\\\0", 3);
  return !name.empty() && name != "." && name != ".." && name.find_first_of(kSeparators) == std::string_view::npos;
}

// The keyring entries (the `application` attribute of Chromium's libsecret schema) a Chrome-family browser's v11
// password key may be under, by its user data folder's name, tried in turn: Chromium's own builds (Chromium, Helium,
// wubble) use "chromium", Google's "chrome". A browser not here tries both.
struct Keyring {
  std::string_view folder;
  std::array<std::string_view, 2> apps;
};
constexpr Keyring kKeyrings[] = {
    {"google-chrome", {"chrome"}},
    {"google-chrome-beta", {"chrome"}},
    {"google-chrome-unstable", {"chrome"}},
    {"chromium", {"chromium"}},
    {"net.imput.helium", {"chromium"}},
    {"Brave-Browser", {"brave", "chromium"}},
    {"vivaldi", {"vivaldi", "chrome"}},
    {"microsoft-edge", {"microsoft-edge", "chromium"}},
    {"", {"chromium", "chrome"}},
};

// Where sources are looked for beyond Chrome's importer list (which finds Chrome, Chromium, Brave, Vivaldi, Edge,
// Opera, Yandex, Whale, Firefox and Zen): under an environment variable's folder, `*` matching one folder name. Each
// row's folder is read as a pick of it would be (SourcesAt). A browser or platform wubble learns is a row here.
struct Place {
  std::string_view env;
  std::string_view path;
  // The browser's name, where the folder holds a browser's profiles.
  std::string_view name;
};
constexpr Place kPlaces[] = {
    // Arc on macOS and on Windows (for when wubble runs there; Arc has no Linux build).
    {"HOME", "Library/Application Support/Arc", "Arc"},
    {"LOCALAPPDATA", "Packages/TheBrowserCompany.Arc_*/LocalCache/Local/Arc", "Arc"},
    {"HOME", ".config/net.imput.helium", "Helium"},
};

// Chrome's file chooser, as Settings opens it: a file (Arc's StorableSidebar.json, a bookmarks .html file) or a folder
// (Arc's folder copied from a Mac or PC, a browser's profile or user data folder, a Firefox profile).
struct Picker {
  std::string_view id;
  ui::SelectFileDialog::Type type;
  std::u16string_view title;
};
constexpr Picker kPickers[] = {
    {"file", ui::SelectFileDialog::SELECT_OPEN_FILE, u"Choose Arc's StorableSidebar.json or a bookmarks file"},
    {"folder", ui::SelectFileDialog::SELECT_FOLDER, u"Choose Arc's folder or a browser's profile folder"},
};

udi::SourceProfile ProfileOf(udi::ImporterType type, std::u16string name, std::u16string profile, base::FilePath path,
                             uint16_t items) {
  udi::SourceProfile out;
  out.importer_type = type;
  out.importer_name = std::move(name);
  out.profile = std::move(profile);
  out.source_path = std::move(path);
  out.services_supported = items;
  return out;
}

// A source of Chrome's importer: bookmarks and history (only), and the passwords of a Chrome-family profile.
ImportSource FromProfile(const udi::SourceProfile& profile) {
  ImportSource out;
  out.id = profile.source_path.AsUTF8Unsafe();
  out.name = base::UTF16ToUTF8(profile.importer_name);
  out.profile = base::UTF16ToUTF8(profile.profile);
  out.path = profile.source_path;
  out.chrome = profile;
  out.chrome->services_supported &= udi::FAVORITES | udi::HISTORY;
  switch (profile.importer_type) {
    case udi::TYPE_FIREFOX:
    case udi::TYPE_ZEN:
      out.no_passwords = kFirefoxPasswords;
      break;
    case udi::TYPE_BOOKMARKS_FILE:
      break;
    default:
      for (std::string_view file : kLoginFiles) {
        if (const base::FilePath logins = profile.source_path.Append(file); base::PathExists(logins)) {
          out.logins.push_back(logins);
        }
      }
      if (!out.logins.empty()) {
        const std::string folder = profile.source_path.DirName().BaseName().AsUTF8Unsafe();
        const auto* keyring = std::ranges::find_if(
            kKeyrings, [&folder](const Keyring& k) { return k.folder == folder || k.folder.empty(); });
        for (std::string_view app : keyring->apps) {
          if (!app.empty()) {
            out.keyring.emplace_back(app);
          }
        }
      }
  }
  return out;
}

// The profiles of a Chrome-family user data folder (its Local State names them), as browser `name`'s.
std::vector<ImportSource> BrowserSources(const base::FilePath& local_state, std::string_view name) {
  std::vector<ImportSource> out;
  for (const base::Value& entry : GetChromeSourceProfiles(local_state)) {
    const std::string* id = entry.GetDict().FindString("id");
    const std::string* profile = entry.GetDict().FindString("name");
    const std::string_view name_of_folder = id && !id->empty() ? std::string_view(*id) : "Default";
    if (!PlainName(name_of_folder)) {
      continue;
    }
    const base::FilePath folder = local_state.DirName().Append(name_of_folder);
    uint16_t items = udi::NONE;
    if (ChromeImporterCanImport(folder, udi::TYPE_CHROME, &items)) {
      out.push_back(FromProfile(ProfileOf(udi::TYPE_CHROME, base::UTF8ToUTF16(name),
                                          base::UTF8ToUTF16(profile ? *profile : ""), folder, items)));
    }
  }
  return out;
}

// One Chrome-format profile folder, named after its user data folder.
std::vector<ImportSource> ProfileSources(const base::FilePath& marker, std::string_view) {
  const base::FilePath folder = marker.DirName();
  uint16_t items = udi::NONE;
  if (!ChromeImporterCanImport(folder, udi::TYPE_CHROME, &items)) {
    return {};
  }
  return {FromProfile(ProfileOf(udi::TYPE_CHROME, folder.DirName().BaseName().LossyDisplayName(),
                                folder.BaseName().LossyDisplayName(), folder, items))};
}

std::vector<ImportSource> FirefoxSources(const base::FilePath& places, std::string_view) {
  const base::FilePath folder = places.DirName();
  return {FromProfile(ProfileOf(udi::TYPE_FIREFOX, u"Firefox", folder.BaseName().LossyDisplayName(), folder,
                                udi::FAVORITES | udi::HISTORY))};
}

std::vector<ImportSource> BookmarksSources(const base::FilePath& file, std::string_view) {
  return {FromProfile(
      ProfileOf(udi::TYPE_BOOKMARKS_FILE, u"Bookmarks file", file.BaseName().LossyDisplayName(), file, udi::FAVORITES))};
}

// One source per Arc profile with spaces in the sidebar: the spaces into the store, and the Chromium profile beside
// it (User Data/<profile>) as a Chrome profile's bookmarks and history. A sidebar with none wubble can read is one
// source that says so.
std::vector<ImportSource> ArcSources(const base::FilePath& sidebar, std::string_view) {
  std::string json;
  std::optional<base::Value> profiles;
  if (base::ReadFileToStringWithMaxSize(sidebar, &json, kMaxSidebar)) {
    profiles = base::JSONReader::Read(std::string(core::arc_profiles(Bytes(json))), base::JSON_PARSE_RFC);
  }
  const base::FilePath dir = sidebar.DirName();
  if (!profiles || !profiles->is_list() || profiles->GetList().empty()) {
    ImportSource source;
    source.id = dir.AsUTF8Unsafe();
    source.name = "Arc";
    source.path = dir;
    source.no_spaces = kArcUnreadable;
    return {std::move(source)};
  }
  const base::FilePath data = dir.Append("User Data");
  base::DictValue names;
  for (const base::Value& entry : GetChromeSourceProfiles(data.Append("Local State"))) {
    const std::string* id = entry.GetDict().FindString("id");
    const std::string* name = entry.GetDict().FindString("name");
    if (id && name) {
      names.Set(*id, *name);
    }
  }
  const base::FilePath routing = dir.Append("StorableLinkRouting.json");
  std::vector<ImportSource> out;
  for (const base::Value& profile : profiles->GetList()) {
    const std::string& folder = profile.GetString();
    if (!PlainName(folder)) {
      continue;
    }
    ImportSource source;
    source.id = base::StrCat({dir.AsUTF8Unsafe(), "#", folder});
    source.name = "Arc";
    const std::string* name = names.FindString(folder);
    source.profile = name ? *name : folder;
    source.path = dir;
    source.sidebar = sidebar;
    source.routing = base::PathExists(routing) ? routing : base::FilePath();
    source.arc_profile = folder;
    if (uint16_t items = udi::NONE; ChromeImporterCanImport(data.Append(folder), udi::TYPE_CHROME, &items)) {
      source.chrome = ProfileOf(udi::TYPE_CHROME, u"Arc", base::UTF8ToUTF16(source.profile), data.Append(folder),
                                items & (udi::FAVORITES | udi::HISTORY));
    }
    source.no_passwords = kArcPasswords;
    out.push_back(std::move(source));
  }
  return out;
}

// What a folder or file holds, read by the first row that matches: a folder by a file in it, a file by its
// extension. A new kind of source is a row.
using Reader = std::vector<ImportSource> (*)(const base::FilePath& path, std::string_view name);
constexpr std::pair<std::string_view, Reader> kInFolder[] = {
    {"StorableSidebar.json", &ArcSources}, {"Local State", &BrowserSources}, {"Bookmarks", &ProfileSources},
    {"History", &ProfileSources},          {"places.sqlite", &FirefoxSources},
};
constexpr std::pair<std::string_view, Reader> kByExtension[] = {
    {".json", &ArcSources},
    {".html", &BookmarksSources},
    {".htm", &BookmarksSources},
};

// What `path` (a folder or a file) holds to import; `name` names a browser's folder of profiles.
std::vector<ImportSource> SourcesAt(const base::FilePath& path, std::string_view name) {
  if (base::DirectoryExists(path)) {
    for (const auto& [file, read] : kInFolder) {
      if (base::PathExists(path.Append(file))) {
        return read(path.Append(file), name);
      }
    }
    return {};
  }
  for (const auto& [extension, read] : kByExtension) {
    if (path.MatchesExtension(extension)) {
      return read(path, name);
    }
  }
  return {};
}

// The folders a row of kPlaces names that exist.
std::vector<base::FilePath> FoldersOf(const Place& place) {
  const std::optional<std::string> root = base::Environment::Create()->GetVar(std::string(place.env));
  std::vector<base::FilePath> at;
  if (root && !root->empty()) {
    at.push_back(base::FilePath(*root));
  }
  for (std::string_view part : base::SplitStringPiece(place.path, "/", base::KEEP_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    std::vector<base::FilePath> next;
    for (const base::FilePath& dir : at) {
      if (part.find('*') == std::string_view::npos) {
        next.push_back(dir.Append(part));
        continue;
      }
      base::FileEnumerator found(dir, false, base::FileEnumerator::DIRECTORIES, std::string(part));
      for (base::FilePath path = found.Next(); !path.empty(); path = found.Next()) {
        next.push_back(path);
      }
    }
    at = std::move(next);
  }
  std::erase_if(at, [](const base::FilePath& dir) { return !base::DirectoryExists(dir); });
  return at;
}

// Everything on this machine: kPlaces, then Chrome's importer list (without its Arc, which kPlaces reads).
std::vector<ImportSource> Discover(std::vector<udi::SourceProfile> listed) {
  std::vector<ImportSource> out;
  for (const Place& place : kPlaces) {
    for (const base::FilePath& folder : FoldersOf(place)) {
      std::ranges::move(SourcesAt(folder, place.name), std::back_inserter(out));
    }
  }
  for (const udi::SourceProfile& profile : listed) {
    if (profile.importer_type != udi::TYPE_ARC) {
      out.push_back(FromProfile(profile));
    }
  }
  return out;
}

// ----- passwords

constexpr char kSalt[] = "saltysalt";
// Chromium's os_crypt (POSIX): v10 is encrypted with a key from this fixed password, v11 with one from a secret in
// the desktop keyring.
constexpr char kV10Password[] = "peanuts";
constexpr std::string_view kV10 = "v10", kV11 = "v11";
constexpr int kKeyringTimeoutMs = 3000;

constexpr std::string_view kNoSecretService =
    "No Secret Service answered. Wubble reads the key through the Secret Service (GNOME Keyring, KeePassXC, or "
    "KWallet with its Secret Service on); a key kept in KWallet alone is out of Wubble's reach.";
constexpr std::string_view kNoKey =
    "The keyring holds no key for them. If that browser kept its key in KWallet, Wubble cannot read it.";
constexpr std::string_view kLocked = "The keyring is locked: unlock it and try again.";
constexpr std::string_view kSealedElsewhere =
    "They are sealed in a way Wubble cannot open (another machine's key, or another keyring's).";

using Key = std::array<uint8_t, 16>;

Key KeyOf(base::span<const uint8_t> secret) {
  Key key;
  PKCS5_PBKDF2_HMAC_SHA1(reinterpret_cast<const char*>(secret.data()), secret.size(),
                         reinterpret_cast<const uint8_t*>(kSalt), sizeof(kSalt) - 1, 1, key.size(), key.data());
  return key;
}

// The keys of the keyring entries `apps` (Chromium's libsecret schema, by its `application` attribute) on the
// session's Secret Service: every unlocked item's, tried in turn by the caller (the default collection's, where
// Chromium keeps it, among them), with why there are none. Blocking: a private connection of this sequence's own.
std::pair<std::vector<Key>, std::string_view> KeyringKeys(const std::vector<std::string>& apps) {
  constexpr char kService[] = "org.freedesktop.secrets";
  constexpr char kInterface[] = "org.freedesktop.Secret.Service";
  dbus::Bus::Options options;
  options.bus_type = dbus::Bus::SESSION;
  options.connection_type = dbus::Bus::PRIVATE;
  auto bus = base::MakeRefCounted<dbus::Bus>(std::move(options));
  dbus::ObjectProxy* service = bus->GetObjectProxy(kService, dbus::ObjectPath("/org/freedesktop/secrets"));
  std::vector<Key> keys;
  std::string_view why = kNoSecretService;
  dbus::MethodCall open(kInterface, "OpenSession");
  dbus::MessageWriter open_args(&open);
  open_args.AppendString("plain");
  open_args.AppendVariantOfString("");
  dbus::ObjectPath session;
  if (auto reply = service->CallMethodAndBlock(&open, kKeyringTimeoutMs); reply.has_value()) {
    dbus::MessageReader reader(reply->get());
    dbus::MessageReader output(nullptr);
    reader.PopVariant(&output);
    reader.PopObjectPath(&session);
  }
  for (const std::string& app : session.IsValid() ? apps : std::vector<std::string>()) {
    dbus::MethodCall search(kInterface, "SearchItems");
    dbus::MessageWriter writer(&search);
    dbus::MessageWriter attributes(nullptr);
    writer.OpenArray("{ss}", &attributes);
    dbus::MessageWriter entry(nullptr);
    attributes.OpenDictEntry(&entry);
    entry.AppendString("application");
    entry.AppendString(app);
    attributes.CloseContainer(&entry);
    writer.CloseContainer(&attributes);
    std::vector<dbus::ObjectPath> unlocked, locked;
    if (auto reply = service->CallMethodAndBlock(&search, kKeyringTimeoutMs); reply.has_value()) {
      dbus::MessageReader reader(reply->get());
      reader.PopArrayOfObjectPaths(&unlocked);
      reader.PopArrayOfObjectPaths(&locked);
    }
    if (unlocked.empty()) {
      why = locked.empty() ? kNoKey : kLocked;
      continue;
    }
    dbus::MethodCall get(kInterface, "GetSecrets");
    dbus::MessageWriter get_args(&get);
    get_args.AppendArrayOfObjectPaths(unlocked);
    get_args.AppendObjectPath(session);
    auto reply = service->CallMethodAndBlock(&get, kKeyringTimeoutMs);
    if (!reply.has_value()) {
      continue;
    }
    // a{o(oayays)}: each item, then (session, parameters, value, content type).
    dbus::MessageReader reader(reply->get());
    dbus::MessageReader secrets(nullptr);
    reader.PopArray(&secrets);
    while (secrets.HasMoreData()) {
      dbus::MessageReader item(nullptr), secret(nullptr);
      dbus::ObjectPath path, from;
      base::span<const uint8_t> parameters, value;
      if (secrets.PopDictEntry(&item) && item.PopObjectPath(&path) && item.PopStruct(&secret) &&
          secret.PopObjectPath(&from) && secret.PopArrayOfBytes(&parameters) && secret.PopArrayOfBytes(&value) &&
          !value.empty()) {
        keys.push_back(KeyOf(value));
      }
    }
  }
  if (session.IsValid()) {
    dbus::MethodCall close("org.freedesktop.Secret.Session", "Close");
    std::ignore = bus->GetObjectProxy(kService, session)->CallMethodAndBlock(&close, kKeyringTimeoutMs);
  }
  bus->ShutdownAndBlock();
  return {std::move(keys), why};
}

// A login's identity in Chrome's password store (its primary key: LoginDatabase replaces a login added again).
using LoginKey = std::tuple<std::string, GURL, std::u16string, std::u16string, std::u16string>;
// A site and username (a never-save site's is empty): two logins of one are a conflict when their passwords differ
// (Chrome's CSV import, GetConflictingCredential). Every login key holds one, so a login with no account saved here
// replaces nothing.
using Account = std::pair<std::string, std::u16string>;
Account AccountOf(const password_manager::StoredCredential& login) {
  return {login.signon_realm, login.username_value};
}

}  // namespace

// The saved passwords of a source and what became of them: read (and decrypted), then compared with the profile's
// (which ones are new), then added.
struct Logins {
  // Which read of the profile's logins answers next: the one before adding, or the one after.
  enum class Phase { kExisting, kAdded };
  Phase phase = Phase::kExisting;
  std::vector<password_manager::StoredCredential> forms;
  // Saved passwords none of the keys opened, and why (each reason once).
  int unread = 0;
  std::vector<std::string_view> why;
  // The logins handed to the store, and those left out: saved here already with another password (kept) or the same.
  std::set<LoginKey> adding;
  int kept = 0;
  int already = 0;
};

namespace {

// The saved passwords of a Chrome-family profile's Login Data files, decrypted (the plaintext wiped as it goes into
// each form's PasswordString). A login in two of the files is read once. Blocking.
Logins ReadPasswords(const std::vector<base::FilePath>& files, const std::vector<std::string>& keyring) {
  Logins out;
  const auto note = [&out](std::string_view why) {
    if (!std::ranges::contains(out.why, why)) {
      out.why.push_back(why);
    }
  };
  static const Key kV10Key = KeyOf(base::byte_span_from_cstring(kV10Password));
  std::optional<std::vector<Key>> v11;
  std::string_view v11_why;
  constexpr std::array<uint8_t, crypto::aes_cbc::kBlockSize> kIv = {' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
                                                                      ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '};
  std::set<LoginKey> seen;
  for (const base::FilePath& file : files) {
    ScopedCopyFile copy(file);
    sql::Database db(sql::Database::Tag("Passwords"));
    if (!copy.copy_success() || !db.Open(copy.copied_file_path())) {
      note("Its Login Data could not be read.");
      continue;
    }
    sql::Statement rows(db.GetUniqueStatement(
        "SELECT origin_url, action_url, username_element, username_value, password_element, password_value, "
        "signon_realm, date_created, blacklisted_by_user, scheme, federation_url FROM logins"));
    while (rows.Step()) {
      password_manager::StoredCredential form;
      form.url = GURL(rows.ColumnString(0));
      form.action = GURL(rows.ColumnString(1));
      form.username_element = rows.ColumnString16(2);
      form.password_element = rows.ColumnString16(4);
      form.signon_realm = rows.ColumnString(6);
      form.date_created = base::Time::FromDeltaSinceWindowsEpoch(base::Microseconds(rows.ColumnInt64(7)));
      form.blocked_by_user = rows.ColumnBool(8);
      form.scheme = static_cast<password_manager::PasswordForm::Scheme>(
          std::clamp(rows.ColumnInt(9), 0, static_cast<int>(password_manager::PasswordForm::Scheme::kMaxValue)));
      form.type = password_manager::PasswordForm::Type::kImported;
      const std::string federation = rows.ColumnString(10);
      if (!form.url.is_valid() || form.signon_realm.empty()) {
        continue;
      }
      // A never-save site keeps no username or password (Chrome's store requires it), and a login with an identity
      // provider (federated: signed in with another site) none either: it is that site that signs in.
      if (!federation.empty()) {
        form.federation_origin = url::SchemeHostPort(GURL(federation));
        if (!form.federation_origin.IsValid()) {
          continue;
        }
      }
      if (!form.blocked_by_user) {
        form.username_value = rows.ColumnString16(3);
      }
      const base::span<const uint8_t> sealed = rows.ColumnBlob(5);
      const std::string_view prefix = base::as_string_view(sealed.first(std::min<size_t>(3, sealed.size())));
      if (!form.blocked_by_user && federation.empty()) {
        if (prefix != kV10 && prefix != kV11) {
          // Another sealing (v12, Windows' DPAPI, a newer format) is no password to take as it is; an empty one is
          // nothing to fill.
          if (!sealed.empty()) {
            ++out.unread;
            note(kSealedElsewhere);
          }
          continue;
        }
        if (prefix == kV11 && !v11) {
          std::tie(v11, v11_why) = KeyringKeys(keyring);
        }
        bool opened_one = false;
        for (const Key& key : prefix == kV10 ? std::vector<Key>{kV10Key} : *v11) {
          std::optional<std::vector<uint8_t>> opened = crypto::aes_cbc::Decrypt(key, kIv, sealed.subspan(3u));
          if (!opened) {
            continue;
          }
          // A wrong key leaves bytes that are no text: try the next.
          opened_one = base::IsStringUTF8(base::as_string_view(*opened));
          if (opened_one) {
            form.password_value = password_manager::PasswordString(base::UTF8ToUTF16(base::as_string_view(*opened)));
          }
          crypto::SecureZeroBuffer(*opened);
          if (opened_one) {
            break;
          }
        }
        if (!opened_one) {
          ++out.unread;
          note(prefix == kV11 && v11->empty() ? v11_why : kSealedElsewhere);
          continue;
        }
      }
      if (seen.insert(password_manager::StoredCredentialUniqueKey(form)).second) {
        out.forms.push_back(std::move(form));
      }
    }
  }
  if (v11) {
    for (Key& key : *v11) {
      crypto::SecureZeroBuffer(key);
    }
  }
  return out;
}

constexpr base::TaskTraits kBlocking = {base::MayBlock(), base::TaskPriority::USER_VISIBLE,
                                        base::TaskShutdownBehavior::CONTINUE_ON_SHUTDOWN};

// The Status' names of each step, phase and detection, by their value.
constexpr std::array<std::string_view, 3> kStepNames = {"chrome", "passwords", "store"};
constexpr std::array<std::string_view, 3> kPhaseNames = {"idle", "running", "done"};
constexpr std::array<std::string_view, 3> kDetectionNames = {"none", "detecting", "ready"};

// Arc's sidebar as the store's Import takes it (`arc`), or null when it is no sidebar. Read, parsed and turned into a
// base::Value here, beside the file reads, not on the UI thread: a large sidebar is megabytes of JSON. Blocking.
base::Value ReadSidebar(const base::FilePath& sidebar, const base::FilePath& routing, const std::string& profile) {
  std::string json, rules;
  if (!base::ReadFileToStringWithMaxSize(sidebar, &json, kMaxSidebar)) {
    return base::Value();
  }
  if (!routing.empty()) {
    base::ReadFileToStringWithMaxSize(routing, &rules, kMaxSidebar);
  }
  const std::string arc(core::arc_import(Bytes(json), Bytes(rules), Bytes(profile)));
  return base::JSONReader::Read(arc, base::JSON_PARSE_RFC).value_or(base::Value());
}

}  // namespace

ImportSource::ImportSource() = default;
ImportSource::ImportSource(const ImportSource&) = default;
ImportSource& ImportSource::operator=(const ImportSource&) = default;
ImportSource::~ImportSource() = default;

ProfileImport::Job::Job() = default;
ProfileImport::Job::Job(Job&&) = default;
ProfileImport::Job& ProfileImport::Job::operator=(Job&&) = default;
ProfileImport::Job::~Job() = default;

// static
scoped_refptr<ui::SelectFileDialog> ChooseFile(ui::SelectFileDialog::Listener* listener,
                                               ui::SelectFileDialog::Type type,
                                               std::u16string_view title,
                                               std::vector<base::FilePath::StringType> extensions,
                                               content::WebContents* contents) {
  scoped_refptr<ui::SelectFileDialog> dialog =
      ui::SelectFileDialog::Create(listener, std::make_unique<ChromeSelectFilePolicy>(contents));
  ui::SelectFileDialog::FileTypeInfo types;
  types.allowed_paths = ui::SelectFileDialog::FileTypeInfo::NATIVE_PATH;
  if (!extensions.empty()) {
    types.extensions = {std::move(extensions)};
  }
  base::FilePath home;
  if (const std::optional<std::string> dir = base::Environment::Create()->GetVar("HOME")) {
    home = base::FilePath(*dir);
  }
  dialog->SelectFile(type, std::u16string(title), home, &types, 0, base::FilePath::StringType(),
                     contents->GetTopLevelNativeWindow());
  return dialog;
}

ProfileImport& ProfileImport::Of(Profile* profile) {
  if (auto* found = static_cast<ProfileImport*>(profile->GetUserData(kImportKey))) {
    return *found;
  }
  auto owned = std::make_unique<ProfileImport>(profile);
  ProfileImport& made = *owned;
  profile->SetUserData(kImportKey, std::move(owned));
  return made;
}

ProfileImport::ProfileImport(Profile* profile) : profile_(profile) {}

ProfileImport::~ProfileImport() {
  // The profile is going (Linux destroys a profile when its last window closes) while Chrome's importer may still
  // write into it through ProfileWriter's raw Profile*: cancel it, so its client drops whatever else comes (Cancel
  // deletes the host; without the observer it does not call back into this half-destroyed import).
  if (host_) {
    host_->set_observer(nullptr);
    std::exchange(host_, nullptr)->Cancel();
  }
  if (dialog_) {
    dialog_->ListenerDestroyed();
  }
}

base::Value ProfileImport::Status() const {
  // A path as the page shows it: under the home folder from `~`.
  const std::optional<std::string> home = base::Environment::Create()->GetVar("HOME");
  const auto shown = [&home](const base::FilePath& path) {
    base::FilePath under("~");
    return home && base::FilePath(*home).AppendRelativePath(path, &under) ? under.value() : path.value();
  };
  // When the store last recorded an import from each source.
  const base::DictValue* store = Store::Of(profile_).state().GetIfDict();
  const base::DictValue* imported = store ? store->FindDictByDottedPath("saved.imported") : nullptr;
  base::ListValue sources;
  for (const ImportSource& source : sources_) {
    base::ListValue items;
    for (const Item& item : kItems) {
      if (item.offered(source)) {
        items.Append(base::DictValue().Set("id", item.id));
      } else if (item.why && !(source.*item.why).empty()) {
        items.Append(base::DictValue().Set("id", item.id).Set("why", source.*item.why));
      }
    }
    base::DictValue row = base::DictValue()
                              .Set("id", source.id)
                              .Set("name", source.name)
                              .Set("profile", source.profile)
                              .Set("path", shown(source.path))
                              .Set("picked", source.picked)
                              .Set("items", std::move(items));
    if (const std::optional<double> at = imported ? imported->FindDouble(source.id) : std::nullopt) {
      row.Set("imported", *at);
    }
    sources.Append(std::move(row));
  }
  base::DictValue job = base::DictValue()
                            .Set("phase", kPhaseNames[static_cast<int>(job_.phase)])
                            .Set("report", job_.report.Clone());
  if (job_.phase != Phase::kIdle) {
    job.Set("source", base::DictValue().Set("name", job_.source.name).Set("profile", job_.source.profile));
  }
  if (job_.step) {
    job.Set("step", kStepNames[static_cast<int>(*job_.step)]);
  }
  return base::Value(base::DictValue()
                         .Set("detection", kDetectionNames[static_cast<int>(detection_)])
                         .Set("sources", std::move(sources))
                         .Set("notice", notice_)
                         .Set("job", std::move(job)));
}

void ProfileImport::Detect() {
  if (detection_ == Detection::kDetecting) {
    return;
  }
  detection_ = Detection::kDetecting;
  Changed();
  list_ = std::make_unique<ImporterList>();
  list_->DetectSourceProfiles(
      g_browser_process->GetApplicationLocale(), /*include_interactive_profiles=*/false,
      base::BindOnce(
          [](base::WeakPtr<ProfileImport> self) {
            if (!self) {
              return;
            }
            std::vector<udi::SourceProfile> listed;
            for (size_t i = 0; i < self->list_->count(); ++i) {
              listed.push_back(self->list_->GetSourceProfileAt(i));
            }
            self->list_.reset();
            base::ThreadPool::PostTaskAndReplyWithResult(FROM_HERE, kBlocking,
                                                         base::BindOnce(&Discover, std::move(listed)),
                                                         base::BindOnce(&ProfileImport::Detected, self));
          },
          weak_factory_.GetWeakPtr()));
}

void ProfileImport::Detected(std::vector<ImportSource> found) {
  // The picked ones stay, and a source is listed once (by its id).
  std::erase_if(sources_, [](const ImportSource& source) { return !source.picked; });
  std::erase_if(found, [this](const ImportSource& source) {
    return std::ranges::contains(sources_, source.id, &ImportSource::id);
  });
  sources_.insert(sources_.begin(), std::make_move_iterator(found.begin()), std::make_move_iterator(found.end()));
  detection_ = Detection::kReady;
  Changed();
}

base::expected<void, std::string> ProfileImport::Choose(std::string_view picker, content::WebContents* contents) {
  const auto* row = std::ranges::find(kPickers, picker, &Picker::id);
  if (row == std::end(kPickers)) {
    return base::unexpected("no such picker");
  }
  if (dialog_) {
    return base::unexpected("already choosing");
  }
  std::vector<base::FilePath::StringType> extensions;
  if (row->type == ui::SelectFileDialog::SELECT_OPEN_FILE) {
    extensions = {FILE_PATH_LITERAL("json"), FILE_PATH_LITERAL("html"), FILE_PATH_LITERAL("htm")};
  }
  dialog_ = ChooseFile(this, row->type, row->title, std::move(extensions), contents);
  return base::ok();
}

void ProfileImport::FileSelected(const ui::SelectedFileInfo& file, int) {
  dialog_ = nullptr;
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, kBlocking,
      base::BindOnce([](const base::FilePath& path) { return SourcesAt(path, path.BaseName().AsUTF8Unsafe()); },
                     file.path()),
      base::BindOnce(&ProfileImport::Picked, weak_factory_.GetWeakPtr()));
}

void ProfileImport::FileSelectionCanceled() {
  dialog_ = nullptr;
}

void ProfileImport::Picked(std::vector<ImportSource> found) {
  notice_ = found.empty() ? "Nothing there that Wubble can import." : "";
  for (ImportSource& source : found) {
    source.picked = true;
    // A source listed already (found, or picked before) is replaced by the pick.
    std::erase_if(sources_, [&source](const ImportSource& s) { return s.id == source.id; });
    sources_.push_back(std::move(source));
  }
  Changed();
}

base::expected<void, std::string> ProfileImport::Run(std::string_view id,
                                                     const base::ListValue& items,
                                                     content::WebContents* contents) {
  if (job_.phase == Phase::kRunning) {
    return base::unexpected("an import is running");
  }
  const auto source = std::ranges::find(sources_, id, &ImportSource::id);
  if (source == sources_.end()) {
    return base::unexpected("no such source");
  }
  Job job;
  for (const base::Value& value : items) {
    const auto* item = std::ranges::find(kItems, value.is_string() ? value.GetString() : "", &Item::id);
    if (item == std::end(kItems) || !item->offered(*source)) {
      return base::unexpected("not an item of this source");
    }
    job.steps.push_back(item->step);
    job.chrome_items |= item->chrome;
    job.spaces |= item->step == ImportStep::kStore;
  }
  if (job.steps.empty()) {
    return base::unexpected("nothing chosen");
  }
  // The store step ends every import: it records the source as imported (and takes Arc's spaces when chosen).
  job.steps.push_back(ImportStep::kStore);
  std::ranges::sort(job.steps);
  job.steps.erase(std::ranges::unique(job.steps).begin(), job.steps.end());
  job.phase = Phase::kRunning;
  job.source = *source;
  job.contents = contents ? contents->GetWeakPtr() : nullptr;
  job_ = std::move(job);
  notice_.clear();
  Next();
  return base::ok();
}

void ProfileImport::Next() {
  if (job_.steps.empty()) {
    job_.phase = Phase::kDone;
    job_.step.reset();
    Changed();
    return;
  }
  const ImportStep step = job_.steps.front();
  job_.steps.erase(job_.steps.begin());
  job_.step = step;
  Changed();
  const ImportSource& source = job_.source;
  switch (step) {
    case ImportStep::kChrome: {
      host_ = new ExternalProcessImporterHost();
      host_->set_observer(this);
      if (content::WebContents* contents = job_.contents.get()) {
        host_->set_parent_window(contents->GetTopLevelNativeWindow());
        host_->set_parent_view(contents->GetNativeView());
      } else {
        host_->set_headless();
      }
      host_->StartImportSettings(*source.chrome, profile_, job_.chrome_items, new ProfileWriter(profile_));
      return;
    }
    case ImportStep::kPasswords:
      base::ThreadPool::PostTaskAndReplyWithResult(
          FROM_HERE, kBlocking, base::BindOnce(&ReadPasswords, source.logins, source.keyring),
          base::BindOnce(
              [](base::WeakPtr<ProfileImport> self, Logins logins) {
                if (!self) {
                  return;
                }
                // Straight into the profile's password store, not through ProfileWriter: Helium forces Chrome's
                // "offer to save passwords" off (its policy handler), and ProfileWriter drops imports then. Saved
                // passwords still fill. The profile's logins first, to keep the ones saved here.
                self->job_.logins = std::make_unique<Logins>(std::move(logins));
                scoped_refptr<password_manager::PasswordStoreInterface> store =
                    ProfilePasswordStoreFactory::GetForProfile(self->profile_, ServiceAccessType::EXPLICIT_ACCESS);
                if (!store) {
                  self->job_.report.Append(
                      base::DictValue().Set("item", "passwords").Set("error", "This profile has no password store."));
                  self->job_.logins.reset();
                  self->Next();
                  return;
                }
                store->GetAllLogins(self->weak_factory_.GetWeakPtr());
              },
              weak_factory_.GetWeakPtr()));
      return;
    case ImportStep::kStore:
      if (!job_.spaces) {
        Record(base::Value());
        return;
      }
      base::ThreadPool::PostTaskAndReplyWithResult(
          FROM_HERE, kBlocking,
          base::BindOnce(&ReadSidebar, source.sidebar, source.routing, source.arc_profile),
          base::BindOnce(
              [](base::WeakPtr<ProfileImport> self, base::Value arc) {
                if (!self) {
                  return;
                }
                if (!arc.is_dict()) {
                  self->job_.report.Append(base::DictValue().Set("item", "spaces").Set("error", kArcUnreadable));
                }
                self->Record(arc.is_dict() ? std::move(arc) : base::Value());
              },
              weak_factory_.GetWeakPtr()));
      return;
  }
}

void ProfileImport::OnGetPasswordStoreResultsOrErrorFrom(
    password_manager::PasswordStoreInterface* store,
    base::expected<std::vector<password_manager::StoredCredential>, password_manager::PasswordStoreBackendError>
        results) {
  Logins* logins = job_.logins.get();
  if (!logins || job_.step != ImportStep::kPasswords) {
    return;
  }
  if (!results.has_value()) {
    job_.report.Append(
        base::DictValue().Set("item", "passwords").Set("error", "This profile's passwords could not be read."));
    job_.logins.reset();
    Next();
    return;
  }
  switch (logins->phase) {
    case Logins::Phase::kExisting: {
      // The passwords saved here of each site and username; an imported login of one is new only when there is none.
      std::map<Account, std::vector<const password_manager::PasswordString*>> saved;
      for (const password_manager::StoredCredential& login : *results) {
        saved[AccountOf(login)].push_back(&login.password_value);
      }
      std::vector<password_manager::StoredCredential> adding;
      for (password_manager::StoredCredential& form : logins->forms) {
        const auto found = saved.find(AccountOf(form));
        if (found == saved.end()) {
          logins->adding.insert(password_manager::StoredCredentialUniqueKey(form));
          adding.push_back(std::move(form));
        } else if (std::ranges::all_of(found->second, [&form](const auto* p) { return *p == form.password_value; })) {
          ++logins->already;
        } else {
          ++logins->kept;
        }
      }
      logins->forms.clear();
      logins->phase = Logins::Phase::kAdded;
      if (adding.empty()) {
        // Nothing to add: the second read answers with what is there, which holds none of `adding`.
        store->GetAllLogins(weak_factory_.GetWeakPtr());
        return;
      }
      store->AddLogins(std::move(adding),
                       base::BindOnce(
                           [](base::WeakPtr<ProfileImport> self,
                              scoped_refptr<password_manager::PasswordStoreInterface> store) {
                             if (self) {
                               store->GetAllLogins(self->weak_factory_.GetWeakPtr());
                             }
                           },
                           weak_factory_.GetWeakPtr(), base::WrapRefCounted(store)));
      return;
    }
    case Logins::Phase::kAdded: {
      // What the store holds now of what was handed to it: the passwords and the never-save sites added.
      int added = 0, blocked = 0;
      for (const password_manager::StoredCredential& login : *results) {
        if (logins->adding.contains(password_manager::StoredCredentialUniqueKey(login))) {
          ++(login.blocked_by_user ? blocked : added);
        }
      }
      base::DictValue row = base::DictValue()
                                .Set("item", "passwords")
                                .Set("count", added)
                                .Set("blocked", blocked)
                                .Set("kept", logins->kept)
                                .Set("already", logins->already)
                                .Set("skipped", logins->unread);
      if (!logins->why.empty()) {
        row.Set("note", base::JoinString(logins->why, " "));
      }
      job_.report.Append(std::move(row));
      job_.logins.reset();
      Next();
      return;
    }
  }
}

void ProfileImport::Record(base::Value arc) {
  Store::Of(profile_).Dispatch(Action("Import")
                                   .Set("source", job_.source.id)
                                   .Set("at", static_cast<double>(base::Time::Now().InMillisecondsSinceUnixEpoch()))
                                   .Set("arc", std::move(arc)));
}

void ProfileImport::Imported(const base::DictValue& effect) {
  const std::string* source = effect.FindString("source");
  if (job_.step != ImportStep::kStore || !source || *source != job_.source.id) {
    return;
  }
  // Arc's sidebar, when one came: {spaces, known, essentials, overflow, skipped}.
  if (const base::DictValue* report = effect.FindDict("report")) {
    job_.report.Append(report->Clone().Set("item", "spaces"));
  }
  Next();
}

void ProfileImport::ImportItemEnded(udi::ImportItem item) {
  job_.chrome_done |= item;
}

void ProfileImport::ImportEnded() {
  host_ = nullptr;
  for (const Item& item : kItems) {
    if (item.chrome & job_.chrome_items) {
      base::DictValue row = base::DictValue().Set("item", item.id);
      if (!(item.chrome & job_.chrome_done)) {
        row.Set("error", "Chrome's importer stopped before it.");
      }
      job_.report.Append(std::move(row));
    }
  }
  Next();
}

void ProfileImport::Changed() {
  listeners_.Notify();
}

}  // namespace wubble
