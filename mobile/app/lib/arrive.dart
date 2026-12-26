// Going to a chat from outside the app: its notification, or something
// shared (docs/design/notifications.md, What a tap opens).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

/// Close what's open over the chat (a photo, settings, a thread, the map, a
/// menu), which would hide the one gone to. As Back closes each: a screen
/// that won't go without asking (unsaved changes) asks and stays, and the
/// chat is under it.
Future<void> closeOver(NavigatorState nav) async {
  Route<dynamic>? top() {
    Route<dynamic>? t;
    nav.popUntil((r) {
      t = r;
      return true;
    });
    return t;
  }

  for (var r = top(); r != null && !r.isFirst; r = top()) {
    await nav.maybePop();
    if (!nav.mounted || identical(top(), r)) return;
  }
}
