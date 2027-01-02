// Asking for the phone's location before the friend map shares it, in the
// order Android and Google Play want (docs/design/friend-map.md, Asking for
// the location): while-in-use first, then our own screen saying the
// location is used in the background, then the system's "Allow all the
// time". Saying no to the background keeps sharing while the app is open.

import 'dart:io' show Platform;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'fit_title.dart';
import 'pure.dart';
import 'theme.dart';

/// Play's required sentence ("[This app] collects location data to enable
/// [feature] even when the app is closed or not in use"), in core's words
/// (chat_pages/location.rs): the Play Console declaration and its video
/// quote it.
String get backgroundLocationSentence => Pure.chat('location', 'sentence');

/// The phone's location permission, one step at a time. [state] gives
/// {precise, coarse, background}; [ask] asks for "foreground" or
/// "background" (Whereabouts in the app, fakes in tests). True when the
/// location is allowed at all, so sharing can start; the background is
/// asked for only after that, and only after [BackgroundLocationDisclosure]
/// has been agreed to with a tap.
Future<bool> askForLocation(
  BuildContext context, {
  required bool demo,
  required Future<Map<String, dynamic>> Function() state,
  required Future<bool> Function(String which) ask,
  bool? ios,
}) async {
  final onIos = ios ?? Platform.isIOS;
  bool allowed(Map<String, dynamic> s) => s['precise'] == true || s['coarse'] == true;
  var st = await state();
  if (!allowed(st)) {
    if (!context.mounted) return false;
    // Android 9 and older have no separate background permission: the one
    // grant covers it, so the disclosure has to come before that one.
    final oneGrant = st['background'] == true;
    final go = oneGrant
        ? await showBackgroundDisclosure(context, demo: demo, ios: onIos, oneGrant: true)
        : await showDialog<bool>(
            context: context,
            builder: (ctx) => AlertDialog(
              scrollable: true,
              title: Text(Pure.chat('location', 'open_title')),
              content: Text(Pure.chatLine('where_while_open', {'demo': demo})),
              actions: [
                TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.chat('location', 'not_now'))),
                FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(Pure.chat('location', 'go_on'))),
              ],
            ),
          );
    if (go != true || !await ask('foreground')) return false;
    if (oneGrant) return true;
    st = await state();
  }
  if (st['background'] != true && context.mounted) {
    if (await showBackgroundDisclosure(context, demo: demo, ios: onIos)) await ask('background');
  }
  return true;
}

/// Shows [BackgroundLocationDisclosure]; true only for its Continue (back,
/// Not now or closing it is a no).
Future<bool> showBackgroundDisclosure(BuildContext context, {required bool demo, bool? ios, bool oneGrant = false}) async =>
    await Navigator.of(context).push<bool>(MaterialPageRoute(
      fullscreenDialog: true,
      builder: (_) => BackgroundLocationDisclosure(demo: demo, ios: ios ?? Platform.isIOS, oneGrant: oneGrant),
    )) ==
    true;

/// Google Play's "prominent disclosure" for background location: a screen of
/// its own, right before the system's question, that says location is
/// collected when the app is closed, for which feature, who gets it, and
/// takes a tap to go on. Nothing else is on it.
class BackgroundLocationDisclosure extends StatelessWidget {
  const BackgroundLocationDisclosure({super.key, required this.demo, required this.ios, this.oneGrant = false});
  final bool demo;
  final bool ios;

  /// Android 9 and older: one permission for open and closed alike.
  final bool oneGrant;

  @override
  Widget build(BuildContext context) {
    Widget point(IconData icon, String title, String body) => Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Icon(icon, color: Palette.green),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(title, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                const SizedBox(height: 2),
                Text(body, style: TextStyle(color: Palette.muted, fontSize: 13)),
              ]),
            ),
          ]),
        );
    return Scaffold(
      appBar: AppBar(title: FitTitle(Pure.chat('location', 'title'))),
      body: SafeArea(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Expanded(
            child: ListView(padding: const EdgeInsets.fromLTRB(20, 20, 20, 8), children: [
              Icon(Icons.share_location, size: 48, color: Palette.green),
              const SizedBox(height: 12),
              Text(backgroundLocationSentence, style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w600, height: 1.35)),
              const SizedBox(height: 12),
              point(Icons.group_outlined, Pure.chat('location', 'who'), Pure.chat('location', 'who_about')),
              point(Icons.cloud_outlined, Pure.chat('location', 'tiles'), Pure.chat('location', 'tiles_about')),
              point(Icons.notifications_none, Pure.chat('location', 'see'), Pure.chat('location', 'see_about')),
              point(Icons.phone_android, Pure.chat('location', 'no'), Pure.chat('location', oneGrant ? 'no_one_grant' : 'no_about')),
              if (demo)
                point(Icons.science_outlined, Pure.chat('location', 'demo'), Pure.chat('location', 'demo_about')),
            ]),
          ),
          // Always in view, however long the text: the choice is never
          // below the fold.
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 8, 20, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              Text(
                  Pure.chat(
                      'location',
                      ios
                          ? 'next_ios'
                          : oneGrant
                              ? 'next_one_grant'
                              : 'next_android'),
                  style: TextStyle(color: Palette.text)),
              const SizedBox(height: 12),
              FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(Pure.chat('location', 'go_on'))),
              const SizedBox(height: 4),
              TextButton(onPressed: () => Navigator.pop(context, false), child: Text(Pure.chat('location', 'not_now'))),
            ]),
          ),
        ]),
      ),
    );
  }
}
