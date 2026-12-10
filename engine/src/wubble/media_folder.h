// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The folder picker of Settings > Downloads > "Save videos to" (op media.folder in pages.cc): Chrome's folder chooser
// over the Settings page; the pick goes into the media downloader's settings through the store (Action::SetMedia with
// the saved settings and the new save_dir), as typing the path in the field does. A second press while the chooser is
// up replaces it. The media folder setting is 0.6.6's (tag v0.6.6, crates/wubble-core/src/settings.rs
// MEDIA_DIR); the chooser is import.h's ChooseFile.

#ifndef WUBBLE_MEDIA_FOLDER_H_
#define WUBBLE_MEDIA_FOLDER_H_

#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/supports_user_data.h"
#include "ui/shell_dialogs/select_file_dialog.h"

class Profile;

namespace content {
class WebContents;
}

namespace wubble {

class MediaFolder : public base::SupportsUserData::Data, public ui::SelectFileDialog::Listener {
 public:
  // The profile's picker.
  static MediaFolder& Of(Profile* profile);

  explicit MediaFolder(Profile* profile);
  MediaFolder(const MediaFolder&) = delete;
  MediaFolder& operator=(const MediaFolder&) = delete;
  ~MediaFolder() override;

  // Opens Chrome's folder chooser over `contents`' window.
  void Choose(content::WebContents* contents);

 private:
  // ui::SelectFileDialog::Listener:
  void FileSelected(const ui::SelectedFileInfo& file, int index) override;
  void FileSelectionCanceled() override;

  const raw_ptr<Profile> profile_;
  scoped_refptr<ui::SelectFileDialog> dialog_;
};

}  // namespace wubble

#endif  // WUBBLE_MEDIA_FOLDER_H_
