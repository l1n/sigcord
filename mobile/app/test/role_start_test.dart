// The role editor starts as core's editor says (admin_view RoleStart and
// its swatches), as the computer's does. Against fakes.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showRoleEditor;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final answers = <String, dynamic Function(Map<String, dynamic>)>{};

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return answers[method]?.call(params);
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);

  Map<String, dynamic> sent(String method) => calls.lastWhere((c) => c.$1 == method).$2;
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final _Guild guild;
  @override
  Json? tree = {'categories': const []};
  @override
  Json? members = {'roles': const []};
  @override
  String? serverId = 's';
  @override
  Json? channel;
  @override
  List<Json> allChannels = [];
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }

  @override
  Future<String?> tried(Future<dynamic> Function() f) async {
    await f();
    return null;
  }

  @override
  Future<void> reload() async {}
  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
  @override
  List<Json> get memberList => const [];
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}

Widget _app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, home: home);

Widget _opener(void Function(BuildContext) open) =>
    _app(Scaffold(body: Builder(builder: (ctx) => TextButton(onPressed: () => open(ctx), child: const Text('open')))));

void main() {
  testWidgets('a new role starts as core says, with its swatches', (tester) async {
    final guild = _Guild();
    guild.answers['role_editor'] = (_) => {
          'permissions': const [],
          'start': {'name': '', 'color': 0x5865F2, 'emoji': '', 'hoist': true, 'mentionable': false},
          'colors': const [0x5865F2, 0x2ECC71],
        };
    await tester.pumpWidget(_opener((ctx) => showRoleEditor(ctx, _Store(guild))));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byType(CircleAvatar), findsNWidgets(2));
    await tester.enterText(find.widgetWithText(TextField, 'Role name'), 'Mods');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    final sent = guild.sent('create_role');
    expect((sent['color'], sent['hoist'], sent['mentionable']), (0x5865F2, true, false));
  });
}
