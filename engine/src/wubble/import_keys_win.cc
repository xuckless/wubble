// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A Chrome-family browser's password key on Windows: Local State's os_crypt.encrypted_key is the base64 of "DPAPI" and
// the 256-bit AES key protected by the user's DPAPI key; a saved password is "v10", a 12-byte nonce and the AES-256-GCM
// ciphertext with its 16-byte tag. Follows Chromium's os_crypt (components/os_crypt/async/browser/dpapi_key_provider.cc
// and os_crypt_win.cc, BSD-3-Clause), here to read another browser's key (the same Windows user's) instead of making
// our own. Passwords from before Chrome 80 are a bare DPAPI blob, opened the same way. Chrome 127's "v20" values are
// sealed to Chrome's own service (app-bound encryption): no other app can open them, so they are counted unread.

#include "wubble/import_keys.h"

#include <windows.h>

#include <wincrypt.h>

#include <algorithm>

#include "base/base64.h"
#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/files/file_util.h"
#include "base/json/json_reader.h"
#include "base/strings/string_util.h"
#include "base/strings/string_view_util.h"
#include "base/values.h"
#include "base/win/scoped_localalloc.h"
#include "crypto/aead.h"
#include "crypto/secure_util.h"

namespace wubble {

namespace {

constexpr std::string_view kV10 = "v10", kV20 = "v20";
constexpr std::string_view kKeyPrefix = "DPAPI";
constexpr size_t kNonceSize = 12;

constexpr std::string_view kNoKey =
    "Its Local State holds no key Wubble can open (it is another Windows account's, or another machine's).";
constexpr std::string_view kAppBound =
    "This browser seals them to itself (app-bound encryption), which no other app can open. Export them from it as a "
    "CSV file, then import that in Passwords.";
constexpr std::string_view kSealedElsewhere = "They are sealed in a way Wubble cannot open.";

// `sealed` unprotected by the current user's DPAPI key. Blocking.
std::optional<std::vector<uint8_t>> Unprotect(base::span<const uint8_t> sealed) {
  DATA_BLOB input = {};
  input.pbData = const_cast<BYTE*>(sealed.data());
  input.cbData = static_cast<DWORD>(sealed.size());
  DATA_BLOB output = {};
  if (!::CryptUnprotectData(&input, nullptr, nullptr, nullptr, nullptr, 0, &output)) {
    return std::nullopt;
  }
  auto owned = base::win::TakeLocalAlloc(output.pbData);
  // SAFETY: CryptUnprotectData returned output.cbData bytes at output.pbData.
  const base::span<const uint8_t> plain = UNSAFE_BUFFERS(base::span(owned.get(), output.cbData));
  return std::vector<uint8_t>(plain.begin(), plain.end());
}

// The AES key of the user data folder's Local State, or nothing.
std::optional<std::vector<uint8_t>> KeyOf(const base::FilePath& user_data) {
  std::string json;
  if (!base::ReadFileToStringWithMaxSize(user_data.AppendASCII("Local State"), &json, 64 * 1024 * 1024)) {
    return std::nullopt;
  }
  const std::optional<base::Value> state = base::JSONReader::Read(json, base::JSON_PARSE_RFC);
  const std::string* encoded = state && state->is_dict() ? state->GetDict().FindStringByDottedPath("os_crypt.encrypted_key")
                                                          : nullptr;
  std::optional<std::vector<uint8_t>> decoded = encoded ? base::Base64Decode(*encoded) : std::nullopt;
  if (!decoded || !base::as_string_view(*decoded).starts_with(kKeyPrefix)) {
    return std::nullopt;
  }
  return Unprotect(base::span(*decoded).subspan(kKeyPrefix.size()));
}

class WinKeys : public PasswordKeys {
 public:
  explicit WinKeys(const base::FilePath& user_data) : key_(KeyOf(user_data)) {}
  ~WinKeys() override {
    if (key_) {
      crypto::SecureZeroBuffer(*key_);
    }
  }

  std::optional<std::vector<uint8_t>> Open(base::span<const uint8_t> sealed, std::string_view& why) override {
    if (sealed.empty()) {
      why = std::string_view();
      return std::nullopt;
    }
    const std::string_view prefix = base::as_string_view(sealed.first(std::min<size_t>(3, sealed.size())));
    std::optional<std::vector<uint8_t>> opened;
    why = kSealedElsewhere;
    if (prefix == kV20) {
      why = kAppBound;
    } else if (prefix == kV10) {
      why = kNoKey;
      if (key_ && sealed.size() > kV10.size() + kNonceSize) {
        // The tag is the end of the ciphertext, as BoringSSL's AEAD takes it.
        opened = crypto::aead::Open(crypto::aead::AES_256_GCM, *key_, sealed.subspan(kV10.size() + kNonceSize),
                                    sealed.subspan(kV10.size(), kNonceSize), {});
        why = kSealedElsewhere;
      }
    } else {
      // Before Chrome 80: the password itself, protected by DPAPI.
      opened = Unprotect(sealed);
    }
    if (opened && !base::IsStringUTF8(base::as_string_view(*opened))) {
      crypto::SecureZeroBuffer(*opened);
      opened.reset();
    }
    return opened;
  }

 private:
  std::optional<std::vector<uint8_t>> key_;
};

}  // namespace

// static
std::unique_ptr<PasswordKeys> PasswordKeys::Create(const base::FilePath& user_data, const std::vector<std::string>&) {
  return std::make_unique<WinKeys>(user_data);
}

}  // namespace wubble
