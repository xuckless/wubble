// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The key store of a Chrome-family browser's saved passwords (Chromium's os_crypt), one implementation per platform
// behind this interface: import_keys_linux.cc (Linux: the v10 fixed key and the Secret Service's v11 keys),
// import_keys_mac.mm (macOS: the Keychain's key of each browser) and import_keys_win.cc (Windows: the DPAPI-protected key
// of Local State, v10 AES-256-GCM); Linux and macOS share os_crypt's sealing (import_keys_posix.h). import.cc reads Login
// Data and asks this to open each sealed value.

#ifndef WUBBLE_IMPORT_KEYS_H_
#define WUBBLE_IMPORT_KEYS_H_

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "base/containers/span.h"
#include "base/files/file_path.h"

namespace wubble {

class PasswordKeys {
 public:
  virtual ~PasswordKeys() = default;

  // The keys of the browser whose user data folder is `user_data` (the folder of Local State, the profile folder's
  // parent: Windows reads its Local State, macOS picks its Keychain items by its name) and, on Linux, whose keyring
  // entries are `keyring` (tried in turn). Blocking, so are the keys' reads.
  static std::unique_ptr<PasswordKeys> Create(const base::FilePath& user_data, const std::vector<std::string>& keyring);

  // The UTF-8 password sealed in a Login Data value, or nothing: then `why` holds what to tell the user, or is empty
  // when there was nothing to read (an empty value). The caller wipes the plaintext.
  virtual std::optional<std::vector<uint8_t>> Open(base::span<const uint8_t> sealed, std::string_view& why) = 0;
};

}  // namespace wubble

#endif  // WUBBLE_IMPORT_KEYS_H_
