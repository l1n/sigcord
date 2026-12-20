// Reactions in our own video, as Google Meet does it: in a 1:1 call (which
// has no reactions of its own, unlike a group call's) the emoji is drawn
// into the frames we send, floating up and fading for a couple of seconds.
// Whoever we call sees it in our video whatever app they use, and our
// preview shows it too. The drawing is native (VideoReactions.kt on
// Android; VideoReactions.swift on iPhone, with the desktop's own drawing
// from Rust); this only picks the emoji's picture and says when it can't.
// When the button shows, and why it rests, is asked of core (Pure.videoReact).

import 'package:flutter/services.dart';

import 'pure.dart';

/// Whether [os] (as `Platform.operatingSystem` names it) draws reactions
/// into our video: Android (VideoReactions.kt) and iPhone
/// (VideoReactions.swift).
bool drawsVideoReactions(String os) => os == 'android' || os == 'ios';

/// [emoji]'s bundled Twemoji PNG (null: none): the first of the file
/// names core gives (Pure.twemojiFiles) that's bundled.
Future<Uint8List?> twemojiPng(String emoji) async {
  for (final f in Pure.twemojiFiles(emoji)) {
    try {
      final d = await rootBundle.load('assets/twemoji/72x72/$f');
      return d.buffer.asUint8List(d.offsetInBytes, d.lengthInBytes);
    } catch (_) {}
  }
  return null;
}
