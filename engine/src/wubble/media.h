// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The media downloader's edge (wubble 0.6.6's crates/wubble/src/host/media.rs and crates/wubble-engine/src/{fetch,save}.rs,
// ported): the response hook that lists a page's streams, and the effects of wubble-core's media::downloader
// (Effect::Media): manifest reads, fetches through the tab's partition, the part files, the joins. Which download is in
// which state, what to fetch next and what the controls show are the store's (media/job.rs, media/downloader.rs); this
// only does what an effect says and answers with actions (MediaSeen, MediaResolved, MediaJob, MediaJoiner).
#ifndef WUBBLE_MEDIA_H_
#define WUBBLE_MEDIA_H_

#include <cstdint>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>

#include "base/files/file_path.h"
#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/supports_user_data.h"
#include "base/threading/sequence_bound.h"
#include "base/values.h"
#include "services/data_decoder/public/cpp/data_decoder.h"
#include "url/gurl.h"

class Profile;

namespace network {
class SharedURLLoaderFactory;
class SimpleURLLoader;
}  // namespace network

namespace wubble {

class MediaWriter;

// One per profile with a store, made by the first page that loads (the hook) or the first Media effect.
class MediaHost : public base::SupportsUserData::Data {
 public:
  // Sets the response hook (g_wubble_media_factory, //wubble/hooks.h).
  static void Install();
  static MediaHost& Of(Profile* profile);

  explicit MediaHost(Profile* profile);
  MediaHost(const MediaHost&) = delete;
  MediaHost& operator=(const MediaHost&) = delete;
  ~MediaHost() override;

  // Runs one MediaFx (`{"op": .., ..}`).
  void Run(const base::DictValue& fx);

 private:
  // A download's I/O on this side: where its fetches come from, the keys it holds, its live fetches, what it saved.
  struct Job {
    int tab = -1;
    GURL page;
    std::map<std::string, std::string> keys;
    std::set<int> fetches;
    base::FilePath saved;
  };
  struct OpRow {
    std::string_view op;
    void (MediaHost::*run)(const base::DictValue& fx);
  };
  static const OpRow kOps[];
  class Segment;
  // A text fetch's body (nullopt: it failed, and why).
  using TextDone = base::OnceCallback<void(std::optional<std::string> body, std::string error)>;

  void Resolve(const base::DictValue& fx);
  void Start(const base::DictValue& fx);
  void Playlist(const base::DictValue& fx);
  void Key(const base::DictValue& fx);
  void Fetch(const base::DictValue& fx);
  void Stop(const base::DictValue& fx);
  void Rewind(const base::DictValue& fx);
  void Close(const base::DictValue& fx);
  void Join(const base::DictValue& fx);
  void Discard(const base::DictValue& fx);
  void Reveal(const base::DictValue& fx);

  // `tab`'s partition (the profile's default once the tab is gone).
  scoped_refptr<network::SharedURLLoaderFactory> FactoryOf(int tab);
  GURL PageOf(int tab);
  // A request as `page` makes it: its cookies and site, the page as referrer; `range` a Range header's value.
  std::unique_ptr<network::SimpleURLLoader> Loader(const GURL& url,
                                                   const GURL& page,
                                                   const base::ListValue* headers,
                                                   int load_flags,
                                                   const std::string& range = "");
  // Fetches a body of at most `max` bytes through `tab`'s partition; kept under `job`'s fetches (`job` -1: none).
  void Text(int64_t job, int tab, std::unique_ptr<network::SimpleURLLoader> loader, size_t max, TextDone done);
  void TextLoaded(int id, int64_t job, TextDone done, std::optional<std::string> body);
  void ResolveRead(int tab,
                   int id,
                   std::string url,
                   std::string kind,
                   std::optional<std::string> body,
                   std::string error);
  void DashRead(int tab, int id, std::string url, data_decoder::DataDecoder::ValueOrError tree);
  void Probe(int tab, int id, base::DictValue resolution);
  void ProbeRead(int tab,
                 int id,
                 std::string url,
                 std::string resolution,
                 std::optional<std::string> body,
                 std::string error);
  void PlaylistRead(int64_t job, int track, std::string url, std::optional<std::string> body, std::string error);
  void KeyRead(int64_t job, std::string uri, std::optional<std::string> body, std::string error);
  void SegmentDone(int id, int64_t job, size_t track, size_t index, const std::string& error, uint64_t bytes);
  void Resolved(int tab, int id, base::Value result);
  void Report(int64_t job, base::DictValue input);
  void Joined(int64_t job, base::FilePath saved);

  raw_ptr<Profile> profile_;
  std::map<int64_t, Job> jobs_;
  std::map<int, std::unique_ptr<network::SimpleURLLoader>> texts_;
  std::map<int, std::unique_ptr<Segment>> segments_;
  int loader_ids_ = 0;
  base::SequenceBound<MediaWriter> writer_;
  base::WeakPtrFactory<MediaHost> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_MEDIA_H_
