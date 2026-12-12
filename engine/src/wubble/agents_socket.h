// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The agents socket's one platform seam (agents.h): the DevTools server's socket at a path in the user-data directory,
// reachable by this user only. agents_socket_posix.cc (Linux and macOS): a Unix domain socket, mode 0600, every peer of
// another uid, or one whose uid cannot be read (SO_PEERCRED on Linux, getpeereid on macOS, by net's
// UnixDomainServerSocket), dropped at accept. agents_socket_win.cc: a Windows AF_UNIX socket, every peer of another user, or one that cannot be checked, dropped at accept; the
// folder's ACL (the user's alone under %LOCALAPPDATA%) stands where the mode does.

#ifndef WUBBLE_AGENTS_SOCKET_H_
#define WUBBLE_AGENTS_SOCKET_H_

#include <memory>
#include <string>

#include "base/files/file_path.h"
#include "content/public/browser/devtools_socket_factory.h"

namespace wubble::agents {

// The factory DevTools' server asks for its socket: bound at `path` (a file left by a crash goes first), removed with
// the server unless a later server bound the path since. Every call runs on DevTools' handler thread.
std::unique_ptr<content::DevToolsSocketFactory> MakeSocketFactory(base::FilePath path);

// Why `path` cannot be a socket's address here (too long, characters the socket API cannot carry), or null.
const char* SocketPathRefusal(const base::FilePath& path);

// The factory could not listen (its bind failed on the handler thread): hosting unlatches and
// retries a bounded number of times (agents.cc). The factory posts this to its origin runner, so
// it runs on the UI thread like the rest of the hosting state.
void NoteListeningFailed();

// Why the last connection was dropped at accept (a peer of another user, or one that could not be checked), or empty:
// Settings' status shows it, so a relay that cannot connect says why. Always empty where the kernel's check cannot fail.
std::string SocketDropReason();

}  // namespace wubble::agents

#endif  // WUBBLE_AGENTS_SOCKET_H_
