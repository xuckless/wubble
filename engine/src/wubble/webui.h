// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble: the WebUI the shell pages (BOTTOM and TOP) are served from, and their one bridge to the host.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_host.cc (HostMessageHandler,
// ShellDataSource, ShellController, ShellConfig), Copyright 2026 Mantra Patel, Apache-2.0. Changed: one request
// message with a wubble op table instead of Ardia's route tables; files from //wubble/shell embedded in the binary.

#ifndef WUBBLE_WEBUI_H_
#define WUBBLE_WEBUI_H_

#include <string_view>

#include "base/files/file_path.h"
#include "base/memory/weak_ptr.h"
#include "base/values.h"
#include "content/public/browser/web_ui_message_handler.h"

class GURL;

namespace wubble {

inline constexpr char kHost[] = "wubble";
inline constexpr char kShellUrl[] = "chrome://wubble/";
inline constexpr char kOverlayUrl[] = "chrome://wubble/overlay.html";
inline constexpr char kLittleUrl[] = "chrome://wubble/little.html";

// The page calls chrome.send('wubbleRequest', [id, op, args]); the host answers with __wubbleReply(id, ok, value)
// and pushes __wubbleEvent(topic, payload). Every request passes WubbleHostView::Trusted first.
class WubbleHandler : public content::WebUIMessageHandler {
 public:
  WubbleHandler();
  WubbleHandler(const WubbleHandler&) = delete;
  WubbleHandler& operator=(const WubbleHandler&) = delete;
  ~WubbleHandler() override;

  void Emit(std::string_view topic, const base::Value& payload);

 private:
  void RegisterMessages() override;
  void Request(const base::ListValue& args);

  base::WeakPtrFactory<WubbleHandler> weak_factory_{this};
};

// Whether `url` is one of wubble's own pages: the shell's (chrome://wubble) or one in a tab (//wubble/pages.h).
bool IsWubblePage(const GURL& url);

// Registers chrome://wubble and wubble's pages in tabs (//wubble/pages.h). Not for off-the-record profiles. A non-empty `shell_dir` serves the shell's files from
// disk instead of the embedded copy (the dev loop: rebuild the shell, reload the page).
void RegisterWebUI(const base::FilePath& shell_dir);

}  // namespace wubble

#endif  // WUBBLE_WEBUI_H_
