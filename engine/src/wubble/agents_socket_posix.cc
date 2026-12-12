// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The socket factory is modelled on Chromium's Android DevTools server (chrome/browser/android/devtools_server.cc,
// UnixDomainServerSocketFactory: a UnixDomainServerSocket with a peer-credential check), BSD-3-Clause, with a path in
// the user-data directory instead of the abstract namespace, so the file's mode and its directory keep other users
// out before the check runs.

#include "wubble/agents_socket.h"

#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

#include <optional>
#include <utility>

#include "base/functional/bind.h"
#include "base/logging.h"
#include "base/task/sequenced_task_runner.h"
#include "net/base/net_errors.h"
#include "net/socket/unix_domain_server_socket_posix.h"

namespace wubble::agents {

namespace {

constexpr int kBacklog = 5;

// A peer of this browser's own user only (the Android server's check, by uid).
bool SameUser(const net::UnixDomainServerSocket::Credentials& peer) {
  return peer.user_id == geteuid();
}

// The server's socket: bound at `path` (a file left by a crash goes first), made 0600, and removed with the server
// unless a later server bound the path since. Every call runs on DevTools' handler thread, which may block.
class SocketFactory : public content::DevToolsSocketFactory {
 public:
  explicit SocketFactory(base::FilePath path) : path_(std::move(path)) {}
  SocketFactory(const SocketFactory&) = delete;
  SocketFactory& operator=(const SocketFactory&) = delete;
  ~SocketFactory() override {
    struct stat now;
    if (bound_ && lstat(path_.value().c_str(), &now) == 0 && now.st_dev == bound_->st_dev &&
        now.st_ino == bound_->st_ino) {
      unlink(path_.value().c_str());
    }
  }

 private:
  // content::DevToolsSocketFactory:
  std::unique_ptr<net::ServerSocket> CreateForHttpServer() override {
    unlink(path_.value().c_str());
    auto socket = std::make_unique<net::UnixDomainServerSocket>(base::BindRepeating(&SameUser),
                                                                 /*use_abstract_namespace=*/false);
    struct stat made;
    if (socket->BindAndListen(path_.value(), kBacklog) != net::OK || chmod(path_.value().c_str(), 0600) != 0 ||
        lstat(path_.value().c_str(), &made) != 0) {
      PLOG(ERROR) << "wubble: agent sessions cannot listen at " << path_;
      origin_->PostTask(FROM_HERE, base::BindOnce(&NoteListeningFailed));
      return nullptr;
    }
    bound_ = made;
    return socket;
  }
  // No tethering (Android's reverse port forwarding).
  std::unique_ptr<net::ServerSocket> CreateForTethering(std::string*) override { return nullptr; }

  const base::FilePath path_;
  std::optional<struct stat> bound_;
  // The thread that made the factory (the UI thread, in Apply): hosting state lives there.
  const scoped_refptr<base::SequencedTaskRunner> origin_ =
      base::SequencedTaskRunner::GetCurrentDefault();
};

}  // namespace

std::unique_ptr<content::DevToolsSocketFactory> MakeSocketFactory(base::FilePath path) {
  return std::make_unique<SocketFactory>(std::move(path));
}

std::string SocketDropReason() {
  return std::string();
}

const char* SocketPathRefusal(const base::FilePath& path) {
  return path.value().size() >= sizeof(sockaddr_un::sun_path) ? "the user-data directory's path is too long for a socket"
                                                              : nullptr;
}

}  // namespace wubble::agents
