// The friend map's moments, wherever the app is: on the map it shows them
// itself; elsewhere in the app a friend's burst flies over what's on
// screen; with the app away, one notification each, an ask's with its
// answers on it. Core gives the words, and none for what's muted, held back
// or not worth a notice.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../debug_log.dart' show NativeLog;
import '../friend_map.dart' show FriendMapHub;
import '../map_host.dart' show MapSource;
import '../notify.dart' show NativeNotify, Notifier;
import '../store.dart' show Json;
import 'away.dart';
import 'play.dart' show rowOf, rowsOf;

/// An ask's answer that needs the app: yes to "share your location with
/// me?" goes on to the share editor. The rest are answered where they are.
bool answerOpens(Object? kind, Object? answer) => kind == 'location' && answer == 'yes';

class MapMoments {
  MapMoments(this.src, {required OverlayState? Function() overlay, required this.vibrate, this.busy}) : away = AwayBursts(src, overlay);
  final MapSource src;
  final AwayBursts away;
  final void Function() vibrate;

  /// Nothing flies now (a call's on screen).
  final bool Function()? busy;

  /// The app's in front.
  static bool get inFront {
    final s = WidgetsBinding.instance.lifecycleState;
    return s == null || s == AppLifecycleState.resumed;
  }

  /// One notification for each friend and kind: the next takes its place.
  static int idOf(String event, String who) => Notifier.idFor('map-$event-$who');

  Future<void> take(Json e) async {
    final event = e['event'] as String?;
    if (event == null) return;
    final who = '${e['from'] ?? e['by'] ?? ''}';
    if (inFront) {
      const shownThere = {'burst', 'ask', 'buzz'};
      if (FriendMapHub.mapOpen && (shownThere.contains(event) || e['shaken'] == true)) return;
      if (event == 'burst' && !(busy?.call() ?? false)) return away.came();
    }
    final title = e['title'] as String?;
    if (title == null) return;
    if (event == 'buzz') vibrate();
    var answers = const <Json>[];
    if (event == 'ask') {
      try {
        final v = rowOf((await src.call('map_view') as Map)['view']);
        final ask = rowsOf(v?['asks']).where((a) => a['mine'] != true && a['aci'] == who && a['kind'] == e['kind']).firstOrNull;
        answers = [
          for (final b in rowsOf(ask?['answers'])) {'id': b['id'], 'label': b['label'], 'opens': answerOpens(e['kind'], b['id'])}
        ];
      } catch (_) {
        // Without them it still opens the map, where they are.
      }
    }
    try {
      await NativeNotify.show(
          id: idOf(event, who),
          title: title,
          body: e['body'] as String? ?? '',
          map: {'aci': who, if (event == 'ask') 'ask': e['kind'], if (answers.isNotEmpty) 'answers': answers});
      NativeLog.log(3, 'map', "a moment's notification handed to the system ($event)");
    } catch (_) {
      NativeLog.log(3, 'map', "a moment's notification failed ($event)");
    }
  }

  /// An answer pressed on a notification. Whom to open the share editor
  /// for, if that's what it comes to.
  static Future<Json?> answered(Future<dynamic> Function(String, [Map<String, dynamic>]) call, Map a) async {
    final r = rowOf(await call('map_answer', {'aci': a['aci'], 'kind': a['ask'], 'answer': a['answer']}));
    return r?['open_share'] == true ? {'aci': a['aci'], 'name': ''} : null;
  }

  void stop() => away.stop();
}
