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
  std::string script = "(function(){\n";
  for (std::string_view path : sources) {
    const auto* source = std::ranges::find(kScripts, path, &Asset::path);
    CHECK(source != std::end(kScripts)) << path;
    base::StrAppend(&script, {base::as_string_view(source->bytes), "\n"});
  }
  base::StrAppend(&script, {"return ", call, "("});
  for (const base::Value& arg : args) {
    base::StrAppend(&script, {&arg == &args.front() ? "" : ",", base::WriteJson(arg).value_or("null")});
  }
  script += ");\n})()";
  RunIsolated(contents, script, std::move(done));
}

}  // namespace wubble
