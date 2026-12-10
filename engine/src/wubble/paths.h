// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// File paths from UTF-8 text. base::FilePath's own string is wide on Windows, so a path part that comes from JSON, an
// environment variable or a table of names goes through here, never through Append("...") or FilePath(std::string).

#ifndef WUBBLE_PATHS_H_
#define WUBBLE_PATHS_H_

#include <string_view>

#include "base/files/file_path.h"

namespace wubble {

// `dir` with the UTF-8 relative path `rel` (separators '/' or the platform's) below it.
inline base::FilePath Under(const base::FilePath& dir, std::string_view rel) {
  return dir.Append(base::FilePath::FromUTF8Unsafe(rel).NormalizePathSeparators());
}

}  // namespace wubble

#endif  // WUBBLE_PATHS_H_
