// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/scheme.h"

#include "wubble/store.h"

namespace wubble {

SystemScheme::SystemScheme(Store& store) : store_(store) {
  ui::NativeTheme* theme = ui::NativeTheme::GetInstanceForNativeUi();
  observation_.Observe(theme);
  // queued until the store's file is read, as every action
  OnNativeThemeUpdated(theme);
}

SystemScheme::~SystemScheme() = default;

void SystemScheme::OnNativeThemeUpdated(ui::NativeTheme* theme) {
  // no preference (a desktop that says neither) reads as light, as prefers-color-scheme does
  store_->Dispatch(Action("SystemScheme")
                       .Set("dark", theme->preferred_color_scheme() == ui::NativeTheme::PreferredColorScheme::kDark));
}

}  // namespace wubble
