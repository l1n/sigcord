// A Signal group its admin ended while it's open (docs/design/ended-groups.md):
// core's line takes the box's place, the desktop's too, and there's no call to
// start. The demo is core's own; that its admin ended the group is added to
// what core answers, as `tests/it/ended_groups.rs` says core answers it.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_ui.dart' show GroupCallButton;
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

const _why = "You can't send messages because the group has ended.";

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  /// The group its admin has ended.
  String? ended;
  void end(String group) {
    ended = group;
    _changes.add({'type': 'servers'});
  }

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    try {
      final out = core.call(method, params);
      if (method != 'channels' || ended == null) return out;
      for (final ch in _channels(out)) {
        if (ch['group'] == ended) ch.addAll({'ended': true, 'can_send': false, 'can_react': false, 'send_refusal': _why});
      }
      return out;
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

Iterable<Json> _channels(dynamic tree) => [for (final c in (tree as Map)['categories'] as List) ...(c['channels'] as List).cast<Json>()];

void main() {
  testWidgets("its chat closes, in core's words, and has no call to start", (tester) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    // The test font is wider than any phone's.
    tester.platformDispatcher.textScaleFactorTestValue = 0.5;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
    final core = CoreDemo.start();
    final guild = _Guild(core);
    final store = GuildStore(guild, demo: true);
    Future<void> settle() async {
      for (var i = 0; i < 6; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
        await tester.pump(const Duration(milliseconds: 300));
      }
    }

    await store.init();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: HomeScreen(store: store)));
    await settle();
    final family = _channels(core.call('channels', {'server': 'home'})).singleWhere((c) => c['name'] == 'Family')['group'] as String;
    await store.selectServer('home', open: family);
    await settle();
    TextField box() => tester.widget<TextField>(find.byType(TextField));
    expect(store.channel?['group'], family);
    expect(find.byType(GroupCallButton), findsOneWidget);
    expect(box().enabled, isNot(false));

    guild.end(family);
    await settle();
    expect(box().enabled, isFalse);
    expect(box().decoration?.hintText, _why);
    expect(find.byType(GroupCallButton), findsNothing, reason: 'nobody could join it');
    await tester.pumpWidget(const SizedBox());
    store.dispose();
    core.stop();
  });
}
