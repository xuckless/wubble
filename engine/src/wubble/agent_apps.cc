// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See agent_apps.h. The file edits themselves (what the new text is, whether wubble may touch the entry at all) are
// wubble-core's harness.rs, across the bridge (core::harness_request); this is the disk. Ported from wubble 0.6.6's
// crates/wubble/src/host/harness.rs (write_file, harnesses_found, harness_plan_try).

#include "wubble/agent_apps.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <map>
#include <set>
#include <utility>

#include "base/containers/span.h"
#include "base/files/file.h"
#include "base/files/file_util.h"
#include "base/files/scoped_file.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/posix/eintr_wrapper.h"
#include "base/process/process_handle.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/task/thread_pool.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_paths.h"
#include "wubble/agents.h"
#include "wubble/store.h"

namespace wubble::agent_apps {

namespace {

// More than any config file; a bigger one is not read.
constexpr size_t kMaxFile = 8 << 20;

// An app of wubble-core's table, with where its file is here.
struct Row {
  App app;
  bool detected = false;
};

// What wubble-core says about `request`: its answer, or {"error": ...}.
base::Value Ask(const base::DictValue& request) {
  const std::optional<std::string> json = base::WriteJson(request);
  if (!json) {
    return base::Value(base::DictValue().Set("error", "not JSON"));
  }
  return base::JSONReader::Read(std::string(core::harness_request(Bytes(*json))), base::JSON_PARSE_RFC)
      .value_or(base::Value(base::DictValue().Set("error", "no answer")));
}

// The core table for this OS, each app's file chosen: the first of its files that exists, else the first. Blocking
// (it asks the disk).
std::vector<Row> Table() {
  const base::FilePath home = base::GetHomeDir();
  std::vector<Row> rows;
  const base::Value table = Ask(base::DictValue().Set("op", "apps"));
  if (!table.is_list()) {
    return rows;
  }
  for (const base::Value& value : table.GetList()) {
    const base::DictValue* d = value.GetIfDict();
    const std::string* id = d ? d->FindString("id") : nullptr;
    const std::string* name = d ? d->FindString("name") : nullptr;
    const base::ListValue* detect = d ? d->FindList("detect") : nullptr;
    const base::ListValue* files = d ? d->FindList("files") : nullptr;
    if (!id || !name || !detect || !files) {
      continue;
    }
    Row row;
    row.app.id = *id;
    row.app.name = *name;
    row.app.writable = d->FindBool("writable").value_or(false);
    for (const base::Value& rel : *detect) {
      row.detected = row.detected || (rel.is_string() && base::PathExists(home.Append(rel.GetString())));
    }
    for (const base::Value& rel : *files) {
      if (!rel.is_string()) {
        continue;
      }
      const base::FilePath file = home.Append(rel.GetString());
      if (row.app.file.empty() || (base::PathExists(file) && !base::PathExists(row.app.file))) {
        row.app.file = file;
      }
    }
    rows.push_back(std::move(row));
  }
  return rows;
}

// The file's text: none when it is not there. `error` is set when it is there and cannot be read as text.
std::optional<std::string> Read(const base::FilePath& file, std::string* error) {
  if (!base::PathExists(file)) {
    return std::nullopt;
  }
  std::string text;
  if (!base::ReadFileToStringWithMaxSize(file, &text, kMaxFile) || !base::IsStringUTF8(text)) {
    *error = "its file cannot be read as text";
    return std::nullopt;
  }
  return text;
}

// A new file with exactly `mode` from its creation (never wider, not even briefly; the umask may only narrow it, so it
// is set again), or an invalid file: one that is there already is never opened.
base::File CreateNew(const base::FilePath& path, int mode) {
  base::ScopedFD fd(HANDLE_EINTR(open(path.value().c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, mode)));
  if (!fd.is_valid() || fchmod(fd.get(), static_cast<mode_t>(mode)) != 0) {
    if (fd.is_valid()) {
      fd.reset();
      base::DeleteFile(path);
    }
    return base::File();
  }
  return base::File(std::move(fd));
}

// A new file with `text` in it, on disk.
bool Create(const base::FilePath& path, int mode, const std::string& text) {
  base::File file = CreateNew(path, mode);
  if (!file.IsValid()) {
    return false;
  }
  const bool ok = file.WriteAtCurrentPosAndCheck(base::as_byte_span(text)) && file.Flush();
  file.Close();
  if (!ok) {
    base::DeleteFile(path);
  }
  return ok;
}

enum class Written { kOk, kChanged, kFailed };

// `text` written to `file` in whole, `before` being what was read (none: no file). A symlinked file is written at its
// target, the link kept; the new file and the backup have the original's mode (0600 for a new file); `backup` saves
// `before` beside the file once, never over an older backup; the new text is synced before it replaces the file, and
// nothing is written when the file changed since it was read.
Written Write(const base::FilePath& file, const std::optional<std::string>& before, bool backup, const std::string& text,
              std::string* error) {
  base::FilePath target = base::PathExists(file) ? base::MakeAbsoluteFilePath(file) : file;
  if (target.empty()) {
    target = file;
  }
  const base::FilePath dir = target.DirName();
  if (!base::CreateDirectory(dir)) {
    *error = "its folder cannot be made";
    return Written::kFailed;
  }
  int mode = 0600;
  if (int existing = 0; base::GetPosixFilePermissions(target, &existing)) {
    mode = existing & 0777;
  }
  if (before && backup) {
    // an older backup is the pre-wubble state: kept
    const base::FilePath saved = target.AddExtensionASCII("wubble-backup");
    if (!base::PathExists(saved) && !Create(saved, mode, *before)) {
      *error = "its backup cannot be written";
      return Written::kFailed;
    }
  }
  const base::FilePath tmp =
      dir.Append(base::StrCat({".", target.BaseName().value(), ".wubble-tmp-", base::NumberToString(base::GetCurrentProcId())}));
  base::DeleteFile(tmp);
  if (!Create(tmp, mode, text)) {
    *error = "its file cannot be written";
    return Written::kFailed;
  }
  std::string now_error;
  const std::optional<std::string> now = Read(target, &now_error);
  if (!now_error.empty() || now != before) {
    base::DeleteFile(tmp);
    return now_error.empty() ? Written::kChanged : Written::kFailed;
  }
  base::File::Error replace_error;
  if (!base::ReplaceFile(tmp, target, &replace_error)) {
    base::DeleteFile(tmp);
    *error = "its file cannot be replaced";
    return Written::kFailed;
  }
  return Written::kOk;
}

// What wubble owns in one app's file after `moment`.
struct Outcome {
  std::string error;
  // The entry wubble wrote or kept (null: it owns none).
  base::Value entry;
};

// One app's entry at `moment`, by core's ownership rule. A file that changed under wubble is read again once.
Outcome Run(const App& app, std::string_view moment, const std::vector<std::string>& command, const base::Value* recorded) {
  Outcome out;
  for (int attempt = 0; attempt < 2; ++attempt) {
    out = Outcome();
    const std::optional<std::string> before = Read(app.file, &out.error);
    if (!out.error.empty()) {
      return out;
    }
    base::ListValue args;
    for (const std::string& a : command) {
      args.Append(a);
    }
    base::DictValue request = base::DictValue()
                                  .Set("op", "step")
                                  .Set("id", app.id)
                                  .Set("moment", moment)
                                  .Set("command", std::move(args))
                                  .Set("recorded", recorded ? recorded->Clone() : base::Value());
    if (before) {
      request.Set("text", *before);
    }
    const base::Value answer = Ask(request);
    const base::DictValue* dict = answer.GetIfDict();
    const std::string* error = dict ? dict->FindString("error") : nullptr;
    const base::DictValue* step = dict ? dict->FindDict("step") : nullptr;
    if (error || !step) {
      out.error = error ? *error : "no answer";
      return out;
    }
    if (const std::string* after = step->FindString("after")) {
      const Written written = Write(app.file, before, step->FindBool("backup").value_or(false), *after, &out.error);
      if (written == Written::kChanged) {
        continue;
      }
      if (written == Written::kFailed) {
        return out;
      }
    }
    if (const base::Value* wanted = step->FindBool("owned").value_or(false) ? step->Find("wanted") : nullptr) {
      out.entry = wanted->Clone();
    }
    return out;
  }
  out.error = "its file changed while wubble wrote it";
  return out;
}

// Notes by app id, on the UI thread.
std::map<std::string, std::string>& Notes() {
  static base::NoDestructor<std::map<std::string, std::string>> notes;
  return *notes;
}

struct Done {
  std::string id;
  Outcome outcome;
};

}  // namespace

std::vector<App> Scan() {
  std::vector<App> apps;
  for (Row& row : Table()) {
    if (!row.detected) {
      continue;
    }
    App app = std::move(row.app);
    if (app.writable) {
      const std::optional<std::string> text = Read(app.file, &app.error);
      if (app.error.empty()) {
        const base::Value peeked = Ask(base::DictValue().Set("op", "peek").Set("id", app.id).Set("text", text.value_or("")));
        const base::DictValue* d = peeked.GetIfDict();
        const base::Value* entry = d ? d->Find("entry") : nullptr;
        if (const std::string* error = d ? d->FindString("error") : nullptr) {
          app.error = *error;
        } else if (entry && !entry->is_none()) {
          app.entry = entry->Clone();
        }
      }
    }
    apps.push_back(std::move(app));
  }
  return apps;
}

std::vector<std::string> Command() {
  const base::FilePath home = base::GetHomeDir();
  // The relay installed beside the browser, else the npm launcher, which finds it (packages/wubble-mcp).
  base::FilePath exe;
  base::PathService::Get(base::DIR_EXE, &exe);
  const base::FilePath relay = exe.Append("wubble-mcp");
  std::vector<std::string> command = base::PathExists(relay) ? std::vector<std::string>{relay.value()}
                                                             : std::vector<std::string>{"npx", "-y", "wubble-mcp"};
  // The relay looks in ~/.config/wubble unless told.
  base::FilePath dir;
  if (base::PathService::Get(chrome::DIR_USER_DATA, &dir) && dir != home.Append(".config/wubble")) {
    command.insert(command.end(), {"--profile", dir.value()});
  }
  return command;
}

void Apply(Profile* profile, const base::DictValue& effect) {
  const std::string* moment = effect.FindString("moment");
  if (!moment) {
    return;
  }
  const std::string* only = effect.FindString("only");
  const base::DictValue* added = effect.FindDict("added");
  std::set<std::string> left_out;
  if (const base::ListValue* list = effect.FindList("left_out")) {
    for (const base::Value& id : *list) {
      if (id.is_string()) {
        left_out.insert(id.GetString());
      }
    }
  }
  // What wubble may touch: turned off, the entries it owns; else the apps found here that it writes and was not taken
  // out of.
  auto wanted = [moment = *moment, only = only ? std::optional<std::string>(*only) : std::nullopt, added = added ? added->Clone() : base::DictValue(),
                 left_out = std::move(left_out)](const Row& row) {
    if (only && *only != row.app.id) {
      return false;
    }
    return moment == "TurnOff" ? added.Find(row.app.id) != nullptr
                               : row.detected && row.app.writable && !left_out.contains(row.app.id);
  };
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(
          [](std::string moment, base::DictValue recorded, decltype(wanted) wanted) {
            const std::vector<std::string> command = Command();
            std::vector<Done> done;
            for (Row& row : Table()) {
              if (wanted(row)) {
                const base::Value* was = recorded.Find(row.app.id);
                done.push_back({row.app.id, Run(row.app, moment, command, was)});
              }
            }
            return done;
          },
          *moment, added ? added->Clone() : base::DictValue(), std::move(wanted)),
      base::BindOnce(
          [](base::WeakPtr<Profile> profile, base::DictValue recorded, std::vector<Done> done) {
            for (Done& d : done) {
              if (d.outcome.error.empty()) {
                Notes().erase(d.id);
              } else {
                LOG(WARNING) << "wubble: agent app " << d.id << " left as it is: " << d.outcome.error;
                Notes()[d.id] = d.outcome.error;
                continue;
              }
              // what wubble owns now, when that is not what the store recorded
              const base::Value* was = recorded.Find(d.id);
              if (profile && !(was ? *was == d.outcome.entry : d.outcome.entry.is_none())) {
                base::DictValue action = Action("AgentAppRecorded").Set("id", d.id);
                action.Set("entry", std::move(d.outcome.entry));
                Store::Of(profile.get()).Dispatch(std::move(action));
              }
            }
            agents::Rescan();
          },
          profile->GetWeakPtr(), added ? added->Clone() : base::DictValue()));
}

std::string Note(const std::string& id) {
  const auto note = Notes().find(id);
  return note == Notes().end() ? std::string() : note->second;
}

}  // namespace wubble::agent_apps
