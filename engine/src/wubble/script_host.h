// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The injection host wubble's page scripts run as (//wubble/boost.h): an extensions HostID of type kWebUi with this
// id, so they are Chrome's user scripts of no extension. Included with `// nogncheck` by
// extensions/browser/user_script_loader.cc (engine/patches/page-scripts.patch), which sends this host's scripts to
// every renderer of the profile, not only to guest views as other WebUI hosts'. Nothing else here: that file builds
// without //wubble's deps.

#ifndef WUBBLE_SCRIPT_HOST_H_
#define WUBBLE_SCRIPT_HOST_H_

inline constexpr char kWubbleScriptHost[] = "chrome://wubble/";

#endif  // WUBBLE_SCRIPT_HOST_H_
