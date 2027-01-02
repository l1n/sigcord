// The channel editor offers core's kinds, Discord's six one at a time,
// and Directory only where listings can be posted; a channel's overrides
// are in core's words (guild_core::channel_editor, through sg_pure), as
// the computer has them. The phone offered four kinds with Forum and
// Media as switches on top. Against fakes.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelEditor;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/overrides.dart' show ChannelPermissionsScreen;
import 'package:signal_guilds/pure.dart';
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
  testWidgets('the channel editor: Discord\'s six kinds, one at a time', (tester) async {
    final guild = _Guild();
    final store = _Store(guild);
    await tester.pumpWidget(_opener((ctx) => showChannelEditor(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final chips = tester.widgetList<ChoiceChip>(find.byType(ChoiceChip)).map((c) => (c.label as Text).data).toList();
    expect(chips, ['Text', 'Voice', 'Forum', 'Announcement', 'Stage', 'Media']);
    await tester.tap(find.widgetWithText(ChoiceChip, 'Media'));
    await tester.pumpAndSettle();
    expect(find.text(Pure.channelKindChoices('media').firstWhere((c) => c['key'] == 'media')['help'] as String), findsOneWidget);
    await tester.enterText(find.widgetWithText(TextField, 'Channel name'), 'photos');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    final sent = guild.sent('create_channel');
    expect((sent['kind'], sent['forum'], sent['media']), ('text', true, true));
  });

  // Core's pick for the kind, until one is picked or the one whose "+" was
  // pressed: that stays, as Discord's does.
  testWidgets('a new channel\'s category goes with its kind until one is picked', (tester) async {
    Future<void> kind(String label) async {
      await tester.tap(find.widgetWithText(ChoiceChip, label));
      await tester.pumpAndSettle();
    }

    String? shown() => tester.state<FormFieldState<String?>>(find.byType(DropdownButtonFormField<String?>)).value;
    for (final plus in [null, 't']) {
      final guild = _Guild();
      final store = _Store(guild)
        ..tree = {
          'categories': const [
            {'id': 't', 'name': 'Chats', 'channels': [{'id': 'a', 'kind': 'text'}]},
            {'id': 'v', 'name': 'Lounges', 'channels': [{'id': 'b', 'kind': 'voice'}]},
            {'id': 'o', 'name': 'Others', 'channels': []},
          ]
        };
      await tester.pumpWidget(_opener((ctx) => showChannelEditor(ctx, store, category: plus)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(shown(), 't');
      await kind('Voice');
      expect(shown(), plus ?? 'v');
      await kind('Text');
      expect(shown(), 't');
      await tester.tap(find.byType(DropdownButtonFormField<String?>));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Others').last);
      await tester.pumpAndSettle();
      await kind('Stage');
      expect(shown(), 'o', reason: 'picked: it stays');
      await tester.enterText(find.widgetWithText(TextField, 'Channel name'), 'lounge');
      await tester.pump();
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect((guild.sent('create_channel')['category'], guild.sent('create_channel')['kind']), ('o', 'stage'));
    }
  });

  testWidgets('Directory only for a text or announcement chat', (tester) async {
    for (final (kind, shows) in [('text', true), ('voice', false)]) {
      final guild = _Guild();
      guild.answers['channel_settings'] = (_) => {
            'name': 'room',
            'topic': '',
            'category': null,
            'kind': kind,
            'roles': const [],
            'slowmode': 0,
            'forum': false,
            'media': false,
            'directory': false,
          };
      final store = _Store(guild);
      await tester.pumpWidget(_opener((ctx) => showChannelEditor(ctx, store, channel: {'id': 'c1'})));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(find.text('Directory channel'), shows ? findsOneWidget : findsNothing, reason: kind);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(guild.sent('edit_channel').containsKey('kind'), isFalse, reason: 'its kind left as it was');
    }
  });

  testWidgets('a channel\'s overrides in core\'s words', (tester) async {
    final guild = _Guild();
    guild.answers['channel_overrides'] = (_) => [
          {'kind': 'everyone', 'allow': const [], 'deny': const ['send_messages']}
        ];
    await tester.pumpWidget(_app(ChannelPermissionsScreen(store: _Store(guild), channel: {'id': 'c1', 'name': 'general'})));
    await tester.pumpAndSettle();
    expect(find.text('Send Messages'), findsOneWidget);
    expect(find.text('Add Reactions'), findsOneWidget);
    expect(find.text('Post in the channel (and reply in its threads).'), findsOneWidget);
  });
}
