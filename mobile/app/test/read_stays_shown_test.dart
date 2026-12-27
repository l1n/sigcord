// Scrolled up in a chat, what's being read stays where it is, whatever
// comes in (held_rows.dart), and however much: more than the chat shows, too
// (GuildStore's _loadMessages). See docs/design/navigation.md, Keeping your
// place. Until 2026-12-26 it was lost among rows of mixed heights, and once
// 200 more were in.
import 'dart:async';
import 'dart:math';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show ChannelView, MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

/// A chat of [count] messages, as core gives it: the newest `limit` before
/// `before`.
class _Guild extends Fake implements Guild {
  int count = 250;

  /// Deleted for good.
  final gone = <int>{};
  final limits = <int>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;

  List<int> get _all => [for (var i = 0; i < count; i++) if (!gone.contains(i)) i];

  Json _msg(int i) => {
        'group': 'g1',
        'author': 'ada',
        'author_name': 'Ada',
        'sent_at': 1000 + i,
        'body': 'message $i',
        'spans': [
          {
            'segment': {'t': 'text', 'text': i % 3 == 0 ? 'message $i, which goes on for long enough that it takes a second line in the chat' : 'message $i'}
          }
        ],
        'reactions': const <Json>[],
        'attachments': const <Json>[],
        'actions': const <String, dynamic>{},
      };

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'messages':
        final limit = params['limit'] as int, before = params['before'] as int?;
        final all = [for (final i in _all) if (before == null || 1000 + i < before) i];
        limits.add(limit);
        return [for (final i in all.skip(all.length > limit ? all.length - limit : 0)) _msg(i)];
      case 'message_depth':
        final all = _all, at = all.indexOf((params['sent_at'] as int) - 1000);
        return at < 0 ? null : all.length - at;
      case 'newer_than':
        final after = [for (final i in _all) if (1000 + i > (params['sent_at'] as int)) i];
        return {'count': min(200, after.length), 'before': after.length > 200 ? 1000 + after[200] : null, 'others': after.length};
      case 'servers' || 'rail' || 'events' || 'animated_emoji' || 'follow_targets' || 'modals' || 'emoji_catalog' || 'emoji' || 'threads':
        return <dynamic>[];
    }
    return null;
  }

  /// [n] more, and what core says then.
  void more(int n) {
    count += n;
    _changes.add({'type': 'messages', 'group': 'g1'});
  }
}

/// A list of rows as tall as [tall] says, under a beginning [end] tall.
class _Rows extends StatefulWidget {
  const _Rows({super.key, required this.tall, required this.end});
  final Map<int, double> tall;
  final double end;
  @override
  State<_Rows> createState() => _RowsState();
}

class _RowsState extends State<_Rows> {
  final jumps = ChatJumps();
  late List<Json> msgs = _all();
  List<Json> _all() => [for (final i in widget.tall.keys.toList()..sort()) {'author': 'ada', 'sent_at': i, 'is_me': false}];
  void more() => setState(() => msgs = _all());

  @override
  void dispose() {
    jumps.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => JumpList(
        jumps: jumps,
        messages: msgs,
        end: SizedBox(height: widget.end),
        row: (_, i) => SizedBox(key: ValueKey(msgs[i]['sent_at'] as int), height: widget.tall[msgs[i]['sent_at']]),
      );
}

void main() {
  // Rows from a word to a tall picture, alike or not; a few or hundreds more
  // at once (as after a while in the background), some of them deleted,
  // older ones loaded above, three times over.
  testWidgets('whatever comes, goes or loads above, what’s read stays, and Jump to present gets there', (tester) async {
    const kinds = [24.0, 60.0, 260.0, 420.0];
    for (var seed = 0; seed < 100; seed++) {
      final r = Random(seed);
      final tall = <int, double>{};
      var newest = 0, oldest = 0;
      // A stretch of one kind, or a mixed one.
      void add(int n, {bool above = false}) {
        final one = r.nextInt(6);
        for (var i = 0; i < n; i++) {
          tall[above ? --oldest : newest++] = one < 4 ? kinds[one] : kinds[r.nextInt(4)];
        }
      }

      for (var i = 0; i < 6; i++) {
        add(10 + r.nextInt(60));
      }
      await tester.pumpWidget(MaterialApp(home: _Rows(key: ValueKey('list $seed'), tall: tall, end: [80.0, 900.0, 2500.0][r.nextInt(3)])));
      final list = tester.state<_RowsState>(find.byType(_Rows)), p = list.jumps.controller.position;
      p.jumpTo((p.maxScrollExtent * (0.02 + 0.9 * r.nextDouble())).roundToDouble());
      await tester.pumpAndSettle();
      final read = list.jumps.spot;
      if (read == null) continue;
      final id = int.parse(read.key.split(':').last);
      final row = find.byKey(ValueKey(id), skipOffstage: false);
      final at = tester.getTopLeft(row).dy, element = tester.element(row);
      for (var change = 0; change < 3; change++) {
        add(1 + r.nextInt([4, 30, 300][r.nextInt(3)]));
        if (r.nextInt(4) == 0) tall.removeWhere((i, _) => i > id && r.nextInt(3) == 0);
        if (r.nextInt(4) == 0) add(50, above: true);
        final what = 'list $seed, change $change: ${tall.length - list.msgs.length} more';
        list.more();
        await tester.pump();
        // So little left below it that the view is at the newest now.
        if (p.pixels == 0) break;
        expect(row, findsOneWidget, reason: what);
        expect(tester.getTopLeft(row).dy, moreOrLessEquals(at, epsilon: 0.01), reason: what);
        expect(tester.element(row), same(element), reason: what);
        await tester.pump();
        expect(tester.getTopLeft(row).dy, moreOrLessEquals(at, epsilon: 0.01), reason: '$what, a frame later');
      }
      unawaited(list.jumps.toNewest());
      await tester.pumpAndSettle();
      final last = find.byKey(ValueKey(tall.keys.reduce(max)));
      expect(last, findsOneWidget, reason: 'list $seed: to the newest');
      expect(tester.getBottomLeft(last).dy, moreOrLessEquals(600, epsilon: 0.01), reason: 'list $seed: to the newest');
    }
  });

  testWidgets('one that disappears at the end isn’t a hundred new ones', (tester) async {
    final tall = {for (var i = 0; i < 100; i++) i: 60.0};
    await tester.pumpWidget(MaterialApp(home: _Rows(tall: tall, end: 80)));
    final list = tester.state<_RowsState>(find.byType(_Rows));
    list.jumps.controller.jumpTo(2000);
    await tester.pumpAndSettle();
    tall.remove(99);
    list.more();
    await tester.pumpAndSettle();
    expect(list.jumps.newBelow, 0);
    tall[100] = 60;
    list.more();
    await tester.pumpAndSettle();
    expect(list.jumps.newBelow, 1);
  });

  late _Guild guild;
  late GuildStore store;

  Future<void> open(WidgetTester tester) async {
    guild = _Guild();
    store = GuildStore(guild);
    await tester.runAsync(() => store.selectChannel({'group': 'g1', 'name': 'g1', 'kind': 'text', 'joined': true, 'can_send': true}));
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store)))));
    await tester.pump(const Duration(milliseconds: 500));
  }

  Finder row(int i) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == 1000 + i);
  ScrollController list(WidgetTester tester) => tester.widget<JumpList>(find.byType(JumpList)).jumps.controller;

  /// What core said is read, and drawn.
  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// A message in view, about in its middle.
  int middle(WidgetTester tester) {
    final v = tester.getRect(find.byType(JumpList)).center.dy;
    return [for (final e in find.byType(MessageTile).evaluate()) ((e.widget as MessageTile).msg['sent_at'] as int) - 1000]
        .firstWhere((i) => tester.getRect(row(i)).top <= v && tester.getRect(row(i)).bottom >= v);
  }

  testWidgets('scrolled up, it stays where it is, however many come in', (tester) async {
    await open(tester);
    list(tester).jumpTo(3000);
    await settle(tester);
    final i = middle(tester), at = tester.getRect(row(i));
    for (final n in [1, 150, 40, 500, 1]) {
      guild.more(n);
      await settle(tester);
      expect(row(i), findsOneWidget, reason: '$n more');
      expect(tester.getRect(row(i)), at, reason: '$n more');
    }
    expect(store.notice, isNull);
    // What's above it is there too, and not all that came since.
    expect(store.messages.first['sent_at'], lessThan(1000 + i - 5));
    expect(store.messages.length, lessThanOrEqualTo(600));
    expect(tester.widget<JumpList>(find.byType(JumpList)).jumps.newBelow, 692);
    await tester.pumpWidget(const SizedBox());
    store.dispose();
  });

  testWidgets('at the newest the list stays as long as it was', (tester) async {
    await open(tester);
    guild.more(300);
    await settle(tester);
    expect(row(549), findsOneWidget);
    expect(store.messages.length, 200);
    expect(guild.limits.toSet(), {200});
    await tester.pumpWidget(const SizedBox());
    store.dispose();
  });

  testWidgets('deleted for good, it isn’t looked for', (tester) async {
    await open(tester);
    list(tester).jumpTo(3000);
    await settle(tester);
    final at = tester.widget<JumpList>(find.byType(JumpList)).jumps.spot!.key;
    guild.gone.add(int.parse(at.split(':').last) - 1000);
    guild.more(1);
    await settle(tester);
    expect(guild.limits.toSet(), {200});
    await tester.pumpWidget(const SizedBox());
    store.dispose();
  });
}
