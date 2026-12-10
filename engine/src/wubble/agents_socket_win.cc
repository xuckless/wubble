// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The agents server's socket on Windows: none yet (docs: todo/windows-roadmap.md, lane win-agents fills it with a
// winsock AF_UNIX server and a same-user peer check). Hosting reports why and does not start.

#include "wubble/agents_socket.h"

namespace wubble::agents {

const char* SocketRefusal(const base::FilePath&) {
  return "agent sessions are not on this platform yet";
}

std::unique_ptr<content::DevToolsSocketFactory> MakeSocketFactory(base::FilePath) {
  return nullptr;
}

}  // namespace wubble::agents
