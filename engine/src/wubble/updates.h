// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The updater's host side (wubble-core update.rs owns the lifecycle and Settings > Updates): the store hears that
// Wubble opened (UpdateOpened, the check on open) and that the program on disk was replaced (UpdateInstalled), and its
// effects fetch the manifest (FetchUpdates, only while Settings' switch is on: off by default) and relaunch
// (Relaunch). Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/host/updates.rs and updater/net.rs), the
// owner's own; the program-on-disk watch has the shape of Chromium's InstalledVersionPoller
// (chrome/browser/upgrade_detector/installed_version_poller.cc, BSD-3-Clause: a poll every 2 hours, or every
// --check-for-update-interval seconds), which Linux Chromium builds without (enable_update_notifications) and which
// compares Chromium's version, not Wubble's: here the question is whether the file at wubble's path is still the one
// running.

#ifndef WUBBLE_UPDATES_H_
#define WUBBLE_UPDATES_H_

#include "base/functional/callback.h"
#include "base/memory/raw_ref.h"
#include "base/memory/weak_ptr.h"
#include "base/timer/timer.h"

class GURL;
class Profile;

namespace wubble {
class Store;
}

namespace wubble::updates {

// Effect::FetchUpdates: GETs `url` (https only, no cookies) through `profile`'s network service; the body (or none)
// is Action::UpdateManifest into its store.
void Fetch(Profile* profile, const GURL& url);

// Effect::Relaunch: Chrome's relaunch (chrome::AttemptRelaunch), which starts the program at wubble's path again and
// restores the session.
void Relaunch();

// One store's watch: tells it Wubble opened as it is made, then polls whether the program on disk is still the one
// running and tells it once it is not. The store owns it.
class Watch {
 public:
  explicit Watch(Store& store);
  Watch(const Watch&) = delete;
  Watch& operator=(const Watch&) = delete;
  ~Watch();

 private:
  void Poll();
  void Polled(bool replaced);

  const raw_ref<Store> store_;
  base::RepeatingTimer timer_;
  base::WeakPtrFactory<Watch> weak_factory_{this};
};

// Replies on the caller's sequence whether another wubble than the running one is installed (a package manager or the
// installer put it there). Per platform: updates_linux.cc, updates_mac.cc, updates_win.cc.
void CheckReplaced(base::OnceCallback<void(bool)> reply);

}  // namespace wubble::updates

#endif  // WUBBLE_UPDATES_H_
