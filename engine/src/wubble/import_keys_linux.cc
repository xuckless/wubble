// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Secret Service calls (OpenSession "plain", SearchItems by the `application` attribute, GetSecrets of every
// unlocked item found, so the default collection's is among them) and the key derivation (PBKDF2-HMAC-SHA1 of the
// secret, salt "saltysalt", one round, 128 bits; v10 from "peanuts"; AES-128-CBC with an IV of 16 spaces) follow
// Chromium's os_crypt (components/os_crypt/async/browser/freedesktop_secret_key_provider.cc and posix_key_provider.cc,
// BSD-3-Clause), here to read another browser's key instead of making our own.

#include "wubble/import_keys.h"

#include <algorithm>
#include <array>
#include <tuple>
#include <utility>

#include "base/strings/string_util.h"
#include "base/strings/string_view_util.h"
#include "base/strings/utf_string_conversions.h"
#include "crypto/aes_cbc.h"
#include "crypto/secure_util.h"
#include "dbus/bus.h"
#include "dbus/message.h"
#include "dbus/object_path.h"
#include "dbus/object_proxy.h"
#include "third_party/boringssl/src/include/openssl/evp.h"

namespace wubble {

namespace {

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

class PosixKeys : public PasswordKeys {
 public:
  explicit PosixKeys(std::vector<std::string> keyring) : keyring_(std::move(keyring)) {}
  ~PosixKeys() override {
    if (v11_) {
      for (Key& key : *v11_) {
        crypto::SecureZeroBuffer(key);
      }
    }
  }

  std::optional<std::vector<uint8_t>> Open(base::span<const uint8_t> sealed, std::string_view& why) override {
    static const Key kV10Key = KeyOf(base::byte_span_from_cstring(kV10Password));
    constexpr std::array<uint8_t, crypto::aes_cbc::kBlockSize> kIv = {' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
                                                                        ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '};
    const std::string_view prefix = base::as_string_view(sealed.first(std::min<size_t>(3, sealed.size())));
    if (prefix != kV10 && prefix != kV11) {
      // Another sealing (v12, Windows' DPAPI, a newer format) is no password to take as it is; an empty one is
      // nothing to fill.
      why = sealed.empty() ? std::string_view() : kSealedElsewhere;
      return std::nullopt;
    }
    if (prefix == kV11 && !v11_) {
      std::tie(v11_, v11_why_) = KeyringKeys(keyring_);
    }
    for (const Key& key : prefix == kV10 ? std::vector<Key>{kV10Key} : *v11_) {
      std::optional<std::vector<uint8_t>> opened = crypto::aes_cbc::Decrypt(key, kIv, sealed.subspan(3u));
      if (!opened) {
        continue;
      }
      // A wrong key leaves bytes that are no text: try the next.
      if (base::IsStringUTF8(base::as_string_view(*opened))) {
        return opened;
      }
      crypto::SecureZeroBuffer(*opened);
    }
    why = prefix == kV11 && v11_->empty() ? v11_why_ : kSealedElsewhere;
    return std::nullopt;
  }

 private:
  std::vector<std::string> keyring_;
  std::optional<std::vector<Key>> v11_;
  std::string_view v11_why_;
};

}  // namespace

// static
std::unique_ptr<PasswordKeys> PasswordKeys::Create(const base::FilePath&, const std::vector<std::string>& keyring) {
  return std::make_unique<PosixKeys>(keyring);
}

}  // namespace wubble
