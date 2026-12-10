// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/media.h"

#include <algorithm>
#include <array>
#include <optional>
#include <set>
#include <utility>

#include "build/build_config.h"
#include "base/command_line.h"
#include "base/containers/span.h"
#include "base/environment.h"
#include "base/files/file.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/function_ref.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/memory/self_deleting.h"
#include "base/path_service.h"
#include "base/process/launch.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/task/bind_post_task.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/platform_util.h"
#include "chrome/browser/profiles/profile.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/web_contents.h"
#include "crypto/aes_cbc.h"
#include "mojo/public/cpp/bindings/pending_receiver.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "mojo/public/cpp/bindings/self_owned_receiver.h"
#include "net/base/load_flags.h"
#include "net/base/net_errors.h"
#include "net/cookies/site_for_cookies.h"
#include "net/http/http_request_headers.h"
#include "net/http/http_response_headers.h"
#include "net/http/http_util.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "services/data_decoder/public/cpp/data_decoder.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/self_deleting_url_loader_factory.h"
#include "services/network/public/cpp/shared_url_loader_factory.h"
#include "services/network/public/cpp/simple_url_loader.h"
#include "services/network/public/cpp/simple_url_loader_stream_consumer.h"
#include "services/network/public/cpp/url_loader_factory_builder.h"
#include "services/network/public/mojom/early_hints.mojom.h"
#include "services/network/public/mojom/fetch_api.mojom-shared.h"
#include "services/network/public/mojom/url_loader.mojom.h"
#include "services/network/public/mojom/url_loader_factory.mojom.h"
#include "services/network/public/mojom/url_response_head.mojom.h"
#include "url/origin.h"
#include "wubble/hooks.h"
#include "wubble/store.h"

namespace wubble {

namespace {

const char kHostKey[] = "wubble-media";
// The most a manifest, playlist or player answer may be (0.6.6 MAX_TEXT), and a key.
constexpr size_t kMaxText = 4 << 20;
constexpr size_t kMaxKey = 64;
// Rounds of GURL::Resolve a parse may ask for: a reference resolved against one resolved before (DASH BaseURLs nest
// MPD > Period > AdaptationSet > Representation) takes a round of its own.
constexpr int kResolveRounds = 8;
// The ffmpeg wubble ships beside its binary (the Mac app's Contents/MacOS), then any on PATH and the usual places
// (0.6.6 save.rs find_ffmpeg and FFMPEG_DIRS: a Mac app's PATH is short, so Homebrew's folders are named).
#if BUILDFLAG(IS_WIN)
constexpr char kBundledFfmpeg[] = "wubble-ffmpeg.exe";
constexpr char kPathFfmpeg[] = "ffmpeg.exe";
constexpr char kPathSeparator[] = ";";
constexpr std::array<std::string_view, 0> kFfmpegDirs = {};
#else
constexpr char kBundledFfmpeg[] = "wubble-ffmpeg";
constexpr char kPathFfmpeg[] = "ffmpeg";
constexpr char kPathSeparator[] = ":";
constexpr std::array<std::string_view, 3> kFfmpegDirs = {"/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"};
#endif
constexpr char kProtected[] = "Protected, cannot be saved";

constexpr net::NetworkTrafficAnnotationTag kAnnotation = net::DefineNetworkTrafficAnnotation("wubble_media", R"(
  semantics {
    sender: "wubble media downloader"
    description:
      "Reads the manifest of a video or audio stream a page plays, to list it in the video controls' save menu, and "
      "fetches the stream's playlists, keys and segments when the user saves it, from the page's own servers with the "
      "page's cookies and the page as referrer. With the 'Look up YouTube video formats' setting on (off by default), "
      "asks YouTube's player API for a YouTube page's formats."
    trigger: "A page plays a stream (its manifest is read again), or the user saves one from the save menu."
    data: "The stream's URLs; the page as referrer; the YouTube video's id when that lookup is on."
    destination: WEBSITE
  }
  policy {
    cookies_allowed: YES
    cookies_store: "user"
    setting: "Settings > Downloads > Save videos (and Look up YouTube video formats)."
    policy_exception_justification: "Not implemented."
  })");

// The store's media settings (Saved.media) while the downloader is on, else null.
const base::DictValue* PrefsOf(Profile* profile) {
  Store* store = profile ? Store::Find(profile) : nullptr;
  const base::Value* state = store ? &store->state() : nullptr;
  const base::DictValue* media =
      state && state->is_dict() ? state->GetDict().FindDictByDottedPath("saved.media") : nullptr;
  return media && media->FindBool("enabled").value_or(false) ? media : nullptr;
}

base::Value Err(std::string_view variant, std::string_view message) {
  return base::Value(base::DictValue().Set("Err", base::DictValue().Set(variant, message)));
}

std::string Json(const base::ValueView value) {
  std::string json;
  base::JSONWriter::Write(value, &json);
  return json;
}

// Runs one of the core's parses that ask for URLs (bridge.rs media_parse) until GURL::Resolve has answered every
// `{"need": [[base, reference], ..]}`: its result, or none when it asks for too many rounds.
base::Value Resolving(base::FunctionRef<rust::String(rust::Slice<const uint8_t>)> parse) {
  base::ListValue resolved;
  for (int round = 0; round < kResolveRounds; ++round) {
    const std::string json = Json(resolved);
    std::optional<base::Value> out = base::JSONReader::Read(std::string(parse(Bytes(json))), base::JSON_PARSE_RFC);
    const base::ListValue* need = out && out->is_dict() ? out->GetDict().FindList("need") : nullptr;
    if (!need) {
      return out ? std::move(*out) : base::Value();
    }
    for (const base::Value& pair : *need) {
      const base::ListValue* p = pair.GetIfList();
      if (!p || p->size() != 2 || !(*p)[0].is_string() || !(*p)[1].is_string()) {
        return base::Value();
      }
      const GURL url = GURL((*p)[0].GetString()).Resolve((*p)[1].GetString());
      resolved.Append(base::ListValue()
                          .Append((*p)[0].Clone())
                          .Append((*p)[1].Clone())
                          .Append(url.is_valid() ? base::Value(url.spec()) : base::Value()));
    }
  }
  return base::Value();
}

// The tab a store action names: a tab handle's value.
int TabIdOf(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  return tab ? tab->GetHandle().raw_value() : -1;
}

// ----- the response hook

// Where a watched factory's responses come from: a frame, or a service worker of `origin`.
struct Source {
  base::WeakPtr<Profile> profile;
  content::GlobalRenderFrameHostId frame;
  bool worker = false;
  url::Origin origin;
};

// The tab a response is for (-1: none): the frame's, or for a service worker the tab detect::worker_tab picks among
// the store's tabs, each in its container. The hook does not say a worker's partition: it is taken for the default
// one, so a container's service worker finds no tab.
int TabFor(Profile* profile, const Source& source) {
  if (!source.worker) {
    content::RenderFrameHost* frame = content::RenderFrameHost::FromID(source.frame);
    return TabIdOf(frame ? content::WebContents::FromRenderFrameHost(frame) : nullptr);
  }
  const base::DictValue* tabs = Store::Find(profile)->state().GetDict().FindDictByDottedPath("session.tabs");
  if (!tabs) {
    return -1;
  }
  base::ListValue live;
  for (const auto [id, tab] : *tabs) {
    int handle = 0;
    tabs::TabInterface* t = base::StringToInt(id, &handle) ? tabs::TabHandle(handle).Get() : nullptr;
    content::WebContents* contents = t ? t->GetContents() : nullptr;
    if (!contents || contents->GetBrowserContext() != profile) {
      continue;
    }
    const base::TimeDelta active = contents->GetLastActiveTime() - base::Time::UnixEpoch();
    live.Append(base::DictValue()
                    .Set("tab", handle)
                    .Set("container", ContainerOf(contents))
                    .Set("origin", contents->GetPrimaryMainFrame()->GetLastCommittedOrigin().Serialize())
                    .Set("last_active_ms", static_cast<double>(active.InMilliseconds())));
  }
  const std::string json = Json(live);
  return static_cast<int>(core::media_worker_tab(Bytes(source.origin.Serialize()), Bytes(""), Bytes(json)));
}

// A response's head: listed with the store when detect::classify takes it.
void Seen(const Source& source, const GURL& url, const network::mojom::URLResponseHead& head) {
  Profile* profile = source.profile.get();
  const base::DictValue* prefs = PrefsOf(profile);
  if (!prefs || !head.headers) {
    return;
  }
  const std::string mime = base::ToLowerASCII(head.mime_type);
  const std::string range = head.headers->GetNormalizedHeader("Content-Range").value_or("");
  const bool accepts = head.headers->HasHeaderValue("Accept-Ranges", "bytes");
  const uint64_t min_bytes = static_cast<uint64_t>(std::max(0.0, prefs->FindDouble("min_bytes").value_or(0)));
  const std::string candidate(core::media_classify(Bytes(url.spec()), Bytes(mime), head.headers->response_code(),
                                                   head.content_length, Bytes(range), accepts, min_bytes));
  if (candidate.empty()) {
    return;
  }
  std::optional<base::Value> value = base::JSONReader::Read(candidate, base::JSON_PARSE_RFC);
  const int tab = TabFor(profile, source);
  if (value && tab >= 0) {
    Store::Find(profile)->Dispatch(Action("MediaSeen").Set("tab", tab).Set("candidate", std::move(*value)));
  }
}

// A request's client, between the network and the page: passes everything on, and shows the response's head to
// `seen` on the way (the URL after redirects).
class WatchedClient : public network::mojom::URLLoaderClient {
 public:
  WatchedClient(mojo::PendingRemote<network::mojom::URLLoaderClient> client, GURL url, Source source)
      : client_(std::move(client)), url_(std::move(url)), source_(std::move(source)) {}

  void OnReceiveEarlyHints(network::mojom::EarlyHintsPtr early_hints) override {
    client_->OnReceiveEarlyHints(std::move(early_hints));
  }
  void OnReceiveResponse(network::mojom::URLResponseHeadPtr head,
                         mojo::ScopedDataPipeConsumerHandle body,
                         std::optional<mojo_base::BigBuffer> cached_metadata) override {
    Seen(source_, url_, *head);
    client_->OnReceiveResponse(std::move(head), std::move(body), std::move(cached_metadata));
  }
  void OnReceiveRedirect(const net::RedirectInfo& redirect_info, network::mojom::URLResponseHeadPtr head) override {
    url_ = redirect_info.new_url;
    client_->OnReceiveRedirect(redirect_info, std::move(head));
  }
  void OnUploadProgress(int64_t current_position, int64_t total_size, OnUploadProgressCallback callback) override {
    client_->OnUploadProgress(current_position, total_size, std::move(callback));
  }
  void OnTransferSizeUpdated(int32_t transfer_size_diff) override {
    client_->OnTransferSizeUpdated(transfer_size_diff);
  }
  void OnComplete(const network::URLLoaderCompletionStatus& status) override { client_->OnComplete(status); }

 private:
  mojo::Remote<network::mojom::URLLoaderClient> client_;
  GURL url_;
  const Source source_;
};

// The proxy the hook appends to a page's or service worker's factory, after
// chrome/browser/contextual_tasks/contextual_tasks_url_loader_factory_interceptor.cc's
// ContextualTasksProxyingURLLoaderFactory (Chromium, BSD-3-Clause): requests go on untouched, the loader pipe straight
// to the network; only the client of a request that may carry a stream (a fetch or XHR, a media element's, a
// <track>'s) is watched.
class WatchingFactory : public network::SelfDeletingURLLoaderFactory {
 public:
  WatchingFactory(mojo::PendingReceiver<network::mojom::URLLoaderFactory> receiver,
                  mojo::PendingRemote<network::mojom::URLLoaderFactory> target,
                  Source source,
                  base::SelfDeletingPassKey key)
      : network::SelfDeletingURLLoaderFactory(std::move(receiver), key), source_(std::move(source)) {
    target_.Bind(std::move(target));
    target_.set_disconnect_handler(
        base::BindOnce(&WatchingFactory::DisconnectReceiversAndDestroy, base::Unretained(this)));
  }

  void CreateLoaderAndStart(mojo::PendingReceiver<network::mojom::URLLoader> loader,
                            int32_t request_id,
                            uint32_t options,
                            const network::ResourceRequest& request,
                            mojo::PendingRemote<network::mojom::URLLoaderClient> client,
                            const net::MutableNetworkTrafficAnnotationTag& traffic_annotation) override {
    using Destination = network::mojom::RequestDestination;
    static constexpr Destination kWatched[] = {Destination::kEmpty, Destination::kAudio, Destination::kVideo,
                                               Destination::kTrack};
    if (request.url.SchemeIsHTTPOrHTTPS() && std::ranges::find(kWatched, request.destination) != std::end(kWatched)) {
      mojo::PendingRemote<network::mojom::URLLoaderClient> watched;
      mojo::MakeSelfOwnedReceiver(std::make_unique<WatchedClient>(std::move(client), request.url, source_),
                                  watched.InitWithNewPipeAndPassReceiver());
      client = std::move(watched);
    }
    target_->CreateLoaderAndStart(std::move(loader), request_id, options, request, std::move(client),
                                  traffic_annotation);
  }

 private:
  ~WatchingFactory() override = default;

  const Source source_;
  mojo::Remote<network::mojom::URLLoaderFactory> target_;
};

// The hook (g_wubble_media_factory): a watching proxy while the profile's store has the downloader on. A factory made
// while it is off stays unwatched until its frame or worker makes a new one.
void WatchFactory(content::BrowserContext* context,
                  content::RenderFrameHost* frame,
                  bool worker,
                  const url::Origin& request_initiator,
                  network::URLLoaderFactoryBuilder& factory_builder) {
  Profile* profile = Profile::FromBrowserContext(context);
  if (!PrefsOf(profile) || (!worker && !frame)) {
    return;
  }
  MediaHost::Of(profile);
  Source source{profile->GetWeakPtr(), frame ? frame->GetGlobalId() : content::GlobalRenderFrameHostId(), worker,
                request_initiator};
  auto [receiver, remote] = factory_builder.Append();
  base::MakeSelfDeleting<WatchingFactory>(std::move(receiver), std::move(remote), std::move(source));
}

// ----- the part files

// A segment's AES-128 key and IV.
struct SegmentKey {
  std::string key;
  std::array<uint8_t, 16> iv{};
};

std::vector<std::string> Strings(const base::ListValue* list) {
  std::vector<std::string> out;
  for (size_t i = 0; list && i < list->size(); ++i) {
    out.push_back((*list)[i].is_string() ? (*list)[i].GetString() : std::string());
  }
  return out;
}

}  // namespace

// The downloads' files, on a sequence of their own (0.6.6 save.rs Files and Writer, ported): each track's part file
// takes its segments in order, holding one that arrives early, decrypting a keyed one whole; a rewind cuts the file
// back to a segment boundary; a join makes the saved file with ffmpeg (stream copy) or keeps the tracks.
class MediaWriter {
 public:
  using Report = base::RepeatingCallback<void(int64_t job, base::DictValue input)>;
  using Saved = base::RepeatingCallback<void(int64_t job, base::FilePath saved)>;

  MediaWriter(Report report, Saved saved, base::OnceCallback<void(bool)> joiner)
      : report_(std::move(report)), saved_(std::move(saved)), ffmpeg_(FindFfmpeg()) {
    std::move(joiner).Run(!ffmpeg_.empty());
  }

  // Makes the folder and reserves `file` there (an empty file under a free name), the parts beside it.
  void Start(int64_t job, base::FilePath dir, std::string file, size_t tracks) {
    const auto refuse = [&](std::string why) { report_.Run(job, base::DictValue().Set("Refused", why)); };
    const base::FilePath name = base::FilePath::FromUTF8Unsafe(file);
    if (file.empty() || name.BaseName() != name || name.ReferencesParent() || dir.empty()) {
      return refuse(base::StrCat({"cannot save as ", file}));
    }
    if (!base::CreateDirectory(dir) || !base::PathIsWritable(dir)) {
      return refuse(base::StrCat({dir.AsUTF8Unsafe(), " cannot be written to"}));
    }
    const base::FilePath output = base::GetUniquePath(dir.Append(name));
    if (output.empty() || !base::WriteFile(output, "")) {
      return refuse(base::StrCat({"no free name for ", file, " in ", dir.AsUTF8Unsafe()}));
    }
    Files& files = jobs_[job];
    files.dir = dir;
    files.output = output;
    for (size_t i = 0; i < tracks; ++i) {
      files.tracks.push_back(Track{output.AddExtensionASCII("part" + base::NumberToString(i))});
    }
  }

  void Begin(int64_t job, size_t track, size_t index, std::optional<SegmentKey> key) {
    if (Track* t = TrackOf(job, track); t && index >= t->ends.size()) {
      t->held[index] = Held{std::move(key)};
    }
  }

  void Chunk(int64_t job, size_t track, size_t index, std::string bytes) {
    Track* t = TrackOf(job, track);
    if (!t || !t->held.contains(index)) {
      return;
    }
    auto held = t->held.find(index);
    // The segment next in line, unkeyed, goes straight to the file; the others wait for their turn.
    if (index == t->ends.size() && !held->second.key && held->second.bytes.empty()) {
      return Check(job, t->Append(bytes));
    }
    held->second.bytes += bytes;
  }

  void End(int64_t job, size_t track, size_t index) {
    Track* t = TrackOf(job, track);
    if (!t) {
      return;
    }
    if (auto held = t->held.find(index); held != t->held.end()) {
      held->second.done = true;
    }
    Check(job, t->Flush());
  }

  void Rewind(int64_t job, size_t track, size_t keep) {
    if (Track* t = TrackOf(job, track)) {
      std::erase_if(t->held, [keep](const auto& held) { return held.first >= keep; });
      t->ends.resize(std::min(t->ends.size(), keep));
      Check(job, t->Open() && t->file.SetLength(t->Length()) ? "" : "cannot cut back the part file");
    }
  }

  void Close(int64_t job, size_t track) {
    if (Track* t = TrackOf(job, track)) {
      const bool synced = t->Open() && t->file.Flush();
      t->file.Close();
      Check(job, synced ? "" : "cannot write the part file");
    }
  }

  // Joins the tracks into `file`; `fallback`: the names the tracks keep when they cannot be joined. `periods`: per
  // track, the segments that begin a period after the first (cut and joined with ffmpeg's concat demuxer).
  void Join(int64_t job,
            std::string file,
            std::string container,
            std::vector<std::string> fallback,
            bool remux,
            std::vector<std::vector<size_t>> periods) {
    auto found = jobs_.find(job);
    if (found == jobs_.end()) {
      return;
    }
    Files& files = found->second;
    std::vector<base::FilePath> parts;
    std::vector<std::vector<int64_t>> cuts;
    for (size_t i = 0; i < files.tracks.size(); ++i) {
      Track& t = files.tracks[i];
      t.file.Close();
      parts.push_back(t.path);
      std::vector<int64_t>& at = cuts.emplace_back();
      for (size_t start : i < periods.size() ? periods[i] : std::vector<size_t>()) {
        if (start >= 1 && start - 1 < t.ends.size()) {
          at.push_back(t.ends[start - 1]);
        }
      }
    }
    files.tracks.clear();
    // The reserved name is free again for the join to take (or a conversion's own name).
    base::DeleteFile(files.output);
    const auto path = [&](const std::string& name) {
      return base::GetUniquePath(files.dir.Append(base::FilePath::FromUTF8Unsafe(name).BaseName()));
    };
    Joining joining{path(file), container};
    for (const std::string& name : fallback) {
      joining.fallback.push_back(path(name));
    }
    joining.remux = remux;
    std::string said;
    std::string error = joining.output.empty() ? "no free name to save as" : "";
    if (error.empty()) {
      error = RunJoin(joining, parts, cuts, files.saved, said);
    }
    base::DictValue result;
    result.Set("result", error.empty() ? base::Value(base::DictValue().Set("Ok", base::Value()))
                                       : base::Value(base::DictValue().Set("Err", error)));
    result.Set("said", said.empty() ? base::Value() : base::Value(said));
    if (!files.saved.empty()) {
      saved_.Run(job, files.saved.front());
    }
    report_.Run(job, base::DictValue().Set("Joined", std::move(result)));
  }

  // Deletes the job's part files, its reserved name and what a join saved.
  void Discard(int64_t job) {
    auto found = jobs_.find(job);
    if (found == jobs_.end()) {
      return;
    }
    for (Track& t : found->second.tracks) {
      t.file.Close();
      base::DeleteFile(t.path);
    }
    base::DeleteFile(found->second.output);
    for (const base::FilePath& saved : found->second.saved) {
      base::DeleteFile(saved);
    }
    jobs_.erase(found);
  }

 private:
  struct Held {
    std::optional<SegmentKey> key;
    std::string bytes;
    bool done = false;
  };
  struct Track {
    base::FilePath path;
    base::File file;
    // Where each segment written so far ends in the file.
    std::vector<int64_t> ends;
    std::map<size_t, Held> held;

    int64_t Length() const { return ends.empty() ? 0 : ends.back(); }
    bool Open() {
      if (!file.IsValid()) {
        file.Initialize(path, base::File::FLAG_OPEN_ALWAYS | base::File::FLAG_WRITE);
        if (!file.IsValid() || !file.SetLength(Length())) {
          file.Close();
          return false;
        }
      }
      return true;
    }
    std::string Append(std::string_view bytes) {
      const bool written = Open() && file.Seek(base::File::FROM_END, 0) >= 0 &&
                           file.WriteAtCurrentPosAndCheck(base::as_byte_span(bytes));
      return written ? "" : base::StrCat({"cannot write ", path.BaseName().AsUTF8Unsafe()});
    }
    // Writes the held segments that are next in line and whole.
    std::string Flush() {
      for (auto next = held.find(ends.size()); next != held.end() && next->second.done; next = held.find(ends.size())) {
        Held segment = std::move(next->second);
        held.erase(next);
        if (segment.key) {
          std::optional<std::vector<uint8_t>> plain =
              crypto::aes_cbc::Decrypt(base::as_byte_span(segment.key->key), segment.key->iv,
                                       base::as_byte_span(segment.bytes));
          if (!plain) {
            return "a segment does not decrypt";
          }
          segment.bytes.assign(plain->begin(), plain->end());
        }
        if (std::string error = Append(segment.bytes); !error.empty()) {
          return error;
        }
        ends.push_back(file.GetLength());
      }
      return "";
    }
  };
  struct Files {
    base::FilePath dir;
    base::FilePath output;
    std::vector<Track> tracks;
    std::vector<base::FilePath> saved;
  };
  struct Joining {
    base::FilePath output;
    std::string container;
    std::vector<base::FilePath> fallback;
    bool remux = false;
  };

  Track* TrackOf(int64_t job, size_t track) {
    auto found = jobs_.find(job);
    return found != jobs_.end() && track < found->second.tracks.size() ? &found->second.tracks[track] : nullptr;
  }

  void Check(int64_t job, const std::string& error) {
    if (!error.empty()) {
      report_.Run(job, base::DictValue().Set("Failed", error));
    }
  }

  static base::FilePath FindFfmpeg() {
    std::unique_ptr<base::Environment> env = base::Environment::Create();
    if (std::optional<std::string> chosen = env->GetVar("WUBBLE_FFMPEG")) {
      const base::FilePath path = base::FilePath::FromUTF8Unsafe(*chosen);
      return base::PathExists(path) && !base::DirectoryExists(path) ? path : base::FilePath();
    }
    std::vector<base::FilePath> candidates;
    if (base::FilePath exe; base::PathService::Get(base::DIR_EXE, &exe)) {
      candidates.push_back(exe.AppendASCII(kBundledFfmpeg));
    }
    const std::string path_var = env->GetVar("PATH").value_or("");
    for (std::string_view dir : base::SplitStringPiece(path_var, kPathSeparator, base::TRIM_WHITESPACE,
                                                       base::SPLIT_WANT_NONEMPTY)) {
      candidates.push_back(base::FilePath::FromUTF8Unsafe(dir).AppendASCII(kPathFfmpeg));
    }
    for (std::string_view dir : kFfmpegDirs) {
      candidates.push_back(base::FilePath::FromUTF8Unsafe(dir).AppendASCII(kPathFfmpeg));
    }
    const auto found = std::ranges::find_if(
        candidates, [](const base::FilePath& p) { return base::PathExists(p) && !base::DirectoryExists(p); });
    return found == candidates.end() ? base::FilePath() : *found;
  }

  // ffmpeg with 0.6.6's base arguments; empty, or the last line it said.
  std::string Ffmpeg(const std::vector<std::string>& args) const {
    if (ffmpeg_.empty()) {
      return "no ffmpeg";
    }
    base::CommandLine command(ffmpeg_);
    for (const char* arg : {"-hide_banner", "-loglevel", "error", "-nostdin", "-y"}) {
      command.AppendArg(arg);
    }
    for (const std::string& arg : args) {
      command.AppendArg(arg);
    }
    std::string said;
    if (base::GetAppOutputAndError(command, &said)) {
      return "";
    }
    std::vector<std::string_view> lines =
        base::SplitStringPiece(said, "\n", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY);
    return lines.empty() ? "it failed" : std::string(lines.back().substr(0, 160));
  }

  static std::string Rename(const base::FilePath& from, const base::FilePath& to) {
    return base::Move(from, to) ? "" : base::StrCat({"cannot save ", to.AsUTF8Unsafe()});
  }

  // A track of several periods, cut at `cuts` and joined with the concat demuxer (0.6.6 join_periods): the joined
  // file, or empty with `why`.
  base::FilePath JoinPeriods(const base::FilePath& part,
                             const std::vector<int64_t>& cuts,
                             const std::string& container,
                             std::string& why) const {
    const auto with = [&](std::string suffix) { return part.AddExtensionASCII(suffix); };
    std::string data;
    if (!base::ReadFileToString(part, &data)) {
      why = base::StrCat({"cannot read ", part.AsUTF8Unsafe()});
      return base::FilePath();
    }
    std::vector<size_t> bounds = {0};
    for (int64_t cut : cuts) {
      bounds.push_back(std::max(bounds.back(), std::min(static_cast<size_t>(cut), data.size())));
    }
    bounds.push_back(data.size());
    std::vector<base::FilePath> pieces;
    std::string list;
    for (size_t i = 0; i + 1 < bounds.size(); ++i) {
      const base::FilePath& piece = pieces.emplace_back(with(".p" + base::NumberToString(i)));
      if (!base::WriteFile(piece, std::string_view(data).substr(bounds[i], bounds[i + 1] - bounds[i]))) {
        why = "cannot write a period";
      }
      std::string quoted;
      // the concat list reads a backslash as an escape: slashes on every platform
      base::ReplaceChars(piece.NormalizePathSeparatorsTo('/').AsUTF8Unsafe(), "'", "'\\''", &quoted);
      list += base::StrCat({"file '", quoted, "'\n"});
    }
    const base::FilePath listed = with(".list");
    const base::FilePath output = with(".periods");
    if (why.empty() && !base::WriteFile(listed, list)) {
      why = "cannot write the period list";
    }
    if (why.empty()) {
      why = Ffmpeg({"-f", "concat", "-safe", "0", "-i", listed.AsUTF8Unsafe(), "-map", "0", "-c", "copy", "-f",
                    container == "Webm" ? "webm" : "mp4", output.AsUTF8Unsafe()});
    }
    for (const base::FilePath& f : pieces) {
      base::DeleteFile(f);
    }
    base::DeleteFile(listed);
    if (!why.empty()) {
      base::DeleteFile(output);
      return base::FilePath();
    }
    base::DeleteFile(part);
    return output;
  }

  // 0.6.6 run_join and join_parts: the error, or empty with `saved` (and `said` when the files are not what was asked
  // for).
  std::string RunJoin(const Joining& join,
                      std::vector<base::FilePath> parts,
                      const std::vector<std::vector<int64_t>>& cuts,
                      std::vector<base::FilePath>& saved,
                      std::string& said) const {
    std::string kept_whole;
    for (size_t i = 0; i < parts.size() && i < cuts.size(); ++i) {
      if (cuts[i].empty()) {
        continue;
      }
      std::string why;
      if (base::FilePath joined = JoinPeriods(parts[i], cuts[i], join.container, why); !joined.empty()) {
        parts[i] = joined;
        continue;
      }
      kept_whole = base::StrCat(
          {"could not join the stream's periods (", why, "): saved as one file, which may stop after the first"});
    }
    const std::string error = JoinParts(join, parts, saved, said);
    if (!kept_whole.empty()) {
      said = said.empty() ? kept_whole : base::StrCat({said, "; ", kept_whole});
    }
    return error;
  }

  std::string JoinParts(const Joining& join,
                        const std::vector<base::FilePath>& parts,
                        std::vector<base::FilePath>& saved,
                        std::string& said) const {
    if (parts.size() == 1 && join.remux) {
      const std::string why =
          Ffmpeg({"-i", parts[0].AsUTF8Unsafe(), "-map", "0:v?", "-map", "0:a?", "-c", "copy", "-movflags", "+faststart",
                  join.output.AsUTF8Unsafe()});
      if (why.empty()) {
        base::DeleteFile(parts[0]);
        saved = {join.output};
        return "";
      }
      base::DeleteFile(join.output);
      if (join.fallback.empty()) {
        return "nothing to keep";
      }
      saved = {join.fallback[0]};
      if (why != "no ffmpeg") {
        said = base::StrCat({"could not convert to MP4 (", why, "): saved as it came"});
      }
      return Rename(parts[0], join.fallback[0]);
    }
    if (parts.size() == 1 && join.container == "Vtt") {
      std::string text;
      if (!base::ReadFileToString(parts[0], &text)) {
        return base::StrCat({"cannot read ", parts[0].AsUTF8Unsafe()});
      }
      if (!base::WriteFile(join.output, std::string(core::media_merge_webvtt(Bytes(text))))) {
        return base::StrCat({"cannot save ", join.output.AsUTF8Unsafe()});
      }
      base::DeleteFile(parts[0]);
      saved = {join.output};
      return "";
    }
    if (parts.size() == 1) {
      saved = {join.output};
      return Rename(parts[0], join.output);
    }
    if (parts.size() != 2) {
      return "nothing to join";
    }
    std::vector<std::string> args = {"-i", parts[0].AsUTF8Unsafe(), "-i", parts[1].AsUTF8Unsafe(), "-map", "0:v:0", "-map", "1:a:0",
                                     "-c", "copy"};
    if (join.container == "Mp4") {
      args.insert(args.end(), {"-movflags", "+faststart"});
    }
    args.push_back(join.output.AsUTF8Unsafe());
    std::string why = Ffmpeg(args);
    if (why.empty()) {
      base::DeleteFile(parts[0]);
      base::DeleteFile(parts[1]);
      saved = {join.output};
      return "";
    }
    base::DeleteFile(join.output);
    why = why == "no ffmpeg" ? "no ffmpeg to join them" : base::StrCat({"joining failed: ", why});
    for (size_t i = 0; i < parts.size() && i < join.fallback.size(); ++i) {
      if (std::string error = Rename(parts[i], join.fallback[i]); !error.empty()) {
        return error;
      }
      saved.push_back(join.fallback[i]);
    }
    said = base::StrCat({why, ": video and audio saved as two files"});
    return "";
  }

  Report report_;
  Saved saved_;
  const base::FilePath ffmpeg_;
  std::map<int64_t, Files> jobs_;
};

// One segment's fetch (0.6.6 fetch.rs, its verdict on the answer): streamed into the writer, each piece taken before
// the next is read.
class MediaHost::Segment : public network::SimpleURLLoaderStreamConsumer {
 public:
  Segment(MediaHost* host,
          int id,
          int64_t job,
          size_t track,
          size_t index,
          bool ranged,
          bool check,
          std::unique_ptr<network::SimpleURLLoader> loader)
      : host_(host),
        id_(id),
        job_(job),
        track_(track),
        index_(index),
        ranged_(ranged),
        check_(check),
        loader_(std::move(loader)) {
    loader_->SetOnResponseStartedCallback(base::BindOnce(&Segment::Started, base::Unretained(this)));
  }

  network::SimpleURLLoader* loader() { return loader_.get(); }

  void OnDataReceived(std::string_view data, base::OnceClosure resume) override {
    if (!error_.empty()) {
      return std::move(resume).Run();
    }
    // The guard behind the manifest's markers: an MP4 stream whose start names encryption is protected, and stops
    // before anything is saved. The store's Stop ends this fetch.
    if (std::exchange(check_, false) && core::media_looks_encrypted(Bytes(data))) {
      return host_->Report(job_, base::DictValue().Set("Refused", kProtected));
    }
    bytes_ += data.size();
    host_->writer_.AsyncCall(&MediaWriter::Chunk)
        .WithArgs(job_, track_, index_, std::string(data))
        .Then(std::move(resume));
  }

  void OnComplete(bool success) override {
    if (error_.empty() && !success) {
      const int code = loader_->ResponseInfo() && loader_->ResponseInfo()->headers
                           ? loader_->ResponseInfo()->headers->response_code()
                           : 0;
      error_ = loader_->NetError() == net::ERR_HTTP_RESPONSE_CODE_FAILURE && code
                   ? base::StrCat({"HTTP ", base::NumberToString(code)})
                   : net::ErrorToShortString(loader_->NetError());
    }
    host_->SegmentDone(id_, job_, track_, index_, error_, bytes_);
  }

  void OnRetry(base::OnceClosure start_retry) override {}

 private:
  // 0.6.6 fetch.rs accepted: 2xx, and 206 when a range was asked.
  void Started(const GURL&, const network::mojom::URLResponseHead& head) {
    const int status = head.headers ? head.headers->response_code() : 0;
    if (ranged_ && status != 206 && status / 100 == 2) {
      error_ = "the server ignored the byte range";
    }
  }

  raw_ptr<MediaHost> host_;
  const int id_;
  const int64_t job_;
  const size_t track_;
  const size_t index_;
  const bool ranged_;
  bool check_;
  std::unique_ptr<network::SimpleURLLoader> loader_;
  std::string error_;
  uint64_t bytes_ = 0;
};

// What each MediaFx op does (media/downloader.rs MediaFx): one row per op.
const MediaHost::OpRow MediaHost::kOps[] = {
    {"Resolve", &MediaHost::Resolve}, {"Start", &MediaHost::Start},     {"Playlist", &MediaHost::Playlist},
    {"Key", &MediaHost::Key},         {"Fetch", &MediaHost::Fetch},     {"Stop", &MediaHost::Stop},
    {"Rewind", &MediaHost::Rewind},   {"Close", &MediaHost::Close},     {"Join", &MediaHost::Join},
    {"Discard", &MediaHost::Discard}, {"Reveal", &MediaHost::Reveal},
};

// static
void MediaHost::Install() {
  g_wubble_media_factory = &WatchFactory;
}

// static
MediaHost& MediaHost::Of(Profile* profile) {
  if (auto* host = static_cast<MediaHost*>(profile->GetUserData(kHostKey))) {
    return *host;
  }
  auto owned = std::make_unique<MediaHost>(profile);
  MediaHost& host = *owned;
  profile->SetUserData(kHostKey, std::move(owned));
  return host;
}

MediaHost::MediaHost(Profile* profile) : profile_(profile) {
  auto weak = weak_factory_.GetWeakPtr();
  writer_ = base::SequenceBound<MediaWriter>(
      base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::USER_VISIBLE, base::TaskShutdownBehavior::SKIP_ON_SHUTDOWN}),
      base::BindPostTaskToCurrentDefault(base::BindRepeating(&MediaHost::Report, weak)),
      base::BindPostTaskToCurrentDefault(base::BindRepeating(&MediaHost::Joined, weak)),
      base::BindPostTaskToCurrentDefault(base::BindOnce(
          [](base::WeakPtr<MediaHost> host, bool can_join) {
            if (Store* store = host ? Store::Find(host->profile_) : nullptr) {
              store->Dispatch(Action("MediaJoiner").Set("can_join", can_join));
            }
          },
          weak)));
}

MediaHost::~MediaHost() = default;

void MediaHost::Run(const base::DictValue& fx) {
  const std::string* op = fx.FindString("op");
  const auto* row = op ? std::ranges::find(kOps, *op, &OpRow::op) : std::end(kOps);
  if (row != std::end(kOps)) {
    (this->*row->run)(fx);
  }
}

// ----- fetching

scoped_refptr<network::SharedURLLoaderFactory> MediaHost::FactoryOf(int tab) {
  tabs::TabInterface* t = tabs::TabHandle(tab).Get();
  content::WebContents* contents = t ? t->GetContents() : nullptr;
  content::StoragePartition* partition = contents && contents->GetBrowserContext() == profile_
                                             ? contents->GetPrimaryMainFrame()->GetStoragePartition()
                                             : profile_->GetDefaultStoragePartition();
  return partition->GetURLLoaderFactoryForBrowserProcess();
}

std::unique_ptr<network::SimpleURLLoader> MediaHost::Loader(const GURL& url,
                                                            const GURL& page,
                                                            const base::ListValue* headers,
                                                            int load_flags,
                                                            const std::string& range) {
  auto request = std::make_unique<network::ResourceRequest>();
  request->url = url;
  // As the page asks: its cookies, its site, the page as referrer.
  request->referrer = page;
  request->site_for_cookies = net::SiteForCookies::FromUrl(page);
  request->request_initiator = url::Origin::Create(page);
  request->credentials_mode = network::mojom::CredentialsMode::kInclude;
  request->load_flags = load_flags;
  for (size_t i = 0; headers && i < headers->size(); ++i) {
    const base::ListValue* pair = (*headers)[i].GetIfList();
    if (pair && pair->size() == 2 && (*pair)[0].is_string() && (*pair)[1].is_string() &&
        net::HttpUtil::IsValidHeaderName((*pair)[0].GetString()) &&
        net::HttpUtil::IsValidHeaderValue((*pair)[1].GetString()) &&
        net::HttpUtil::IsSafeHeader((*pair)[0].GetString(), (*pair)[1].GetString())) {
      request->headers.SetHeader((*pair)[0].GetString(), (*pair)[1].GetString());
    }
  }
  if (!range.empty()) {
    request->headers.SetHeader(net::HttpRequestHeaders::kRange, range);
  }
  return network::SimpleURLLoader::Create(std::move(request), kAnnotation);
}

void MediaHost::Text(int64_t job,
                     int tab,
                     std::unique_ptr<network::SimpleURLLoader> loader,
                     size_t max,
                     TextDone done) {
  const int id = ++loader_ids_;
  network::SimpleURLLoader* raw = loader.get();
  texts_[id] = std::move(loader);
  if (job >= 0) {
    jobs_[job].fetches.insert(id);
  }
  raw->DownloadToString(FactoryOf(tab).get(),
                        base::BindOnce(&MediaHost::TextLoaded, weak_factory_.GetWeakPtr(), id, job, std::move(done)),
                        max);
}

void MediaHost::TextLoaded(int id, int64_t job, TextDone done, std::optional<std::string> body) {
  auto node = texts_.extract(id);
  if (node.empty()) {
    return;
  }
  if (auto found = jobs_.find(job); found != jobs_.end()) {
    found->second.fetches.erase(id);
  }
  const network::SimpleURLLoader& loader = *node.mapped();
  const int code = loader.ResponseInfo() && loader.ResponseInfo()->headers
                       ? loader.ResponseInfo()->headers->response_code()
                       : 0;
  const std::string error = body ? ""
                            : loader.NetError() == net::ERR_HTTP_RESPONSE_CODE_FAILURE && code
                                ? base::StrCat({"HTTP ", base::NumberToString(code)})
                                : net::ErrorToShortString(loader.NetError());
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(node.mapped()));
  std::move(done).Run(std::move(body), error);
}

void MediaHost::Report(int64_t job, base::DictValue input) {
  if (Store* store = Store::Find(profile_)) {
    store->Dispatch(Action("MediaJob").Set("job", static_cast<double>(job)).Set("input", std::move(input)));
  }
}

void MediaHost::Resolved(int tab, int id, base::Value result) {
  if (!result.is_dict()) {
    result = Err("Failed", "the stream could not be read");
  }
  if (Store* store = Store::Find(profile_)) {
    store->Dispatch(Action("MediaResolved").Set("tab", tab).Set("id", id).Set("result", std::move(result)));
  }
}

// {tab, id, url, kind, page}: the manifest (or YouTube's player answer) read into the stream's variants; an HLS master
// probed through its first media playlist (0.6.6 media_probe): protected, or the segments' container.
void MediaHost::Resolve(const base::DictValue& fx) {
  const int tab = fx.FindInt("tab").value_or(-1);
  const int id = fx.FindInt("id").value_or(-1);
  const std::string url = fx.FindString("url") ? *fx.FindString("url") : "";
  const std::string kind = fx.FindString("kind") ? *fx.FindString("kind") : "";
  const GURL page(fx.FindString("page") ? *fx.FindString("page") : "");
  auto read = base::BindOnce(&MediaHost::ResolveRead, weak_factory_.GetWeakPtr(), tab, id, url, kind);
  if (kind != "YouTube") {
    return Text(-1, tab, Loader(GURL(url), page, nullptr, net::LOAD_SKIP_CACHE_VALIDATION), kMaxText,
                std::move(read));
  }
  // Listed so only with media.youtube on (downloader.rs): YouTube's player API, asked for the video's formats.
  std::optional<base::Value> ask =
      base::JSONReader::Read(std::string(core::media_youtube_request(Bytes(url))), base::JSON_PARSE_RFC);
  const base::DictValue* request = ask && ask->is_dict() ? &ask->GetDict() : nullptr;
  const std::string* to = request ? request->FindString("url") : nullptr;
  const std::string* body = request ? request->FindString("body") : nullptr;
  if (!to || !body) {
    return Resolved(tab, id, Err("Failed", "not a YouTube video"));
  }
  std::unique_ptr<network::SimpleURLLoader> loader = Loader(GURL(*to), page, request->FindList("headers"), 0);
  loader->AttachStringForUpload(*body, "application/json");
  Text(-1, tab, std::move(loader), kMaxText, std::move(read));
}

void MediaHost::ResolveRead(int tab,
                            int id,
                            std::string url,
                            std::string kind,
                            std::optional<std::string> body,
                            std::string error) {
  if (!body) {
    return Resolved(tab, id, Err("Failed", error));
  }
  if (kind == "Dash") {
    // Untrusted XML is parsed out of process; the core reads the tree as JSON.
    return data_decoder::DataDecoder::ParseXmlIsolated(
        *body, data_decoder::mojom::XmlParser::WhitespaceBehavior::kIgnore,
        base::BindOnce(&MediaHost::DashRead, weak_factory_.GetWeakPtr(), tab, id, url));
  }
  base::Value result = Resolving([&](rust::Slice<const uint8_t> resolved) {
    return core::media_parse(Bytes(kind), Bytes(*body), Bytes(url), resolved);
  });
  const base::DictValue* ok = result.is_dict() ? result.GetDict().FindDict("Ok") : nullptr;
  if (kind == "Hls" && ok) {
    return Probe(tab, id, ok->Clone());
  }
  Resolved(tab, id, std::move(result));
}

void MediaHost::DashRead(int tab, int id, std::string url, data_decoder::DataDecoder::ValueOrError tree) {
  if (!tree.has_value()) {
    return Resolved(tab, id, Err("Failed", "the manifest is not XML"));
  }
  const std::string json = Json(*tree);
  Resolved(tab, id, Resolving([&](rust::Slice<const uint8_t> resolved) {
             return core::media_parse(Bytes("Dash"), Bytes(json), Bytes(url), resolved);
           }));
}

void MediaHost::Probe(int tab, int id, base::DictValue resolution) {
  const base::ListValue* variants = resolution.FindList("variants");
  const base::DictValue* first = nullptr;
  for (size_t i = 0; variants && i < variants->size() && !first; ++i) {
    const base::Value& v = (*variants)[i];
    const base::DictValue* source = v.is_dict() ? v.GetDict().FindDict("source") : nullptr;
    first = source && source->FindString("HlsPlaylist") ? &v.GetDict() : nullptr;
  }
  if (!first) {
    return Resolved(tab, id, base::Value(base::DictValue().Set("Ok", std::move(resolution))));
  }
  const std::string url = *first->FindDict("source")->FindString("HlsPlaylist");
  const GURL page = PageOf(tab);
  std::unique_ptr<network::SimpleURLLoader> loader =
      Loader(GURL(url), page, first->FindList("headers"), net::LOAD_SKIP_CACHE_VALIDATION);
  Text(-1, tab, std::move(loader), kMaxText,
       base::BindOnce(&MediaHost::ProbeRead, weak_factory_.GetWeakPtr(), tab, id, url, Json(resolution)));
}

void MediaHost::ProbeRead(int tab,
                          int id,
                          std::string url,
                          std::string resolution,
                          std::optional<std::string> body,
                          std::string error) {
  const std::string text = body.value_or("");
  Resolved(tab, id, Resolving([&](rust::Slice<const uint8_t> resolved) {
             return core::media_probe(Bytes(resolution), Bytes(text), Bytes(url), resolved);
           }));
}

GURL MediaHost::PageOf(int tab) {
  tabs::TabInterface* t = tabs::TabHandle(tab).Get();
  return t && t->GetContents() ? t->GetContents()->GetLastCommittedURL() : GURL();
}

// {job, tab, page, dir, file, tracks}
void MediaHost::Start(const base::DictValue& fx) {
  const int64_t job = static_cast<int64_t>(fx.FindDouble("job").value_or(-1));
  Job& run = jobs_[job];
  run.tab = fx.FindInt("tab").value_or(-1);
  run.page = GURL(fx.FindString("page") ? *fx.FindString("page") : "");
  const std::string* dir = fx.FindString("dir");
  const base::FilePath folder = dir && !dir->empty() ? base::FilePath::FromUTF8Unsafe(*dir)
                                                     : DownloadPrefs::FromBrowserContext(profile_)->DownloadPath();
  writer_.AsyncCall(&MediaWriter::Start)
      .WithArgs(job, folder, fx.FindString("file") ? *fx.FindString("file") : "",
                static_cast<size_t>(fx.FindInt("tracks").value_or(0)));
}

// {job, track, url, headers}: the track's HLS media playlist, expanded into its plan.
void MediaHost::Playlist(const base::DictValue& fx) {
  const int64_t job = static_cast<int64_t>(fx.FindDouble("job").value_or(-1));
  const int track = fx.FindInt("track").value_or(0);
  const std::string url = fx.FindString("url") ? *fx.FindString("url") : "";
  const Job& run = jobs_[job];
  Text(job, run.tab, Loader(GURL(url), run.page, fx.FindList("headers"), 0), kMaxText,
       base::BindOnce(&MediaHost::PlaylistRead, weak_factory_.GetWeakPtr(), job, track, url));
}

void MediaHost::PlaylistRead(int64_t job,
                             int track,
                             std::string url,
                             std::optional<std::string> body,
                             std::string error) {
  base::Value result = body ? Resolving([&](rust::Slice<const uint8_t> resolved) {
    return core::media_parse(Bytes("HlsMedia"), Bytes(*body), Bytes(url), resolved);
  })
                            : Err("Failed", error);
  if (!result.is_dict()) {
    result = Err("Failed", "the playlist could not be read");
  }
  Report(job, base::DictValue().Set("Planned", base::DictValue().Set("track", track).Set("result", std::move(result))));
}

// {job, uri}: an AES-128 key, kept here for the segments it decrypts.
void MediaHost::Key(const base::DictValue& fx) {
  const int64_t job = static_cast<int64_t>(fx.FindDouble("job").value_or(-1));
  const std::string uri = fx.FindString("uri") ? *fx.FindString("uri") : "";
  const Job& run = jobs_[job];
  Text(job, run.tab, Loader(GURL(uri), run.page, nullptr, 0), kMaxKey,
       base::BindOnce(&MediaHost::KeyRead, weak_factory_.GetWeakPtr(), job, uri));
}

void MediaHost::KeyRead(int64_t job, std::string uri, std::optional<std::string> body, std::string error) {
  if (body && body->size() != 16) {
    return Report(job, base::DictValue().Set("Refused", "the stream's key is not an AES-128 key"));
  }
  if (body) {
    jobs_[job].keys[uri] = *body;
  }
  base::Value result = body ? base::Value(base::DictValue().Set("Ok", base::Value()))
                            : base::Value(base::DictValue().Set("Err", error));
  Report(job, base::DictValue().Set("Key", base::DictValue().Set("uri", uri).Set("result", std::move(result))));
}

// {job, track, index, segment: {url, range, key}, headers, check}
void MediaHost::Fetch(const base::DictValue& fx) {
  const int64_t job = static_cast<int64_t>(fx.FindDouble("job").value_or(-1));
  const size_t track = static_cast<size_t>(fx.FindInt("track").value_or(0));
  const size_t index = static_cast<size_t>(fx.FindDouble("index").value_or(0));
  const base::DictValue* segment = fx.FindDict("segment");
  const std::string* url = segment ? segment->FindString("url") : nullptr;
  if (!url) {
    return;
  }
  Job& run = jobs_[job];
  std::optional<SegmentKey> key;
  if (const base::DictValue* k = segment->FindDict("key")) {
    const std::string* uri = k->FindString("uri");
    const base::ListValue* iv = k->FindList("iv");
    auto held = uri ? run.keys.find(*uri) : run.keys.end();
    if (held == run.keys.end() || !iv || iv->size() != 16) {
      return Report(job, base::DictValue().Set(
                             "Segment", base::DictValue()
                                            .Set("track", static_cast<int>(track))
                                            .Set("index", static_cast<double>(index))
                                            .Set("result", base::DictValue().Set("Err", "the segment's key is missing"))));
    }
    key = SegmentKey{held->second};
    for (size_t i = 0; i < 16; ++i) {
      key->iv[i] = static_cast<uint8_t>((*iv)[i].GetIfInt().value_or(0));
    }
  }
  // ByteRange::header: bytes=start-(start+len-1).
  const base::DictValue* range = segment->FindDict("range");
  const int64_t start = range ? static_cast<int64_t>(range->FindDouble("start").value_or(0)) : 0;
  const int64_t len = range ? std::max<int64_t>(1, range->FindDouble("len").value_or(1)) : 0;
  std::unique_ptr<network::SimpleURLLoader> loader =
      Loader(GURL(*url), run.page, fx.FindList("headers"), 0,
             range ? base::StrCat({"bytes=", base::NumberToString(start), "-", base::NumberToString(start + len - 1)})
                   : "");
  writer_.AsyncCall(&MediaWriter::Begin).WithArgs(job, track, index, std::move(key));
  const int id = ++loader_ids_;
  auto fetch = std::make_unique<Segment>(this, id, job, track, index, range != nullptr,
                                         fx.FindBool("check").value_or(false), std::move(loader));
  Segment* raw = fetch.get();
  segments_[id] = std::move(fetch);
  run.fetches.insert(id);
  raw->loader()->DownloadAsStream(FactoryOf(run.tab).get(), raw);
}

void MediaHost::SegmentDone(int id, int64_t job, size_t track, size_t index, const std::string& error, uint64_t bytes) {
  if (auto found = jobs_.find(job); found != jobs_.end()) {
    found->second.fetches.erase(id);
  }
  if (auto node = segments_.extract(id); !node.empty()) {
    base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(node.mapped()));
  }
  if (error.empty()) {
    writer_.AsyncCall(&MediaWriter::End).WithArgs(job, track, index);
  }
  base::Value result = error.empty() ? base::Value(base::DictValue().Set("Ok", static_cast<double>(bytes)))
                                     : base::Value(base::DictValue().Set("Err", error));
  Report(job, base::DictValue().Set("Segment", base::DictValue()
                                                   .Set("track", static_cast<int>(track))
                                                   .Set("index", static_cast<double>(index))
                                                   .Set("result", std::move(result))));
}

// {job}: every fetch of the job ends.
void MediaHost::Stop(const base::DictValue& fx) {
  auto found = jobs_.find(static_cast<int64_t>(fx.FindDouble("job").value_or(-1)));
  if (found == jobs_.end()) {
    return;
  }
  for (int id : std::exchange(found->second.fetches, {})) {
    texts_.erase(id);
    segments_.erase(id);
  }
}

// ----- the writer's

void MediaHost::Rewind(const base::DictValue& fx) {
  writer_.AsyncCall(&MediaWriter::Rewind)
      .WithArgs(static_cast<int64_t>(fx.FindDouble("job").value_or(-1)),
                static_cast<size_t>(fx.FindInt("track").value_or(0)),
                static_cast<size_t>(fx.FindDouble("keep").value_or(0)));
}

void MediaHost::Close(const base::DictValue& fx) {
  writer_.AsyncCall(&MediaWriter::Close)
      .WithArgs(static_cast<int64_t>(fx.FindDouble("job").value_or(-1)),
                static_cast<size_t>(fx.FindInt("track").value_or(0)));
}

// {job, file, container, fallback, remux, periods}
void MediaHost::Join(const base::DictValue& fx) {
  std::vector<std::vector<size_t>> periods;
  const base::ListValue* tracks = fx.FindList("periods");
  for (size_t t = 0; tracks && t < tracks->size(); ++t) {
    std::vector<size_t>& starts = periods.emplace_back();
    const base::ListValue* track = (*tracks)[t].GetIfList();
    for (size_t i = 0; track && i < track->size(); ++i) {
      starts.push_back(static_cast<size_t>((*track)[i].GetIfDouble().value_or(0)));
    }
  }
  writer_.AsyncCall(&MediaWriter::Join)
      .WithArgs(static_cast<int64_t>(fx.FindDouble("job").value_or(-1)),
                fx.FindString("file") ? *fx.FindString("file") : "",
                fx.FindString("container") ? *fx.FindString("container") : "", Strings(fx.FindList("fallback")),
                fx.FindBool("remux").value_or(false), std::move(periods));
}

void MediaHost::Joined(int64_t job, base::FilePath saved) {
  jobs_[job].saved = std::move(saved);
}

void MediaHost::Discard(const base::DictValue& fx) {
  const int64_t job = static_cast<int64_t>(fx.FindDouble("job").value_or(-1));
  Stop(fx);
  jobs_.erase(job);
  writer_.AsyncCall(&MediaWriter::Discard).WithArgs(job);
}

void MediaHost::Reveal(const base::DictValue& fx) {
  auto found = jobs_.find(static_cast<int64_t>(fx.FindDouble("job").value_or(-1)));
  if (found != jobs_.end() && !found->second.saved.empty()) {
    platform_util::ShowItemInFolder(profile_, found->second.saved);
  }
}

}  // namespace wubble
