// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Build tool (//wubble:fonts): decompresses a WOFF2 font to the TrueType file fontconfig reads, so Chrome's own UI can
// use the shell's fonts (engine/patches/native-font.patch). Usage: woff2_ttf IN.woff2 OUT.ttf. Uses the woff2
// library Chromium vendors (third_party/woff2, MIT), as upstream woff2's woff2_decompress does.

#include <algorithm>
#include <string>

#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "woff2/decode.h"
#include "woff2/output.h"

int main(int argc, char** argv) {
  if (argc != 3) {
    return 64;
  }
  // ReadFileToString refuses a path with "..", which is how GN names the shell's fonts from out/Default
  std::string woff2;
  if (!base::ReadFileToString(base::MakeAbsoluteFilePath(base::FilePath::FromUTF8Unsafe(argv[1])), &woff2)) {
    return 1;
  }
  const auto* data = reinterpret_cast<const uint8_t*>(woff2.data());
  std::string ttf(std::min(woff2::ComputeWOFF2FinalSize(data, woff2.size()), woff2::kDefaultMaxSize), '\0');
  woff2::WOFF2StringOut out(&ttf);
  if (!woff2::ConvertWOFF2ToTTF(data, woff2.size(), &out)) {
    return 1;
  }
  ttf.resize(out.Size());
  return base::WriteFile(base::FilePath::FromUTF8Unsafe(argv[2]), ttf) ? 0 : 1;
}
