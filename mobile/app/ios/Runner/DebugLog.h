// The debug log: the Rust core's (mobile/rust/guild-ffi/src/debug_log.rs,
// over crates/guild-log). DebugLog.swift starts it and logs into it; Dart
// reads, shares and clears it through the same library.
#pragma once

#include <stdbool.h>
#include <stdint.h>

// `config`: {"dir": ..., "app": "1.0.0 (1)"}. The first call wins.
bool sg_log_init(const char *config);
// `level`: 1 error, 2 warn, 3 info, 4 debug.
void sg_log(int32_t level, const char *tag, const char *msg);
