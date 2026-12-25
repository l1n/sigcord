// Link Again (history_card.dart): the account stops, everything it has here
// stays, and the start screen goes straight to a code.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'main.dart' show StartScreen, appNavigator;
import 'map_extras.dart' show MapExtrasHub;
import 'store.dart';

Future<void> linkAgain(GuildStore store) async {
  await MapExtrasHub.stop();
  // Stopped first: only one session may hold the account's files.
  try {
    await store.guild.stop();
  } catch (e) {
    debugPrint('link again: stopping the account: $e');
  }
  await appNavigator.currentState?.pushAndRemoveUntil(
    MaterialPageRoute<void>(builder: (_) => const StartScreen(linkNow: true)),
    (_) => false,
  );
}
