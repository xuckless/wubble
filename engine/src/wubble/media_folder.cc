// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/media_folder.h"

#include <memory>
#include <utility>

#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/web_contents.h"
#include "ui/shell_dialogs/selected_file_info.h"
#include "wubble/import.h"
#include "wubble/store.h"

namespace wubble {

namespace {
const char kFolderKey[] = "wubble-media-folder";
}  // namespace

// static
MediaFolder& MediaFolder::Of(Profile* profile) {
  if (auto* found = static_cast<MediaFolder*>(profile->GetUserData(kFolderKey))) {
    return *found;
  }
  auto owned = std::make_unique<MediaFolder>(profile);
  MediaFolder& made = *owned;
  profile->SetUserData(kFolderKey, std::move(owned));
  return made;
}

MediaFolder::MediaFolder(Profile* profile) : profile_(profile) {}

MediaFolder::~MediaFolder() {
  if (dialog_) {
    dialog_->ListenerDestroyed();
  }
}

void MediaFolder::Choose(content::WebContents* contents) {
  if (dialog_) {
    dialog_->ListenerDestroyed();
  }
  dialog_ = ChooseFile(this, ui::SelectFileDialog::SELECT_FOLDER, u"Choose the folder for saved videos", {}, contents);
}

void MediaFolder::FileSelected(const ui::SelectedFileInfo& file, int) {
  dialog_ = nullptr;
  // the saved settings as the store has them, with the folder: the whole of MediaPrefs travels in SetMedia
  const base::Value& state = Store::Of(profile_).state();
  const base::DictValue* media = state.is_dict() ? state.GetDict().FindDictByDottedPath("saved.media") : nullptr;
  if (!media) {
    return;
  }
  base::DictValue changed = media->Clone();
  changed.Set("save_dir", file.path().AsUTF8Unsafe());
  Store::Of(profile_).Dispatch(Action("SetMedia").Set("media", std::move(changed)));
}

void MediaFolder::FileSelectionCanceled() {
  dialog_ = nullptr;
}

}  // namespace wubble
