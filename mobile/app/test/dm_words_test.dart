// A 1:1 chat's words, from core (guild_core::dm_words through
// lib/pure.dart): the blocked bar and the safety banner. Against a fake
// core; the words come from the host build of guild-ffi.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show BlockedBar, SafetyBanner;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'home';
  }
  final unblocked = <String>[];
  @override
  Future<void> setBlocked(String aci, bool blocked) async => unblocked.add(aci);
}

void main() {
  Widget host(Widget w) => MaterialApp(home: Scaffold(body: Column(children: [const Spacer(), w])));

  testWidgets('the blocked bar says why, in core’s words, and Unblock unblocks', (tester) async {
    final store = _Store(_Guild());
    await tester.pumpWidget(host(BlockedBar(store: store, ch: const {'kind': 'dm', 'name': 'Bo', 'peer': 'bo', 'blocked': true})));
    expect(find.text('You blocked Bo'), findsOneWidget);
    expect(find.text('You won\'t get their messages or calls. Unblock them to talk again.'), findsOneWidget);
    await tester.tap(find.text('Unblock'));
    await tester.pumpAndSettle();
    expect(store.unblocked, ['bo']);
  });

  testWidgets('a changed safety number: core’s whole sentence', (tester) async {
    final store = _Store(_Guild());
    await tester.pumpWidget(host(SafetyBanner(store: store, ch: const {'kind': 'dm', 'name': 'Ada', 'peer': 'ada', 'safety_changed': true})));
    expect(find.text('Your safety number with Ada has changed. This could mean they reinstalled Signal or changed devices.'), findsOneWidget);
  });
}
