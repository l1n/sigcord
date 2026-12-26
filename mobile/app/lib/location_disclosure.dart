// Asking for the phone's location before the friend map shares it, in the
// order Android and Google Play want (docs/design/friend-map.md, Asking for
// the location): while-in-use first, then our own screen saying the
// location is used in the background, then the system's "Allow all the
// time". Saying no to the background keeps sharing while the app is open.

import 'dart:io' show Platform;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'theme.dart';

/// Play's required sentence ("[This app] collects location data to enable
/// [feature] even when the app is closed or not in use"), kept word for
/// word: the Play Console declaration and its video quote it.
const backgroundLocationSentence = 'sigcord collects location data to enable sharing your location with the friends you choose on the friend map, '
    'including On My Way arrival notices, even when the app is closed or not in use.';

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
              title: const Text('Your location, while you use the app'),
              content: Text('To share where you are, the app needs your phone’s location. '
                  'It goes only to the friends you pick, end-to-end encrypted through Signal. '
                  '${demo ? 'In the demo your friends are made up, and it stays on this phone. ' : ''}'
                  'Next, your phone will ask.'),
              actions: [
                TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Not now')),
                FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Continue')),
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
      appBar: AppBar(title: const Text('Location in the background')),
      body: SafeArea(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Expanded(
            child: ListView(padding: const EdgeInsets.fromLTRB(20, 20, 20, 8), children: [
              Icon(Icons.share_location, size: 48, color: Palette.green),
              const SizedBox(height: 12),
              Text(backgroundLocationSentence, style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w600, height: 1.35)),
              const SizedBox(height: 12),
              point(Icons.group_outlined, 'Who gets it',
                  'Only the friends you pick, each for as long as you chose (an hour, until tomorrow, or until you stop), end-to-end encrypted through Signal. Signal can’t read it, and sigcord has no server of its own.'),
              point(Icons.cloud_outlined, 'Weather and map tiles',
                  'If you include your weather for a friend, a spot rounded to about 10 km goes to Open-Meteo for the forecast, also in the background. While the map is open, OpenFreeMap serves its tiles and sees the area you look at.'),
              point(Icons.notifications_none, 'You’ll see it',
                  'A notification, “Sharing your location”, shows while sigcord uses your location with the app closed. Stop any time from the map’s Sharing list, or turn the map off.'),
              point(
                  Icons.phone_android,
                  'If you say no',
                  oneGrant
                      ? 'Nothing is shared: on this version of Android, one permission covers the app open and closed alike.'
                      : 'Sharing still works while sigcord is open. Once your phone closes it in the background, friends see where you were last, until you open it again.'),
              if (demo)
                point(Icons.science_outlined, 'This is the demo',
                    'Its friends are made up, and your location stays on this phone: nothing is sent anywhere.'),
            ]),
          ),
          // Always in view, however long the text: the choice is never
          // below the fold.
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 8, 20, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              Text(
                  ios
                      ? 'Next, iOS asks: choose “Change to Always Allow”.'
                      : oneGrant
                          ? 'Next, Android asks: choose “Allow”.'
                          : 'Next, Android asks: choose “Allow all the time”.',
                  style: TextStyle(color: Palette.text)),
              const SizedBox(height: 12),
              FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('Continue')),
              const SizedBox(height: 4),
              TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Not now')),
            ]),
          ),
        ]),
      ),
    );
  }
}
