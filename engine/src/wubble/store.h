// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The store of one profile: wubble-core (//wubble/core, across //wubble/bridge.rs) as the one owner of wubble's
// state. Chrome's events and the shell's requests come in as actions (Dispatch); its effects run here, one row of
// kEffects each; its state goes to every hosted window's shell pages as a `state` event when it changes. Saved to
// <profile>/Wubble State on Effect::Persist. A private window's profile (off the record) has a store of its own with no
// file, which follows its profile's store's settings (wubble-core private.rs).

#ifndef WUBBLE_STORE_H_
#define WUBBLE_STORE_H_

#include <memory>
#include <optional>
#include <string>
#include <string_view>

#include "base/callback_list.h"
#include "base/containers/circular_deque.h"
#include "base/containers/span.h"
#include "base/types/expected.h"
#include "base/files/important_file_writer.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/supports_user_data.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "chrome/browser/media/webrtc/media_stream_capture_indicator.h"
#include "third_party/rust/cxx/v1/cxx.h"
#include "ui/base/page_transition_types.h"
#include "wubble/bridge.rs.h"
#include "wubble/busy.h"
#include "wubble/scheme.h"
#include "wubble/updates.h"

class GURL;
class Profile;

namespace base {
class SequencedTaskRunner;
}

namespace content {
class WebContents;
}

namespace tabs {
class TabInterface;
}

namespace wubble {

class MutedSites;

// An action for Dispatch: {type: ...}, the rest set by the caller.
inline base::DictValue Action(std::string_view type) {
  return base::DictValue().Set("type", type);
}

// Bytes for the bridge (bridge.rs): every input crosses as bytes, never as rust::Str, which aborts the browser on text
// that is not UTF-8.
inline rust::Slice<const uint8_t> Bytes(std::string_view text) {
  const base::span<const uint8_t> bytes = base::as_byte_span(text);
  return rust::Slice<const uint8_t>(bytes.data(), bytes.size());
}

// The sidebar row a tab shows, as its session data keeps it (kWubbleRowKey in //wubble/hooks.h): stamped by
// Effect::StampRow, or brought back with the tab by Chrome's session restore. A stamped tab is reported as TabRestored.
std::optional<std::string> RowOf(content::WebContents* contents);
// A peek's tab is stamped with this instead of a row: Chrome's session restore brings a peek open at quit back with
// it, and the store closes it (PeekRestored).
inline constexpr char kPeekStamp[] = "peek";
void SetRowOf(content::WebContents* contents, std::string row);
// Stamps `tab` with `row` (SetRowOf) and puts the row into the tab's session data, so Chrome's session restore brings
// the tab back as that row: Effect::StampRow, and again when Chrome replaces a tab's WebContents (a discard).
void StampRow(Profile* profile, tabs::TabInterface* tab, const std::string& row);

// The store's Transition (action.rs) for Chrome's `transition`, and back: one table both ways.
std::string_view TransitionName(ui::PageTransition transition);
ui::PageTransition TransitionOf(std::string_view name);

// The action a page asks the store for ({action} in `args`) when its type is one `page` may send (each page's own list:
// BOTTOM's kShellActions in host_view.cc, the settings page's in pages.cc), else why not.
base::expected<base::DictValue, std::string> ActionOf(const base::DictValue& args,
                                                      base::span<const std::string_view> page);

// Whether the store opens `url` coming by `transition` (kOpenable in store.cc): the gate of Effect::OpenTab and
// Effect::Navigate, and of the host's opens, so a page the store does not open never becomes a row.
bool Opens(const GURL& url, ui::PageTransition transition);
// Whether a drop on the shell opens `url` (kOpenable's drop column), dragged from a page (`from_page`) or from
// another app: it then opens as Dropped.
bool Droppable(const GURL& url, bool from_page);

// Milliseconds on the clock the store's sleep policy reads (TabHidden, Tick): monotonic, so a changed wall clock
// never wakes or sleeps a tab.
double NowMs();
// The container (Brave's, behind Helium's flag "helium-containers") `contents` is in: empty for the default
// partition, and always while the flag is off (containers' own lookup CHECKs the flag).
std::string ContainerOf(content::WebContents* contents);
// The wall clock (whole ms since the Unix epoch: the store reads `wall` as an integer) the store's archive reads (TabHidden, Tick: `wall`): when a row was last
// visited survives a restart.
double WallMs();

class Store : public base::SupportsUserData::Data,
              public base::ImportantFileWriter::DataSerializer,
              public MediaStreamCaptureIndicator::Observer {
 public:
  // The profile's store, made with its first hosted window; its file is read before the first action runs.
  static Store& Of(Profile* profile);
  // `profile`'s store if it has one (it is never made here): for hooks that run for every profile.
  static Store* Find(Profile* profile);

  explicit Store(Profile* profile);
  Store(const Store&) = delete;
  Store& operator=(const Store&) = delete;
  ~Store() override;

  // Runs an action: reduce, then its effects in order, in a task of its own (never inside the caller, which may be
  // one of Chrome's tab strip notifications). Queued while the file loads and while an earlier action's effects run
  // (they report back into here), so every action sees the effects of the ones before it.
  void Dispatch(base::DictValue action);

  // The state as the shell reads it (null until the file is read). `saved.archived` is only the count of archived rows:
  // ArchivedJson has them.
  const base::Value& state() const { return state_; }
  // The archived rows, newest first, as JSON (archive.rs Archived: {url, title, archived_at_ms, row, space}), for the
  // Archive page's handler; read it again when the state changes.
  std::string ArchivedJson() const { return std::string(core_->archived_json()); }
  // Runs `changed` after each change of the state while the subscription lives (the wubble pages' handlers; the
  // hosted windows hear it through WubbleHostView::StateChanged).
  base::CallbackListSubscription Subscribe(base::RepeatingClosure changed) {
    return listeners_.Add(std::move(changed));
  }
  // The theme the page at `url` is shown as (pagetools.rs theme_of): auto, dark or light.
  std::string PageTheme(std::string_view url) const { return std::string(core_->page_theme(Bytes(url))); }
  // What pages whose theme leaves it are told to prefer (state.rs Scheme): Light, Dark or System (the device's).
  std::string PageScheme() const { return std::string(core_->page_scheme()); }
  // The request of the Effect::OpenTab running now: the tab Chrome inserts meanwhile is its answer.
  std::optional<double> opening() const { return opening_; }

 private:
  // kLoading until the file is read; kPosted while a task to run the queue is on its way; kRunning while actions and
  // their effects run.
  enum class Phase { kLoading, kIdle, kPosted, kRunning };

  // Every effect type is a row here; a new effect is a new row.
  struct EffectRow {
    std::string_view type;
    void (*run)(Store& store, const base::DictValue& effect);
  };
  static const EffectRow kEffects[];

  void Loaded(std::optional<std::string> saved);
  // A private store: its profile's store changed; the settings follow (Action::Private).
  void Follow();
  // Dispatch's: an action as JSON.
  void Enqueue(std::string action);
  void Run();
  void Schedule();

  // base::ImportantFileWriter::DataSerializer:
  std::optional<std::string> SerializeData() override;
  // MediaStreamCaptureIndicator::Observer: any capture keeps the tab awake.
  void OnIsCapturingVideoChanged(content::WebContents* contents, bool) override;
  void OnIsCapturingAudioChanged(content::WebContents* contents, bool) override;
  void OnIsBeingMirroredChanged(content::WebContents* contents, bool) override;
  void OnIsCapturingWindowChanged(content::WebContents* contents, bool) override;
  void OnIsCapturingDisplayChanged(content::WebContents* contents, bool) override;
  void Capture(content::WebContents* contents);

  raw_ptr<Profile> profile_;
  scoped_refptr<base::SequencedTaskRunner> file_runner_;
  // The file: a normal profile's store only (an off-the-record profile has its profile's path, and nothing private is
  // ever written).
  std::optional<base::ImportantFileWriter> writer_;
  rust::Box<core::Store> core_;
  Phase phase_ = Phase::kLoading;
  // The actions waiting, as JSON: the core's own text goes in as it is (Follow's saved document, whose whole-number ms
  // a base::Value would turn into doubles the core does not read as integers).
  base::circular_deque<std::string> queue_;
  std::optional<double> opening_;
  // The state as last published, and parsed.
  std::string published_;
  base::Value state_;
  base::RepeatingClosureList listeners_;
  // The next Tick, at deadline_ (ms; -1: none).
  base::OneShotTimer tick_;
  int64_t deadline_ = -1;
  scoped_refptr<MediaStreamCaptureIndicator> indicator_;
  // Chrome's muted sites, reported as they change (//wubble/sites.h).
  std::unique_ptr<MutedSites> muted_sites_;
  // Running downloads keep their tabs awake (TabBusy Download).
  busy::Downloads downloads_{profile_, *this};
  // The updater: Wubble opened, and whether the program on disk is still this one (//wubble/updates.h).
  updates::Watch updates_{*this};
  // The system's light or dark (//wubble/scheme.h).
  SystemScheme scheme_{*this};
  // A private store's: its profile's store, the document last followed and the subscription to its changes.
  raw_ptr<Store> parent_;
  std::string followed_;
  base::CallbackListSubscription following_;
  // A normal profile's store: Chrome closing every window, to write the file when the session ends.
  base::CallbackListSubscription ending_;
  base::WeakPtrFactory<Store> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_STORE_H_
