// Reactions drawn into our own video: the Rust core's
// (mobile/rust/guild-ffi/src/video_reactions.rs, over
// crates/guild-video-reactions, which the desktop draws with too).
// VideoReactions.swift calls these.
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct SgVideoReactions SgVideoReactions;

SgVideoReactions *sg_video_reactions_new(void);
void sg_video_reactions_free(SgVideoReactions *o);
// `png`: an emoji's Twemoji PNG. `now_ms`: one steady clock for all of these.
bool sg_video_reactions_add(const SgVideoReactions *o, const uint8_t *png, size_t len, uint64_t now_ms);
void sg_video_reactions_clear(const SgVideoReactions *o);
bool sg_video_reactions_showing(const SgVideoReactions *o, uint64_t now_ms);
// `rotation`: how far clockwise the frame turns to be shown (RTCVideoRotation).
bool sg_video_reactions_draw_nv12(const SgVideoReactions *o, uint64_t now_ms, uint32_t width, uint32_t height,
                                  uint32_t rotation, bool full_range, uint8_t *y, size_t y_stride, size_t y_len,
                                  uint8_t *uv, size_t uv_stride, size_t uv_len);
bool sg_video_reactions_draw_bgra(const SgVideoReactions *o, uint64_t now_ms, uint32_t width, uint32_t height,
                                  uint32_t rotation, uint8_t *px, size_t stride, size_t len);
