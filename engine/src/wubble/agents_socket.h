// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The agents server's socket (agents.h), the one per-platform piece of it: agents_socket_posix.cc on Linux,
// agents_socket_win.cc on Windows (a stub until lane win-agents fills it).

#ifndef WUBBLE_AGENTS_SOCKET_H_
#define WUBBLE_AGENTS_SOCKET_H_

#include <memory>

#include "base/files/file_path.h"
#include "content/public/browser/devtools_socket_factory.h"

namespace wubble::agents {

// Why `path` cannot be the server's socket on this platform, or null.
const char* SocketRefusal(const base::FilePath& path);

// The factory of the server's socket, listening at `path` for this browser's own user only; removes the socket with
// it. Every call of the factory runs on DevTools' handler thread, which may block.
std::unique_ptr<content::DevToolsSocketFactory> MakeSocketFactory(base::FilePath path);

}  // namespace wubble::agents

#endif  // WUBBLE_AGENTS_SOCKET_H_
