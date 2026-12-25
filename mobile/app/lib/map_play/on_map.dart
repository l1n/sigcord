// Where the playful half sits on the map: one [MapPlay] for each map
// screen, and what its slots (map_host.dart) need of it.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_host.dart';
import '../map_stage.dart' show mapMe;
import '../people_picker.dart' show pickPerson;
import '../pure.dart';
import '../sending.dart' show replyThrough;
import '../store.dart' show Json;
import '../theme.dart';
import 'burst_fx.dart';
import 'feel.dart';
import 'incoming.dart';
import 'map_story.dart';
import 'meeting.dart';
import 'play.dart';
import 'seen_as.dart';
import 'shown.dart';

final _plays = Expando<MapPlay>();

/// The one for this map, until the map goes ([PlayLayer] ends it).
/// Its view is the screen's at once; what's new in it moves things only
/// after the frame ([PlayLayer]).
MapPlay playOf(MapHost host) => (_plays[host] ??= _make(host))..view = host.view;

MapPlay _make(MapHost host) => MapPlay(PlayHost(
      src: host.src,
      pinAt: (aci) {
        final key = aci ?? mapMe;
        for (final s in host.stage.spots) {
          if (s.keys.contains(key)) return s.at;
        }
        for (final e in host.stage.edges) {
          if (e.keys.contains(key)) return e.at;
        }
        return null;
      },
      say: host.say,
      reload: () async => host.run('map_view'),
    ));

/// Someone's photo; with no ACI, ours.
Face faceOn(MapHost host) => (aci, name, size) => aci.isEmpty ? host.face(host.src.store?.me ?? '', Pure.mapWord('you'), size) : host.face(aci, name, size);

/// Drawn over the whole map (map_slot_bursts.dart): what flies, what
/// friends send, who has met. Touches go through it.
class PlayLayer extends StatefulWidget {
  const PlayLayer({super.key, required this.host});
  final MapHost host;
  @override
  State<PlayLayer> createState() => _PlayLayerState();
}

class _PlayLayerState extends State<PlayLayer> {
  late final MapPlay play = playOf(widget.host);
  Json? _read;

  @override
  void initState() {
    super.initState();
    _update();
    if (mapPlayShow != null) unawaited(showMapPlay(widget.host));
  }

  /// The map read its view again: after this frame, as what's new of it
  /// starts things moving.
  void _update() {
    final v = widget.host.view;
    if (identical(v, _read)) return;
    _read = v;
    // A closed card's wheel is a row again when it's next opened.
    if (play.wheelOf.value != null && play.wheelOf.value != widget.host.selected) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) play.wheelOf.value = null;
      });
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) play.update(v);
    });
  }

  @override
  void didUpdateWidget(PlayLayer old) {
    super.didUpdateWidget(old);
    _update();
  }

  @override
  void dispose() {
    _plays[widget.host] = null;
    play.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ShakeToBump(
        play: play,
        face: faceOn(widget.host),
        child: LayoutBuilder(builder: (context, box) {
          play.area = box.biggest;
          return Stack(children: [
            Positioned.fill(key: play.layer, child: IgnorePointer(child: BurstLayer(fx: play.fx, bubble: Palette.menu, ink: Palette.header))),
          ]);
        }),
      );
}

/// The rows of what friends send, for the top of the map (friend_map.dart);
/// gone while a card or the sheet is up, as they covered whoever was looked
/// at and a search's finds.
class MapIncoming extends StatelessWidget {
  const MapIncoming({super.key, required this.host});
  final MapHost host;
  @override
  Widget build(BuildContext context) =>
      host.quiet ? const SizedBox.shrink() : Incoming(play: playOf(host), face: faceOn(host), openShare: host.shareWith);
}

/// Play the stories from [aci]'s (null: ours) on to those after them that
/// have something new.
void openStory(BuildContext context, MapHost host, String? aci) {
  final heads = rowsOf(host.view['stories']);
  final at = heads.indexWhere((h) => h['aci'] == aci);
  final after = [
    if (aci != null && at >= 0)
      for (final h in heads.skip(at + 1))
        if ((h['unseen'] as int? ?? 0) > 0) h['aci'] as String?
  ];
  unawaited(showMapStory(context, src: host.src, who: [aci, ...after], face: faceOn(host), reply: (who, text) => _reply(host, who, text))
      .then((_) => host.run('map_view')));
}

/// To our ordinary chat with them, as the message box on their card does.
Future<String?> _reply(MapHost host, String aci, String text) async {
  try {
    final chat = await host.src.call('open_dm', {'member': aci}) as String;
    if (host.src.store case final store?) return await replyThrough(store.guild, chat, text);
    await host.src.call('start_text', {'group': chat, 'text': text});
    return null;
  } catch (e) {
    return '$e';
  }
}

/// "How Ada sees you", from their page.
void openSeenAs(BuildContext context, MapHost host, String aci, String name, {Map<String, IconData> factIcons = const {}}) {
  final share = rowsOf(host.view['shares']).where((s) => s['aci'] == aci).firstOrNull ?? {'aci': aci, 'name': name};
  Navigator.of(context).push(MaterialPageRoute<void>(
      builder: (_) => SeenAsScreen(
          src: host.src,
          aci: aci,
          face: faceOn(host),
          factIcons: factIcons,
          word: playOf(host).word,
          change: (_) async => host.shareWith(share),
          play: (ctx, story) => showMapStory(ctx, src: host.src, who: const [null], face: faceOn(host), given: story, reply: (_, __) async => null))));
}

/// Ask a friend for something; core says what became of it.
Future<void> askFriend(MapHost host, String aci, String kind) async {
  Feel.tap(0.5);
  try {
    final said = await host.src.call('map_ask', {'aci': aci, 'kind': kind});
    if (said is String) host.say(said);
  } catch (e) {
    host.say('$e');
  }
  await host.run('map_view');
}

/// Whom to ask where they are, then ask.
Future<void> askSomeone(MapHost host, String title) async {
  final words = rowOf(host.view['pick_words']) ?? const {};
  final p = await pickPerson(host.context,
      title: title,
      hint: words['search'] as String? ?? '',
      empty: words['empty'] as String? ?? '',
      find: (q) async => rowsOf(await host.src.call('map_ask_pick', {'query': q})),
      face: (p) => host.face(p['aci'] as String, p['name'] as String? ?? '', 36));
  if (p != null) await askFriend(host, p['aci'] as String, 'location');
}

/// What one friend sees, to choose. [first] asks for the phone's location
/// permission, only once a first share is saved.
Future<void> openShareChooser(MapHost host, Json person, {required Future<bool> Function() first}) {
  final aci = person['aci'] as String, me = rowOf(host.view['me']);
  final s = rowsOf(host.view['shares']).where((x) => x['aci'] == aci).firstOrNull ?? {'mode': 'off'};
  return showModalBottomSheet<void>(
    context: host.context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (_) => ShareChooser(
      src: host.src,
      // A notification knows only who: the share has their name.
      person: '${person['name'] ?? ''}'.isEmpty ? {...person, 'name': s['name'] ?? ''} : person,
      share: s,
      me: me == null ? null : [me['lat'], me['lon']],
      face: faceOn(host),
      saveWord: playOf(host).word('save'),
      say: host.say,
      save: (next) async {
        if ((s['mode'] ?? 'off') == 'off' && next['mode'] != 'off' && !await first()) return false;
        return host.run('map_share', next);
      },
    ),
  );
}
