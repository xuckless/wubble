// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The agents socket on Windows (agents_socket.h): an AF_UNIX stream socket (Windows 10 1803 and later) at the same path
// in the user-data directory as the other platforms'. Chromium's UnixDomainServerSocket is POSIX only, so this is a
// net::ServerSocket of its own: accepting as net/socket/tcp_socket_win.cc does (WSAEventSelect + ObjectWatcher on the
// handler thread's IO loop), the accepted socket adopted by net::TCPSocket and wrapped as net::TCPServerSocket does
// (a TCPClientSocket with a placeholder peer address: nothing reads it, AF_UNIX has no IP address). A peer of another
// user is dropped at accept (SIO_AF_UNIX_GETPEERPID, then its process token's user against ours), and so is one that
// cannot be checked: failing closed, the folder's ACL (the user's alone under %LOCALAPPDATA%) is only a second wall.
//
// Nothing here has been compiled or run on Windows (the lane that wrote it had no Windows toolchain).

#include "wubble/agents_socket.h"

#include <winsock2.h>
#include <ws2tcpip.h>
#include <afunix.h>
#include <mstcpip.h>

#include <cstring>
#include <optional>
#include <string>
#include <utility>

#include "base/files/file.h"
#include "base/files/file_util.h"
#include "base/functional/callback.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/synchronization/lock.h"
#include "base/time/time.h"
#include "base/functional/bind.h"
#include "base/memory/ref_counted.h"
#include "base/task/sequenced_task_runner.h"
#include "base/win/access_token.h"
#include "base/win/object_watcher.h"
#include "base/win/scoped_handle.h"
#include "net/base/ip_address.h"
#include "net/base/ip_endpoint.h"
#include "net/base/net_errors.h"
#include "net/base/winsock_init.h"
#include "net/log/net_log_source.h"
#include "net/socket/server_socket.h"
#include "net/socket/stream_socket.h"
#include "net/socket/tcp_client_socket.h"
#include "net/socket/tcp_socket.h"

#ifndef SIO_AF_UNIX_GETPEERPID
// mstcpip.h of the SDKs that have it: _WSAIOR(IOC_VENDOR, 256).
#define SIO_AF_UNIX_GETPEERPID _WSAIOR(IOC_VENDOR, 256)
#endif

namespace wubble::agents {

namespace {

constexpr int kBacklog = 5;

// The last reason a connection was dropped, for Settings' status (written on the handler thread, read on the UI's).
base::Lock& DropLock() {
  static base::NoDestructor<base::Lock> lock;
  return *lock;
}
std::string& Drop() {
  static base::NoDestructor<std::string> reason;
  return *reason;
}

// Why the process on the other end of `connection` is not known to be this user's, or empty when it is. Fails closed:
// the socket serves DevTools over the whole browser, so a peer that cannot be named is dropped, never accepted on the
// folder's ACL alone.
std::string WhyNotSameUser(SOCKET connection) {
  ULONG pid = 0;
  DWORD returned = 0;
  if (WSAIoctl(connection, SIO_AF_UNIX_GETPEERPID, nullptr, 0, &pid, sizeof(pid), &returned, nullptr, nullptr) ==
      SOCKET_ERROR) {
    return "Windows cannot name the connecting process (SIO_AF_UNIX_GETPEERPID, error " +
           base::NumberToString(WSAGetLastError()) + ")";
  }
  base::win::ScopedHandle process(::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid));
  if (!process.is_valid()) {
    return "the connecting process cannot be opened (error " + base::NumberToString(::GetLastError()) + ")";
  }
  const std::optional<base::win::AccessToken> theirs = base::win::AccessToken::FromProcess(process.get());
  const std::optional<base::win::AccessToken> mine = base::win::AccessToken::FromCurrentProcess();
  if (!theirs || !mine) {
    return "the connecting process's user cannot be read";
  }
  return theirs->User() == mine->User() ? std::string() : "the connecting process is another user's";
}

// A listening AF_UNIX socket on the DevTools handler thread (which runs an IO message loop).
class UnixServerSocket : public net::ServerSocket, public base::win::ObjectWatcher::Delegate {
 public:
  UnixServerSocket() = default;
  UnixServerSocket(const UnixServerSocket&) = delete;
  UnixServerSocket& operator=(const UnixServerSocket&) = delete;
  ~UnixServerSocket() override {
    watcher_.StopWatching();
    if (listener_ != INVALID_SOCKET) {
      closesocket(listener_);
    }
    if (event_ != WSA_INVALID_EVENT) {
      WSACloseEvent(event_);
    }
  }

  // Binds and listens at `path` (ASCII: SocketPathRefusal); false with the error logged.
  bool BindAndListen(const std::string& path, int backlog) {
    net::EnsureWinsockInit();
    listener_ = socket(AF_UNIX, SOCK_STREAM, 0);
    event_ = WSACreateEvent();
    sockaddr_un address = {};
    address.sun_family = AF_UNIX;
    if (listener_ == INVALID_SOCKET || event_ == WSA_INVALID_EVENT || path.size() >= sizeof(address.sun_path)) {
      return false;
    }
    std::memcpy(address.sun_path, path.c_str(), path.size() + 1);
    u_long nonblocking = 1;
    return bind(listener_, reinterpret_cast<const sockaddr*>(&address), sizeof(address)) == 0 &&
           listen(listener_, backlog) == 0 && ioctlsocket(listener_, FIONBIO, &nonblocking) == 0;
  }

  // net::ServerSocket:
  int Listen(const net::IPEndPoint&, int, std::optional<bool>) override { return net::ERR_NOT_IMPLEMENTED; }
  int GetLocalAddress(net::IPEndPoint*) const override { return net::ERR_ADDRESS_INVALID; }
  using net::ServerSocket::Accept;
  int Accept(std::unique_ptr<net::StreamSocket>* socket, net::CompletionOnceCallback callback) override {
    CHECK(!callback_);
    const int result = TryAccept(socket);
    if (result == net::ERR_IO_PENDING) {
      accepted_ = socket;
      callback_ = std::move(callback);
      Watch();
    }
    return result;
  }

 private:
  // The next connection of this user's, or ERR_IO_PENDING when none waits; others' are closed and skipped.
  int TryAccept(std::unique_ptr<net::StreamSocket>* out) {
    for (;;) {
      const SOCKET connection = accept(listener_, nullptr, nullptr);
      if (connection == INVALID_SOCKET) {
        const int error = WSAGetLastError();
        return error == WSAEWOULDBLOCK ? net::ERR_IO_PENDING : net::MapSystemError(error);
      }
      if (const std::string why = WhyNotSameUser(connection); !why.empty()) {
        LOG(WARNING) << "wubble: agent connection dropped: " << why;
        {
          base::AutoLock lock(DropLock());
          Drop() = why;
        }
        closesocket(connection);
        continue;
      }
      std::unique_ptr<net::TCPSocket> stream =
          net::TCPSocket::Create(nullptr, /*net_log=*/nullptr, net::NetLogSource());
      const net::IPEndPoint placeholder(net::IPAddress::IPv4Localhost(), 0);
      // closes `connection` on failure
      if (const int adopted = stream->AdoptConnectedSocket(connection, placeholder); adopted != net::OK) {
        return adopted;
      }
      *out = std::make_unique<net::TCPClientSocket>(std::move(stream), placeholder);
      return net::OK;
    }
  }

  void Watch() {
    WSAEventSelect(listener_, event_, FD_ACCEPT);
    watcher_.StartWatchingOnce(event_, this);
  }

  // base::win::ObjectWatcher::Delegate:
  void OnObjectSignaled(HANDLE) override {
    WSANETWORKEVENTS events;
    WSAEnumNetworkEvents(listener_, event_, &events);
    const int result = TryAccept(accepted_);
    if (result == net::ERR_IO_PENDING) {
      Watch();
      return;
    }
    accepted_ = nullptr;
    std::move(callback_).Run(result);
  }

  SOCKET listener_ = INVALID_SOCKET;
  WSAEVENT event_ = WSA_INVALID_EVENT;
  base::win::ObjectWatcher watcher_;
  raw_ptr<std::unique_ptr<net::StreamSocket>> accepted_ = nullptr;
  net::CompletionOnceCallback callback_;
};

class SocketFactory : public content::DevToolsSocketFactory {
 public:
  explicit SocketFactory(base::FilePath path) : path_(std::move(path)) {}
  SocketFactory(const SocketFactory&) = delete;
  SocketFactory& operator=(const SocketFactory&) = delete;
  // The file goes with the server unless a later server made it since (its creation time says).
  ~SocketFactory() override {
    base::File::Info now;
    if (bound_ && base::GetFileInfo(path_, &now) && now.creation_time == *bound_) {
      base::DeleteFile(path_);
    }
  }

 private:
  // content::DevToolsSocketFactory:
  std::unique_ptr<net::ServerSocket> CreateForHttpServer() override {
    // a file left by a crash would make bind fail
    base::DeleteFile(path_);
    auto socket = std::make_unique<UnixServerSocket>();
    if (!socket->BindAndListen(path_.AsUTF8Unsafe(), kBacklog)) {
      LOG(ERROR) << "wubble: agent sessions cannot listen at " << path_ << " (winsock error " << WSAGetLastError()
                 << ")";
      origin_->PostTask(FROM_HERE, base::BindOnce(&NoteListeningFailed));
      return nullptr;
    }
    if (base::File::Info made; base::GetFileInfo(path_, &made)) {
      bound_ = made.creation_time;
    }
    return socket;
  }
  // No tethering (Android's reverse port forwarding).
  std::unique_ptr<net::ServerSocket> CreateForTethering(std::string*) override { return nullptr; }

  const base::FilePath path_;
  std::optional<base::Time> bound_;
  // The thread that made the factory (the UI thread, in Apply): hosting state lives there.
  const scoped_refptr<base::SequencedTaskRunner> origin_ =
      base::SequencedTaskRunner::GetCurrentDefault();
};

}  // namespace

std::unique_ptr<content::DevToolsSocketFactory> MakeSocketFactory(base::FilePath path) {
  return std::make_unique<SocketFactory>(std::move(path));
}

std::string SocketDropReason() {
  base::AutoLock lock(DropLock());
  return Drop();
}

const char* SocketPathRefusal(const base::FilePath& path) {
  // sockaddr_un::sun_path is narrow: the active code page, which the relay's side would have to share
  const std::string narrow = path.AsUTF8Unsafe();
  if (!base::IsStringASCII(narrow)) {
    return "the user-data directory's path has characters a socket address cannot carry";
  }
  return narrow.size() >= sizeof(sockaddr_un::sun_path) ? "the user-data directory's path is too long for a socket"
                                                       : nullptr;
}

}  // namespace wubble::agents
