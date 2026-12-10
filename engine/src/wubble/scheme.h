// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The system's light or dark, for the appearance's System choice: Chrome's native theme for its own UI reads it from
// the desktop (GTK or the settings portal on Linux, the registry on Windows, NSApp's effective appearance on macOS:
// ui/native_theme/os_settings_provider_*), so one observer serves every platform. The store hears it as it is made and
// on every change (Action::SystemScheme {dark}); the system owns it, the store only reads it. Chrome's own UI stays
// dark whatever it says (native-dark.patch keys Chrome's colours, not this).

#ifndef WUBBLE_SCHEME_H_
#define WUBBLE_SCHEME_H_

#include "base/memory/raw_ref.h"
#include "base/scoped_observation.h"
#include "ui/native_theme/native_theme.h"
#include "ui/native_theme/native_theme_observer.h"

namespace wubble {

class Store;

// One store's: owned by it.
class SystemScheme : public ui::NativeThemeObserver {
 public:
  explicit SystemScheme(Store& store);
  SystemScheme(const SystemScheme&) = delete;
  SystemScheme& operator=(const SystemScheme&) = delete;
  ~SystemScheme() override;

  // ui::NativeThemeObserver: any change of the theme; the store keeps its state when the scheme is the same.
  void OnNativeThemeUpdated(ui::NativeTheme* theme) override;

 private:
  const raw_ref<Store> store_;
  base::ScopedObservation<ui::NativeTheme, ui::NativeThemeObserver> observation_{this};
};

}  // namespace wubble

#endif  // WUBBLE_SCHEME_H_
