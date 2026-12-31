// Sending a contact card (share_contact.dart, docs/design/contact-cards.md)
// on the phone: someone from the list, the phone's own picker, or typed in;
// what's ticked shows in the preview and goes. The session is a fake; the
// rows, the preview and the words are core's, through the host library.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/share_contact.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

const _ada = '00000000-0000-4000-8000-000000000001';

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  bool refuses = false;

  @override
  Stream<Json> get changes => const Stream.empty();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'shareable_people':
        return [
          if ('ada'.contains((params['query'] as String).toLowerCase())) {'aci': _ada, 'name': 'Ada', 'number': '+15555550100', 'me': false},
        ];
      case 'contact_draft':
        return {
          'name': 'Ada',
          'fields': [
            for (final (k, v) in const [('account', _ada), ('photo', _ada), ('number', '+15555550100')]) {'kind': k, 'value': v, 'label': '', 'on': false},
          ],
          'number': '',
          'email': '',
        };
      case 'share_contact':
        if (refuses) throw NativeError('Only admins can post here.');
        return 7;
      case 'messages':
        return <dynamic>[];
    }
    return null;
  }
}

Future<(GuildStore, _Guild)> _open(WidgetTester tester, {String? server, Json? thread, Json? reply, void Function(Json)? replied}) async {
  tester.view.physicalSize = const Size(1200, 2600);
  addTearDown(tester.view.reset);
  final guild = _Guild();
  final store = GuildStore(guild)..channel = {'group': 'g1', 'can_send': true};
  addTearDown(store.dispose);
  await tester.pumpWidget(MaterialApp(
    theme: buildTheme(),
    home: Scaffold(body: Builder(builder: (c) => TextButton(onPressed: () => showShareContact(c, store, server: server, thread: thread, reply: reply, replied: replied), child: const Text('open')))),
  ));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  return (store, guild);
}

FilledButton _send(WidgetTester tester) => tester.widget(find.byKey(const ValueKey('share-contact-send')));
Finder _tick(String kind) => find.byWidgetPredicate((w) => w is CheckboxListTile && '${w.key}'.contains('share-contact-tick-$kind-'));
Finder get _card => find.byKey(const ValueKey('contact-card'));
Finder _inCard(String text) => find.descendant(of: _card, matching: find.text(text));

void main() {
  testWidgets('someone from the list: only what’s ticked goes', (tester) async {
    final (_, guild) = await _open(tester);
    await tester.enterText(find.byKey(const ValueKey('share-contact-search')), 'nobody');
    await tester.pumpAndSettle();
    expect(find.text('No contacts'), findsOneWidget);
    await tester.enterText(find.byKey(const ValueKey('share-contact-search')), 'ad');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('share-contact-$_ada')));
    await tester.pumpAndSettle();

    // Nothing's ticked, so nothing of hers is on the card, nor goes.
    for (final kind in ['account', 'photo', 'number']) {
      expect(tester.widget<CheckboxListTile>(_tick(kind)).value, isFalse, reason: kind);
    }
    expect(_send(tester).onPressed, isNull);
    expect(find.byKey(const ValueKey('share-contact-why')), findsOneWidget);
    expect(_inCard('+15555550100'), findsNothing);

    await tester.tap(_tick('number'));
    await tester.pump();
    expect(_inCard('+15555550100'), findsOneWidget);
    expect(_inCard('Message'), findsNothing, reason: 'her account isn’t ticked');
    await tester.tap(find.byKey(const ValueKey('share-contact-send')));
    await tester.pumpAndSettle();
    final sent = guild.calls.lastWhere((c) => c.$1 == 'share_contact').$2;
    expect(sent['group'], 'g1');
    expect(sent.containsKey('reply_to'), isFalse);
    final fields = ((sent['draft'] as Json)['fields'] as List).cast<Map>();
    expect({for (final f in fields) f['kind']: f['on']}, {'account': false, 'photo': false, 'number': true});
    expect(find.text('open'), findsOneWidget, reason: 'both pages are gone');
  });

  testWidgets('typed in, in a thread, replying there; a refusal stays on the form, and the reply', (tester) async {
    final done = <Json>[];
    final reply = {'author': _ada, 'sent_at': 42, 'body': 'who has the keys?'};
    final (_, guild) = await _open(tester, server: 's1', thread: {'id': 't1', 'group': 'g1'}, reply: reply, replied: done.add);
    await tester.tap(find.byKey(const ValueKey('share-contact-type')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const ValueKey('share-contact-name')), 'Bo');
    await tester.enterText(find.byKey(const ValueKey('share-contact-number')), '12');
    await tester.pump();
    expect(find.text('That doesn\'t look like a phone number.'), findsOneWidget);
    expect(_send(tester).onPressed, isNull);
    await tester.enterText(find.byKey(const ValueKey('share-contact-number')), '555-0199');
    await tester.pump();
    expect(_inCard('555-0199'), findsOneWidget);
    guild.refuses = true;
    await tester.tap(find.byKey(const ValueKey('share-contact-send')));
    await tester.pumpAndSettle();
    expect(find.text('Only admins can post here.'), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const ValueKey('share-contact-name'))).controller!.text, 'Bo', reason: 'nothing typed is lost');
    expect(done, isEmpty);
    guild.refuses = false;
    await tester.tap(find.byKey(const ValueKey('share-contact-send')));
    await tester.pumpAndSettle();
    final sent = guild.calls.lastWhere((c) => c.$1 == 'share_contact').$2;
    expect((sent['server'], sent['thread'], sent['group']), ('s1', 't1', 'g1'));
    expect(sent['reply_to'], {'author': _ada, 'sent_at': 42});
    expect(done.single, same(reply));
    expect(find.text('open'), findsOneWidget);
  });

  testWidgets('from the phone’s own picker: nothing ticked; cancelled, nothing opens', (tester) async {
    Object? picked;
    final asked = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), (c) async {
      asked.add(c.method);
      return picked;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), null));
    await _open(tester);
    await tester.tap(find.byKey(const ValueKey('share-contact-device')));
    await tester.pumpAndSettle();
    expect(asked, ['pickContact']);
    expect(find.byKey(const ValueKey('share-contact-send')), findsNothing);
    picked = {
      'name': 'Bo',
      'numbers': [
        {'value': '555-0100', 'label': 'Mobile'},
        {'value': '555-0101', 'label': 'Work'},
      ],
    };
    await tester.tap(find.byKey(const ValueKey('share-contact-device')));
    await tester.pumpAndSettle();
    expect(tester.widgetList<CheckboxListTile>(_tick('number')).map((t) => t.value), [false, false]);
    await tester.tap(_tick('number').last);
    await tester.pump();
    expect(_inCard('555-0101'), findsOneWidget);
    expect(_inCard('555-0100'), findsNothing);
  });
}
