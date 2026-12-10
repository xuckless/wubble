// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See import_keys_posix.h: the key derivation and the decryption follow Chromium's os_crypt (BSD-3-Clause).

#include "wubble/import_keys_posix.h"

#include "base/strings/string_util.h"
#include "crypto/aes_cbc.h"
#include "crypto/secure_util.h"
#include "third_party/boringssl/src/include/openssl/evp.h"

namespace wubble::cbc {

namespace {

constexpr char kSalt[] = "saltysalt";
constexpr std::array<uint8_t, crypto::aes_cbc::kBlockSize> kIv = {' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
                                                                   ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' '};

}  // namespace

Key KeyOf(base::span<const uint8_t> secret, int rounds) {
  Key key;
  PKCS5_PBKDF2_HMAC_SHA1(reinterpret_cast<const char*>(secret.data()), secret.size(),
                         reinterpret_cast<const uint8_t*>(kSalt), sizeof(kSalt) - 1, rounds, key.size(), key.data());
  return key;
}

std::optional<std::vector<uint8_t>> Open(base::span<const Key> keys, base::span<const uint8_t> sealed) {
  for (const Key& key : keys) {
    std::optional<std::vector<uint8_t>> opened = crypto::aes_cbc::Decrypt(key, kIv, sealed.subspan(kV10.size()));
    if (!opened) {
      continue;
    }
    if (base::IsStringUTF8(base::as_string_view(*opened))) {
      return opened;
    }
    crypto::SecureZeroBuffer(*opened);
  }
  return std::nullopt;
}

}  // namespace wubble::cbc
