// A bridged server's emoji settings: those of other Discord servers stand
// apart, under a heading of their own, and can be taken out; with none,
// nothing says so. The words are core's; the session is a fake.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/guest_emoji.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  List<Json> guests = [];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch ((method, params['server'])) {
        ('guest_emoji', 's') => guests,
        _ => throw StateError('$method $params'),
      };
}

class _Store extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
  @override
  String? serverId = 's';
}

void main() {
  testWidgets('guests have a heading of their own, and are read again as the emoji change', (t) async {
    final store = _Store();
    final words = Pure.serverWords('emoji');
    Future<void> show(List<Json> own) async {
      await t.pumpWidget(MaterialApp(
          home: Scaffold(body: GuestEmoji(store: store, own: own, row: (e) => Text(':${e['name']}:')))));
      await t.pumpAndSettle();
    }

    final own = <Json>[];
    await show(own);
    expect(find.byType(Text), findsNothing);
    store.guild.guests = [
      {'name': 'splash'}
    ];
    await show(own);
    expect(find.byType(Text), findsNothing, reason: 'nothing changed in the server');
    await show([...own]);
    expect(find.text(words['guests_heading'] as String), findsOneWidget);
    expect(find.text(words['guests_note'] as String), findsOneWidget);
    expect(find.text(':splash:'), findsOneWidget);
  });
}
