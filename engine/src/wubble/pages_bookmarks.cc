// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-bookmarks: wubble 0.6.6's Bookmarks page (tag v0.6.6, pages.slint BookmarksPage; core pages.rs
// bookmark_tree, folder_choices; host pages.rs bookmarks_request) on Chrome's bookmarks (bookmarks::BookmarkModel,
// as Chrome's bookmark manager edits it: chrome/browser/ui/webui/bookmarks/bookmarks_message_handler.cc). The page
// shows the tree and searches it itself; renames, moves, deletes and new folders go to Chrome's model, which says
// what changed. What Chrome keeps as it is stays so: its own folders (the bookmarks bar, other and mobile
// bookmarks), the ones a policy manages, and all of them while the "edit bookmarks" policy is off
// (bookmarks::prefs::kEditBookmarksEnabled).

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "base/strings/utf_string_conversions.h"
#include "base/values.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "components/bookmarks/browser/base_bookmark_model_observer.h"
#include "components/bookmarks/browser/bookmark_client.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/bookmarks/browser/bookmark_utils.h"
#include "components/bookmarks/common/bookmark_metrics.h"
#include "components/bookmarks/common/bookmark_pref_names.h"
#include "components/prefs/pref_service.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

using bookmarks::BookmarkModel;
using bookmarks::BookmarkNode;

// The longest title the page sets.
constexpr size_t kTitleMax = 1024;

// Chrome's bookmark model while the page is open: each change of it is a change of the page's state.
class Bookmarks : public PagePart, public bookmarks::BaseBookmarkModelObserver {
 public:
  Bookmarks(BookmarkModel* model, base::RepeatingClosure changed) : changed_(std::move(changed)) {
    if (model) {
      observation_.Observe(model);
    }
  }

  BookmarkModel* model() { return observation_.GetSource(); }

 private:
  // bookmarks::BaseBookmarkModelObserver:
  void BookmarkModelChanged() override { changed_.Run(); }
  void BookmarkModelBeingDeleted() override { observation_.Reset(); }

  base::RepeatingClosure changed_;
  base::ScopedObservation<BookmarkModel, bookmarks::BookmarkModelObserver> observation_{this};
};

bool CanEdit(PageHandler& page) {
  return page.profile()->GetPrefs()->GetBoolean(bookmarks::prefs::kEditBookmarksEnabled);
}

// Whether the user may change `node` through the page: a bookmark or folder of theirs, not Chrome's own folders nor
// one a policy manages.
bool Editable(BookmarkModel* model, const BookmarkNode* node) {
  return node && !model->is_permanent_node(node) && node != model->root_node() &&
         !model->client()->IsNodeManaged(node);
}

// {id, title, fixed, url} for a bookmark; {id, title, fixed, folder: true, managed, children} for a folder (`fixed`:
// the page may not rename, move or delete it; `managed`: nor put anything into it).
base::Value NodeOf(BookmarkModel* model, const BookmarkNode* node) {
  base::DictValue out = base::DictValue()
                            .Set("id", static_cast<double>(node->id()))
                            .Set("title", node->GetTitle())
                            .Set("fixed", !Editable(model, node));
  if (node->is_url()) {
    return base::Value(std::move(out).Set("url", node->url().spec()));
  }
  base::ListValue children;
  for (const auto& child : node->children()) {
    if (child->IsVisible()) {
      children.Append(NodeOf(model, child.get()));
    }
  }
  return base::Value(std::move(out).Set("folder", true)
                                   .Set("managed", model->client()->IsNodeManaged(node))
                                   .Set("children", std::move(children)));
}

// {loaded, editable, tree: [Chrome's top folders, each a NodeOf]}.
base::Value BookmarksState(PageHandler& page) {
  BookmarkModel* model = page.part<Bookmarks>().model();
  base::DictValue out = base::DictValue().Set("editable", CanEdit(page));
  if (!model || !model->loaded()) {
    return base::Value(std::move(out).Set("loaded", false));
  }
  base::ListValue tree;
  for (const auto& top : model->root_node()->children()) {
    if (top->IsVisible()) {
      tree.Append(NodeOf(model, top.get()));
    }
  }
  return base::Value(std::move(out).Set("loaded", true).Set("tree", std::move(tree)));
}

// The model and the node `args` names by `key` when the user may edit bookmarks; none otherwise.
std::pair<BookmarkModel*, const BookmarkNode*> Find(PageHandler& page, const base::DictValue& args,
                                                    std::string_view key) {
  BookmarkModel* model = page.part<Bookmarks>().model();
  const std::optional<double> id = args.FindDouble(key);
  if (!model || !model->loaded() || !CanEdit(page) || !id) {
    return {nullptr, nullptr};
  }
  return {model, bookmarks::GetBookmarkNodeByID(model, static_cast<int64_t>(*id))};
}

// A folder the user may put bookmarks into: one of theirs, or Chrome's own (not the root, not a managed one).
bool Holds(BookmarkModel* model, const BookmarkNode* folder) {
  return folder && folder->is_folder() && folder != model->root_node() && !model->client()->IsNodeManaged(folder);
}

std::u16string TitleArg(const base::DictValue& args) {
  const std::string* title = args.FindString("title");
  return base::UTF8ToUTF16(title ? title->substr(0, kTitleMax) : std::string());
}

constexpr Op kBookmarksOps[] = {
    // {id, title}
    {"bookmarks.rename",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       auto [model, node] = Find(page, args, "id");
       if (!model || !Editable(model, node)) {
         return base::unexpected("cannot rename");
       }
       model->SetTitle(node, TitleArg(args), bookmarks::metrics::BookmarkEditSource::kUser);
       return base::Value();
     }},
    // {id, to}: to the end of folder `to`.
    {"bookmarks.move",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       auto [model, node] = Find(page, args, "id");
       const BookmarkNode* to = model ? Find(page, args, "to").second : nullptr;
       if (!model || !Editable(model, node) || !Holds(model, to) || bookmarks::IsDescendantOf(to, node)) {
         return base::unexpected("cannot move");
       }
       model->Move(node, to, to->children().size());
       return base::Value();
     }},
    // {id}: a bookmark, or a folder with everything in it.
    {"bookmarks.delete",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       auto [model, node] = Find(page, args, "id");
       if (!model || !Editable(model, node)) {
         return base::unexpected("cannot delete");
       }
       model->Remove(node, bookmarks::metrics::BookmarkEditSource::kUser, FROM_HERE);
       return base::Value();
     }},
    // {in, title}: a new folder at the end of folder `in`.
    {"bookmarks.folder",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       auto [model, in] = Find(page, args, "in");
       if (!model || !Holds(model, in)) {
         return base::unexpected("cannot add a folder there");
       }
       model->AddFolder(in, in->children().size(), TitleArg(args));
       return base::Value();
     }},
};

}  // namespace

constexpr Page kBookmarksPage = {kBookmarksHost, &BookmarksState, kBookmarksOps, nullptr,
                                 [](PageHandler& page, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                   return std::make_unique<Bookmarks>(
                                       BookmarkModelFactory::GetForBrowserContext(page.profile()), std::move(changed));
                                 }};

}  // namespace wubble
