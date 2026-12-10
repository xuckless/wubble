// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-tasks: wubble 0.6.6's Task manager (tag v0.6.6, pages.slint TasksPage; host tasks.rs) on Chrome's
// task manager (task_manager::TaskManagerInterface, which Chrome's own task manager window reads): every task with
// its process, memory footprint and CPU, refreshed each second while the page is open, a tab's state from the store
// (awake, frozen or discarded, and what keeps it awake), and End for what Chrome lets the user end (KillTask). A
// discarded tab has no process: it is listed from the store alone. 0.6.6's "Never sleep" and Discard are not here:
// the store has no per-tab never-sleep and no user action to discard (its Discard is the sleep policy's effect).

#include <algorithm>
#include <cmath>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>

#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/task_manager/providers/task.h"
#include "chrome/browser/task_manager/task_manager_interface.h"
#include "chrome/browser/task_manager/task_manager_observer.h"
#include "components/tabs/public/tab_interface.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

using task_manager::Task;
using task_manager::TaskId;
using task_manager::TaskManagerInterface;

// Chrome's task types as the page names them.
constexpr std::pair<Task::Type, std::string_view> kKinds[] = {
    {Task::BROWSER, "browser"},
    {Task::GPU, "gpu"},
    {Task::ZYGOTE, "utility"},
    {Task::UTILITY, "utility"},
    {Task::RENDERER, "tab"},
    {Task::EXTENSION, "extension"},
    {Task::GUEST, "tab"},
    {Task::SANDBOX_HELPER, "utility"},
    {Task::DEDICATED_WORKER, "worker"},
    {Task::SHARED_WORKER, "worker"},
    {Task::SERVICE_WORKER, "worker"},
};

// Chrome's task manager while the page is open: it refreshes each second, and each refresh, task added or task gone
// is a change of the page's state.
class Tasks : public PagePart, public task_manager::TaskManagerObserver {
 public:
  explicit Tasks(base::RepeatingClosure changed)
      : TaskManagerObserver(base::Seconds(1),
                            task_manager::REFRESH_TYPE_CPU | task_manager::REFRESH_TYPE_MEMORY_FOOTPRINT),
        changed_(std::move(changed)) {
    TaskManagerInterface::GetTaskManager()->AddObserver(this);
  }

  TaskManagerInterface* manager() const { return observed_task_manager(); }

 private:
  // task_manager::TaskManagerObserver:
  void OnTaskAdded(TaskId) override { changed_.Run(); }
  void OnTaskToBeRemoved(TaskId) override { changed_.Run(); }
  void OnTasksRefreshed(const task_manager::TaskIdList&) override { changed_.Run(); }

  base::RepeatingClosure changed_;
};

// {rows: [{id, title, kind, pid, memory, cpu, end, tab}]}, in Chrome's order (the browser first, then by process),
// then the store's discarded tabs. `memory` (bytes) and `cpu` (percent of one core) are null until measured; `end`:
// Chrome lets the user end it; `tab`: the store's {liveness, busy} for a tab of this profile.
base::Value TasksState(PageHandler& page) {
  TaskManagerInterface* manager = page.part<Tasks>().manager();
  // The store's tabs by their task.
  std::map<TaskId, const base::DictValue*> tabs;
  base::ListValue rows;
  static const base::NoDestructor<base::DictValue> kNone;
  const base::DictValue* store = page.store();
  const base::DictValue* session = store ? store->FindDictByDottedPath("session.tabs") : nullptr;
  for (const auto [key, value] : session ? *session : *kNone) {
    int handle = 0;
    const base::DictValue* tab = value.GetIfDict();
    tabs::TabInterface* live = base::StringToInt(key, &handle) ? tabs::TabHandle(handle).Get() : nullptr;
    const TaskId id = live && manager ? manager->GetTaskIdForWebContents(live->GetContents()) : -1;
    if (tab && id >= 0) {
      tabs[id] = tab;
    } else if (tab) {
      const std::string* title = tab->FindStringByDottedPath("page.title");
      rows.Append(base::DictValue()
                      .Set("title", title ? *title : std::string())
                      .Set("kind", "tab")
                      .Set("end", false)
                      .Set("tab", tab->Clone()));
    }
  }
  base::ListValue tasks;
  for (const TaskId id : manager ? manager->GetTaskIdsList() : task_manager::TaskIdList()) {
    const std::optional<base::ByteSize> memory = manager->GetMemoryFootprintUsage(id);
    const double cpu = manager->GetPlatformIndependentCPUUsage(id);
    const auto* kind = std::ranges::find(kKinds, manager->GetType(id), &std::pair<Task::Type, std::string_view>::first);
    base::DictValue row = base::DictValue()
                              .Set("id", static_cast<double>(id))
                              .Set("title", manager->GetTitle(id))
                              .Set("kind", kind == std::end(kKinds) ? "other" : kind->second)
                              .Set("pid", static_cast<int>(manager->GetProcessId(id)))
                              .Set("memory", memory ? base::Value(static_cast<double>(memory->InBytes())) : base::Value())
                              .Set("cpu", std::isfinite(cpu) ? base::Value(cpu) : base::Value())
                              .Set("end", manager->IsTaskKillable(id));
    if (const auto tab = tabs.find(id); tab != tabs.end()) {
      row.Set("tab", tab->second->Clone());
    }
    tasks.Append(std::move(row));
  }
  for (base::Value& row : rows) {
    tasks.Append(std::move(row));
  }
  return base::Value(base::DictValue().Set("rows", std::move(tasks)));
}

constexpr Op kTasksOps[] = {
    // {id}: ends the task's process, when Chrome lets the user end it.
    {"tasks.end",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       TaskManagerInterface* manager = page.part<Tasks>().manager();
       const std::optional<double> id = args.FindDouble("id");
       if (!manager || !id || !manager->IsTaskValid(static_cast<TaskId>(*id)) ||
           !manager->IsTaskKillable(static_cast<TaskId>(*id))) {
         return base::unexpected("cannot end it");
       }
       manager->KillTask(static_cast<TaskId>(*id));
       return base::Value();
     }},
};

}  // namespace

constexpr Page kTasksPage = {kTasksHost, &TasksState, kTasksOps, nullptr,
                             [](PageHandler&, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                               return std::make_unique<Tasks>(std::move(changed));
                             }};

}  // namespace wubble
