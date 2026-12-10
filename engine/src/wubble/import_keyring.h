// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The keys another browser sealed its saved passwords with (import.cc), where the platform keeps them: the desktop
// keyring on Linux (import_keyring_linux.cc), a stub on Windows until lane win-services reads Chrome's DPAPI key
// (import_keyring_win.cc). The key derivation is Chromium's os_crypt (components/os_crypt/async/browser/
// posix_key_provider.cc, BSD-3-Clause): PBKDF2-HMAC-SHA1 of the secret, salt "saltysalt", one round, 128 bits.

#ifndef WUBBLE_IMPORT_KEYRING_H_
#define WUBBLE_IMPORT_KEYRING_H_

#include <array>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/containers/span.h"
#include "third_party/boringssl/src/include/openssl/evp.h"

namespace wubble {

using Key = std::array<uint8_t, 16>;

inline Key KeyOf(base::span<const uint8_t> secret) {
  constexpr char kSalt[] = "saltysalt";
  Key key;
  PKCS5_PBKDF2_HMAC_SHA1(reinterpret_cast<const char*>(secret.data()), secret.size(),
                         reinterpret_cast<const uint8_t*>(kSalt), sizeof(kSalt) - 1, 1, key.size(), key.data());
  return key;
}

// The keys of the keyring entries `apps` (Chromium's libsecret schema, by its `application` attribute): every key
// found, tried in turn by the caller, with why there are none. Blocking.
std::pair<std::vector<Key>, std::string_view> KeyringKeys(const std::vector<std::string>& apps);

}  // namespace wubble

#endif  // WUBBLE_IMPORT_KEYRING_H_
