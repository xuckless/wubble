// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/page_script.h"

#include <algorithm>
#include <iterator>
#include <string>
#include <utility>

#include "base/check.h"
#include "base/json/json_writer.h"
#include "base/strings/strcat.h"
#include "base/strings/string_view_util.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "content/public/browser/web_contents.h"
#include "wubble/page_scripts.h"

namespace wubble {

void RunIsolated(content::WebContents* contents,
                 std::string_view script,
                 content::RenderFrameHost::JavaScriptResultCallback done) {
  contents->GetPrimaryMainFrame()->ExecuteJavaScriptInIsolatedWorld(base::UTF8ToUTF16(script), std::move(done),
                                                                     ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void RunPageScript(content::WebContents* contents,
                   base::span<const std::string_view> sources,
                   std::string_view call,
                   const base::ListValue& args,
                   content::RenderFrameHost::JavaScriptResultCallback done) {
  // A source is a script; a .json one becomes wubbleData[path], and one ending in "/" stands for every embedded
  // source under it (the rule files, scripts/reader/rules/), so the file list lives only in BUILD.gn.
  std::string script = "(function(){\nvar wubbleData = {};\n";
  const auto append = [&script](const Asset& source) {
    const bool data = source.path.ends_with(".json");
    base::StrAppend(&script, {data ? "wubbleData[\"" : "", data ? source.path : "", data ? "\"] = " : "",
                              base::as_string_view(source.bytes), data ? ";\n" : "\n"});
  };
  for (std::string_view path : sources) {
    if (path.ends_with('/')) {
      for (const Asset& source : kScripts) {
        if (source.path.starts_with(path)) {
          append(source);
        }
      }
      continue;
    }
    const auto* source = std::ranges::find(kScripts, path, &Asset::path);
    CHECK(source != std::end(kScripts)) << path;
    append(*source);
  }
  base::StrAppend(&script, {"return ", call, "("});
  for (const base::Value& arg : args) {
    base::StrAppend(&script, {&arg == &args.front() ? "" : ",", base::WriteJson(arg).value_or("null")});
  }
  script += ");\n})()";
  RunIsolated(contents, script, std::move(done));
}

}  // namespace wubble
