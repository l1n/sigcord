// Newer Flutter asserts when a tappable ListTile's ink would paint under a
// coloured box: lists in coloured popups put a Material of their own in
// between (lib/commands.dart, lib/activities.dart, the composer's mentions).
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/commands.dart' show CommandSuggestions;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Store extends Fake implements GuildStore {
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
}

void main() {
  testWidgets('command suggestions: a tap picks one, and its ink shows above the list', (tester) async {
    final picked = <String>[];
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: CommandSuggestions(
          store: _Store(),
          typed: '/r',
          commands: const [
            {'name': 'roll', 'usage': '[sides]', 'description': 'Roll a die', 'bot': 'b1', 'bot_name': 'Dice'},
          ],
          onPick: (c) => picked.add(c['name'] as String),
        ),
      ),
    ));
    expect(find.text('COMMANDS MATCHING /R'), findsOneWidget);
    await tester.tap(find.text('Roll a die'));
    expect(picked, ['roll']);
    final material = find.ancestor(of: find.byType(ListTile), matching: find.byType(Material)).first;
    expect(tester.widget<Material>(material).type, MaterialType.transparency);
  });
}
