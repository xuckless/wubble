// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// How Chromium's os_crypt seals a saved password on Linux and on macOS alike: "v10" or "v11", then AES-128-CBC with an
// IV of 16 spaces under a key PBKDF2-HMAC-SHA1(secret, "saltysalt", rounds), 128 bits (components/os_crypt/async/browser/
// posix_key_provider.cc, freedesktop_secret_key_provider.cc and keychain_key_provider.mm, and async/common/encryptor.cc,
// BSD-3-Clause). Only where the secret comes from and the rounds differ:
// import_keys_linux.cc (the fixed v10 password and the Secret Service's v11 secrets, one round) and import_keys_mac.mm
// (the Keychain's secret, 1003 rounds). import_keys_posix.cc is the rest, shared.

#ifndef WUBBLE_IMPORT_KEYS_POSIX_H_
#define WUBBLE_IMPORT_KEYS_POSIX_H_

#include <algorithm>
#include <array>
#include <cstdint>
#include <optional>
#include <string_view>
#include <vector>

#include "base/containers/span.h"
#include "base/strings/string_view_util.h"

namespace wubble::cbc {

inline constexpr std::string_view kV10 = "v10", kV11 = "v11";

using Key = std::array<uint8_t, 16>;

// The sealing's version: its first three bytes (fewer when it is shorter).
inline std::string_view VersionOf(base::span<const uint8_t> sealed) {
  return base::as_string_view(sealed.first(std::min<size_t>(kV10.size(), sealed.size())));
}

// The key os_crypt derives from `secret` in `rounds` rounds.
Key KeyOf(base::span<const uint8_t> secret, int rounds);

// The UTF-8 password `sealed` (a v10 or v11 value, its version included) holds under the first of `keys` that opens it,
// or nothing. A wrong key leaves bytes that are no text, so the next is tried; their bytes are wiped.
std::optional<std::vector<uint8_t>> Open(base::span<const Key> keys, base::span<const uint8_t> sealed);

}  // namespace wubble::cbc

#endif  // WUBBLE_IMPORT_KEYS_POSIX_H_
