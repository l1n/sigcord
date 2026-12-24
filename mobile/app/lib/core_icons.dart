// The phone's glyph for each of core's icon names (guild_core::channel_icon,
// through Pure.channelIcon), Material's, once for every list that draws a
// chat's icon: the channel list and header, the quick switcher, the inbox,
// groups in common, an event's channel.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';

/// Material's glyph for the icon [name] (as core names them).
IconData coreIcon(String name) => switch (name) {
      'locked' => Icons.lock_rounded,
      'announcement' => Icons.campaign_rounded,
      'forum' => Icons.forum_rounded,
      'media' => Icons.perm_media_rounded,
      'voice' => Icons.volume_up_rounded,
      'stage' => Icons.podcasts_rounded,
      'group' => Icons.group_rounded,
      'dm' => Icons.person_rounded,
      'thread' => Icons.forum_outlined,
      _ => Icons.tag,
    };

/// The glyph of a chat of [kind] (a channel view's, or 'thread'), as core
/// names it; [locked]: a text channel only some may see.
IconData chatIcon(String? kind, {bool locked = false}) => coreIcon(Pure.channelIcon(kind, locked: locked));
