// What only official Signal sends (special.dart), in a real message tile:
// a shared contact's card (Message opens the chat when its number is a
// Signal account we know; Copy number copies it), a payment's and a gift
// badge's notices, a story reply's line above its text, a story reaction
// and a newer Signal's message as quiet lines. guild-core works out the
// lines (its tests check them); these check the tiles show them. The
// native library isn't loaded under `flutter test`: the store is a fake.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/special.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Store extends Fake implements GuildStore {
  final opened = <String>[];

  @override
  Json? channel = {'group': 'g', 'kind': 'dm', 'can_react': true, 'can_send': true};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => true;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  Future<void> openDm(String aci, {bool jump = false}) async => opened.add(aci);
}

Json _msg(Json special, {String body = ''}) => {
      'group': 'g',
      'author': 'grace',
      'author_name': 'Grace',
      'author_color': null,
      'sent_at': DateTime(2026, 12, 18, 10).millisecondsSinceEpoch,
      'body': body,
      'spans': body.isEmpty
          ? const []
          : [
              {
                'segment': {'t': 'text', 'text': body}
              }
            ],
      'reactions': const [],
      'special': special,
    };

Json _view(String kind, String text, {String title = '', String detail = '', String note = '', String summary = '', List<Json> contacts = const []}) =>
    {'kind': kind, 'icon': '', 'title': title, 'text': text, 'note': note, 'detail': detail, 'summary': summary, 'contacts': contacts};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;
  late List<String> copied;
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  setUp(() {
    store = _Store();
    copied = [];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
      return null;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  Future<void> show(WidgetTester tester, Json msg) => tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false)])),
      ));

  Json card({String? aci}) => _view('contact', 'Ada Lovelace', title: 'Contact', summary: '👤 Contact: Ada Lovelace', contacts: [
        {
          'name': 'Ada Lovelace',
          'organization': 'Night Owls',
          'numbers': [
            {'value': '(555) 010-0101', 'label': 'Mobile'}
          ],
          'emails': [
            {'value': 'ada@example.org', 'label': 'Work'}
          ],
          'addresses': const [],
          'avatar': null,
          'aci': aci,
        }
      ]);

  testWidgets('a shared contact: its card, Message and Copy number', (tester) async {
    await show(tester, _msg(card(aci: 'ada-aci')));
    expect(find.byKey(const ValueKey('contact-card')), findsOneWidget);
    for (final t in ['Ada Lovelace', 'Night Owls', '(555) 010-0101', 'Mobile', 'ada@example.org', 'Work']) {
      expect(find.text(t), findsOneWidget, reason: t);
    }
    await tester.tap(find.text('Message'));
    expect(store.opened, ['ada-aci']);
    await tester.tap(find.text('Copy number'));
    await tester.pump();
    expect(copied, ['(555) 010-0101']);
    expect(find.text('Number copied'), findsOneWidget);
  });

  testWidgets('no Message when the number is no Signal account we know', (tester) async {
    await show(tester, _msg(card()));
    expect(find.text('Message'), findsNothing);
    expect(find.text('Copy number'), findsOneWidget);
  });

  testWidgets('payments and gift badges are notices that point to the phone', (tester) async {
    await show(
        tester,
        _msg(_view('payment', 'Grace sent you a payment',
            title: 'Payment received', note: 'pizza', detail: "Payments need Signal on your phone: check it there for this payment's status.")));
    expect(find.byKey(const ValueKey('special-payment')), findsOneWidget);
    expect(find.text('Payment received'), findsOneWidget);
    expect(find.text('Grace sent you a payment'), findsOneWidget);
    expect(find.text('“pizza”'), findsOneWidget);
    expect(find.textContaining('Signal on your phone'), findsOneWidget);
    await show(tester, _msg(_view('gift_badge', 'Grace sent you a gift badge', title: 'Gift badge', detail: 'Open Signal on your phone to redeem it.')));
    expect(find.text('Grace sent you a gift badge'), findsOneWidget);
    expect(find.text('Open Signal on your phone to redeem it.'), findsOneWidget);
  });

  testWidgets('a story reply keeps its text under its line; a reaction and a newer message are quiet lines', (tester) async {
    await show(tester, _msg(_view('story_reply', 'Replied to your story'), body: 'that view'));
    expect(find.byKey(const ValueKey('story-reply')), findsOneWidget);
    expect(find.text('Replied to your story'), findsOneWidget);
    expect(find.textContaining('that view', findRichText: true), findsOneWidget);
    // The line comes first, as Signal's quote of the story does.
    expect(tester.getTopLeft(find.text('Replied to your story')).dy, lessThan(tester.getTopLeft(find.textContaining('that view', findRichText: true)).dy));
    await show(tester, _msg(_view('story_reaction', 'Reacted 🔥 to your story')));
    expect(find.byKey(const ValueKey('special-story_reaction')), findsOneWidget);
    await show(tester, _msg(_view('unsupported', "This message can't be shown in sigcord yet.", detail: 'Grace sent it with a newer Signal feature.')));
    expect(find.text("This message can't be shown in sigcord yet."), findsOneWidget);
    expect(find.text('Grace sent it with a newer Signal feature.'), findsOneWidget);
  });

  testWidgets('a deleted one shows as deleted', (tester) async {
    await show(tester, {..._msg(card(aci: 'ada-aci')), 'deleted': true});
    expect(find.byKey(const ValueKey('contact-card')), findsNothing);
    expect(find.text('This message was deleted.'), findsOneWidget);
  });

  test('lists use its one line', () {
    expect(specialSummary(_msg(card())), '👤 Contact: Ada Lovelace');
    expect(specialSummary({'body': 'hi'}), isNull);
  });
}
