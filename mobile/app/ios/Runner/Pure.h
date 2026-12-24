// Core's pure helpers (mobile/rust/guild-ffi/src/pure.rs; lib/pure.dart is
// Dart's way to the same): for words Swift draws itself before Dart runs,
// such as a notification's buttons (Notify.swift).
#pragma once

// `request`: {"method": ...}; the answer is {"ok": ...} or {"err": "..."}.
// Free it with sg_free.
char *sg_pure(const char *request);
void sg_free(char *p);
