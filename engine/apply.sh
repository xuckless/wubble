#!/usr/bin/env bash
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
#
# usage: engine/apply.sh <chromium-src> [--check] [--target linux|win]
#
# engine/apply.py under its old name: //wubble and engine/patches/series into a Chromium tree (its docstring says how).
exec python3 "$(dirname "$0")/apply.py" "$@"
