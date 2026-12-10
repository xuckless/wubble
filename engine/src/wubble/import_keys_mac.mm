// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A Chrome-family browser's password key on macOS: a generic password in the user's Keychain ("Chrome Safe Storage",
// account "Chrome", and each browser's own), from which os_crypt derives its AES-128 key in 1003 rounds; a saved
// password is "v10" and AES-128-CBC (import_keys_posix.h). Follows Chromium's os_crypt
// (components/os_crypt/async/browser/keychain_key_provider.mm and common/keychain_password_mac.mm, BSD-3-Clause), here
// to read another browser's key instead of making our own: macOS asks the user whether Wubble may read that item.
// Not compiled or run: the lane that wrote it had no Mac.

#include "wubble/import_keys.h"

#include <Security/Security.h>

#include <algorithm>
#include <array>
#include <iterator>
#include <tuple>
#include <utility>

#include "crypto/apple/keychain_v2.h"
#include "crypto/secure_util.h"
#include "wubble/import_keys_posix.h"

namespace wubble {

namespace {

constexpr int kRounds = 1003;

constexpr std::string_view kNoKey = "The Keychain holds no key for them.";
constexpr std::string_view kDenied =
    "Wubble was not allowed to read their key in the Keychain: choose Allow when macOS asks, and try again.";
constexpr std::string_view kUnreadable = "The Keychain could not give Wubble their key.";
constexpr std::string_view kSealedElsewhere =
    "They are sealed in a way Wubble cannot open (another Mac's key, or another browser's).";

// What a failed Keychain read tells the user; any other failure is kUnreadable.
constexpr std::pair<OSStatus, std::string_view> kKeychainErrors[] = {
    {errSecItemNotFound, kNoKey},
    {errSecAuthFailed, kDenied},
    {errSecUserCanceled, kDenied},
    {errSecInteractionNotAllowed, kDenied},
};

// One Keychain item: its service and account, as the browser's keychain_password_mac.mm names them.
struct Item {
  std::string_view service;
  std::string_view account;
};

// Each browser's items by its user data folder's name (the last part of its folder under ~/Library/Application Support),
// its channels' folders included (a name that starts with the row's), tried in turn. A browser not here tries
// Chromium's and Chrome's. A browser wubble learns is a row here.
struct Keychain {
  std::string_view folder;
  std::array<Item, 2> items;
};
constexpr Keychain kKeychains[] = {
    {"Chrome", {{{"Chrome Safe Storage", "Chrome"}}}},  // Google/Chrome, Chrome Beta, Chrome Dev, Chrome Canary
    {"Chromium", {{{"Chromium Safe Storage", "Chromium"}}}},
    {"Brave-Browser", {{{"Brave Safe Storage", "Brave"}}}},  // BraveSoftware/Brave-Browser[-Beta|-Nightly]
    {"Microsoft Edge", {{{"Microsoft Edge Safe Storage", "Microsoft Edge"}}}},
    {"Vivaldi", {{{"Vivaldi Safe Storage", "Vivaldi"}}}},
    {"com.operasoftware.Opera", {{{"Opera Safe Storage", "Opera"}}}},
    // helium/macos/change-keychain-name.patch
    {"net.imput.helium", {{{"Helium Storage Key", "Helium"}}}},
    // engine/patches/mac-branding.patch
    {"Wubble", {{{"Wubble Safe Storage", "Wubble"}}}},
    {"", {{{"Chromium Safe Storage", "Chromium"}, {"Chrome Safe Storage", "Chrome"}}}},
};

// The keys of `items` in the Keychain, with why there are none. Blocking: macOS may ask the user first.
std::pair<std::vector<cbc::Key>, std::string_view> KeychainKeys(const std::array<Item, 2>& items) {
  std::vector<cbc::Key> keys;
  std::string_view why = kNoKey;
  for (const Item& item : items) {
    if (item.service.empty()) {
      continue;
    }
    auto secret = crypto::apple::KeychainV2::GetInstance().FindGenericPassword(item.service, item.account);
    if (secret.has_value()) {
      keys.push_back(cbc::KeyOf(*secret, kRounds));
      crypto::SecureZeroBuffer(*secret);
      continue;
    }
    const auto* known = std::ranges::find(kKeychainErrors, secret.error(), &std::pair<OSStatus, std::string_view>::first);
    const std::string_view failed = known != std::end(kKeychainErrors) ? known->second : kUnreadable;
    // a refusal or a failure says more than an item that is not there
    if (why == kNoKey) {
      why = failed;
    }
  }
  return {std::move(keys), why};
}

class MacKeys : public PasswordKeys {
 public:
  explicit MacKeys(const std::array<Item, 2>& items) : items_(items) {}
  ~MacKeys() override {
    if (keys_) {
      for (cbc::Key& key : *keys_) {
        crypto::SecureZeroBuffer(key);
      }
    }
  }

  std::optional<std::vector<uint8_t>> Open(base::span<const uint8_t> sealed, std::string_view& why) override {
    if (cbc::VersionOf(sealed) != cbc::kV10) {
      // An empty value is nothing to fill; another sealing is no password to take as it is.
      why = sealed.empty() ? std::string_view() : kSealedElsewhere;
      return std::nullopt;
    }
    if (!keys_) {
      std::tie(keys_, keys_why_) = KeychainKeys(items_);
    }
    if (std::optional<std::vector<uint8_t>> opened = cbc::Open(*keys_, sealed)) {
      return opened;
    }
    why = keys_->empty() ? keys_why_ : kSealedElsewhere;
    return std::nullopt;
  }

 private:
  const std::array<Item, 2> items_;
  std::optional<std::vector<cbc::Key>> keys_;
  std::string_view keys_why_;
};

}  // namespace

// static
std::unique_ptr<PasswordKeys> PasswordKeys::Create(const base::FilePath& user_data, const std::vector<std::string>&) {
  const std::string folder = user_data.BaseName().value();
  const auto* keychain = std::ranges::find_if(
      kKeychains, [&folder](const Keychain& k) { return std::string_view(folder).starts_with(k.folder); });
  return std::make_unique<MacKeys>(keychain->items);
}

}  // namespace wubble
