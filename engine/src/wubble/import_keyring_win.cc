// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// import_keyring.h on Windows: Chrome-family browsers seal passwords with a DPAPI-protected key in Local State, not a
// keyring; lane win-services reads it. Nothing is read until then.

#include "wubble/import_keyring.h"

namespace wubble {

std::pair<std::vector<Key>, std::string_view> KeyringKeys(const std::vector<std::string>&) {
  return {{}, "Wubble does not read passwords sealed on Windows yet."};
}

}  // namespace wubble
