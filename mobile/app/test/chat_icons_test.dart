// Every list's chat icon is core's (guild_core::channel_icon through
// Pure.channelIcon), drawn by lib/core_icons.dart's one map: the channel
// list's, groups in common's (an event's too), the inbox's and the
// switcher's. Six maps used to disagree. Needs the host build of
// guild-ffi.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/core_icons.dart';
import 'package:signal_guilds/home.dart' show channelIcon;
import 'package:signal_guilds/in_common.dart' as in_common;

void main() {
  test('every list draws core’s icon for a kind, the same one', () {
    // The channel list's, groups in common's (an event's too) and core's
    // name agree for every kind.
    for (final kind in ['text', 'announcement', 'forum', 'media', 'voice', 'stage', 'group']) {
      expect(channelIcon({'kind': kind}), in_common.channelIcon(kind), reason: kind);
      expect(channelIcon({'kind': kind}), chatIcon(kind), reason: kind);
    }
    // Groups in common used to draw a stage as a voice channel and media
    // as a forum.
    expect(in_common.channelIcon('stage'), Icons.podcasts_rounded);
    expect(in_common.channelIcon('media'), Icons.perm_media_rounded);
    expect(chatIcon('text', locked: true), Icons.lock_rounded);
    expect(chatIcon('thread'), Icons.forum_outlined);
    expect(chatIcon('dm'), Icons.person_rounded);
  });
}
