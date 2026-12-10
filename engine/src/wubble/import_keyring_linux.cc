// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Secret Service calls (OpenSession "plain", SearchItems by the `application` attribute, GetSecrets of every
// unlocked item found, so the default collection's is among them) follow Chromium's os_crypt
// (components/os_crypt/async/browser/freedesktop_secret_key_provider.cc, BSD-3-Clause), here to read another browser's
// key instead of making our own.

#include "wubble/import_keyring.h"

#include <tuple>

#include "base/memory/scoped_refptr.h"
#include "dbus/bus.h"
#include "dbus/message.h"
#include "dbus/object_path.h"
#include "dbus/object_proxy.h"

namespace wubble {

namespace {

constexpr int kKeyringTimeoutMs = 3000;

constexpr std::string_view kNoSecretService =
    "No Secret Service answered. Wubble reads the key through the Secret Service (GNOME Keyring, KeePassXC, or "
    "KWallet with its Secret Service on); a key kept in KWallet alone is out of Wubble's reach.";
constexpr std::string_view kNoKey =
    "The keyring holds no key for them. If that browser kept its key in KWallet, Wubble cannot read it.";
constexpr std::string_view kLocked = "The keyring is locked: unlock it and try again.";
}  // namespace

// The keys of the keyring entries `apps` on the session's Secret Service: every unlocked item's, tried in turn by the caller (the default collection's, where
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

}  // namespace wubble
