// Call links we made (call_links.dart, call_requests.dart), against a made-up
// core and call server: the list, a rename the server turns down and one it
// takes, Require admin approval, Delete's question, a link whose passkey is
// lost, and in a call on ours, people asking to join.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_links.dart';
import 'package:signal_guilds/call_requests.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart';

import 'calls_test.dart' show FakeCalls, room1;

Json view(String title, {bool ours = true, bool approval = true, String? warning}) => {
      'room': title == 'Chess club' ? room1 : 'room of $title',
      'link': 'https://signal.link/call/#key=$title',
      'title': title,
      'name': title,
      'state': 'live',
      'note': approval ? 'An admin lets each person in' : 'Anyone with the link can join',
      'warning': warning,
      'approval': approval,
      'can_join': true,
      'can_change': ours,
      'can_delete': ours,
      'can_remove': !ours,
    };

class _Guild extends Fake implements Guild {
  final out = StreamController<Json>.broadcast();
  final asks = <Json>[];
  var links = [view('Chess club'), view('Reading group', ours: false, warning: 'This link’s admin key is lost.')];
  @override
  Stream<Json> get changes => out.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    if (method != 'call_links') return null;
    final ask = params['ask'] as Json;
    asks.add(ask);
    switch (ask['ask']) {
      case 'list':
        return links;
      case 'to_read':
        return <dynamic>[];
      case 'start':
        final l = links.firstWhere((l) => l['room'] == ask['room']);
        return {'link': l['link'], 'admin': 'cGFzcw==', 'change': ask['change']};
      case 'done':
        final answer = ask['answer'] as Json;
        if (answer['fail'] != null) throw NativeError('Turned down: ${answer['fail']}');
        links = [
          for (final l in links)
            if (l['room'] != ask['room']) l else if (answer['info'] != null) {...l, ...answer['info'] as Json},
        ];
        out.add({'type': 'call_links'});
      case 'remove':
        links = [...links]..removeWhere((l) => l['room'] == ask['room']);
        out.add({'type': 'call_links'});
      case 'read':
        throw NativeError('That call link doesn’t exist.');
    }
    return null;
  }
}

class _Service extends FakeCalls {
  Json? next;
  @override
  Future<Json> createLink(String name) {
    asked.add('make $name');
    return super.createLink(name);
  }

  @override
  Future<Json> askLink(String link, {String? admin, Json? change}) async {
    asked.add('ask ${change?['change']} with ${admin ?? 'no key'}');
    final n = next;
    next = null;
    if (n != null) return n;
    return switch (change?['change']) {
      'rename' => {
          'info': {'title': change!['name'], 'name': change['name']},
        },
      'approval' => {
          'info': {'approval': change!['on'], 'note': 'Anyone with the link can join'},
        },
      'delete' => {'deleted': true},
      _ => {
          'fail': {'status': 404},
        },
    };
  }

  @override
  Future<void> answerRequest(String aci, bool letIn) async => asked.add('${letIn ? 'let in' : 'refuse'} $aci');
  @override
  Future<void> removeFromCall(String aci, bool block) async => asked.add('${block ? 'block' : 'remove'} $aci');
}

class _Store extends GuildStore {
  _Store(super.g, this._calls);
  final CallController _calls;
  final notices = <String>[];
  @override
  CallController get calls => _calls;
  @override
  String nameOf(String aci) => aci[0].toUpperCase() + aci.substring(1);
  @override
  void showNotice(String text) => notices.add(text);
}

void main() {
  late _Guild guild;
  late _Service service;
  late _Store store;
  setUp(() {
    guild = _Guild();
    service = _Service();
    store = _Store(guild, CallController(service)..me = 'me');
  });

  Future<void> open(WidgetTester t, void Function(BuildContext) show) async {
    t.view.physicalSize = const Size(1200, 2600);
    addTearDown(t.view.reset);
    await t.pumpWidget(MaterialApp(
      home: Builder(builder: (c) => Scaffold(body: Center(child: TextButton(onPressed: () => show(c), child: const Text('go'))))),
    ));
    await t.tap(find.text('go'));
    await t.pumpAndSettle();
  }

  testWidgets('ours: renamed, changed and deleted, each only once the server agrees', (t) async {
    await open(t, (c) => showCallLinks(c, store));
    expect(find.text('Your call links'), findsOneWidget);
    await t.tap(find.text('Chess club'));
    await t.pumpAndSettle();

    // Turned down: the old name stays, and so does what was typed.
    await t.tap(find.byTooltip('Rename'));
    await t.pumpAndSettle();
    service.next = {'fail': 'offline'};
    await t.enterText(find.widgetWithText(TextField, 'Call name'), 'Go club');
    await t.tap(find.text('Save'));
    await t.pumpAndSettle();
    expect(find.textContaining('Turned down'), findsOneWidget);
    expect(guild.links.first['title'], 'Chess club');
    expect(find.widgetWithText(TextField, 'Go club'), findsOneWidget);
    await t.tap(find.text('Save'));
    await t.pumpAndSettle();
    expect(guild.links.first['title'], 'Go club');
    expect(find.text('Save'), findsNothing);
    expect(service.asked, everyElement('ask rename with cGFzcw=='));

    await t.tap(find.text('Require admin approval'));
    await t.pumpAndSettle();
    expect(guild.links.first['approval'], false);

    // Asked first, in core's words; Cancel keeps it.
    await t.tap(find.text('Delete link'));
    await t.pumpAndSettle();
    expect(find.text('Delete call link?'), findsOneWidget);
    await t.tap(find.text('Cancel'));
    await t.pumpAndSettle();
    expect(guild.links, hasLength(2));
    expect(service.asked, isNot(contains(startsWith('ask delete'))));
    await t.tap(find.text('Delete link'));
    await t.pumpAndSettle();
    await t.tap(find.text('Delete'));
    await t.pumpAndSettle();
    expect(guild.links.map((l) => l['title']), ['Reading group']);
    expect(store.notices, ['Call link deleted']);
    expect(find.text('Go club'), findsNothing);
    await t.pumpWidget(const SizedBox());
  });

  testWidgets('a lost passkey: says so, and only offers to take it off the list', (t) async {
    await open(t, (c) => showCallLinks(c, store));
    await t.tap(find.text('Reading group'));
    await t.pumpAndSettle();
    expect(find.text('This link’s admin key is lost.'), findsOneWidget);
    for (final gone in ['Delete link', 'Require admin approval']) {
      expect(find.text(gone), findsNothing);
    }
    expect(find.byTooltip('Rename'), findsNothing);
    await t.tap(find.text('Remove from the list'));
    await t.pumpAndSettle();
    expect(guild.links.map((l) => l['title']), ['Chess club']);
    await t.pumpWidget(const SizedBox());
  });

  testWidgets('the keyboard’s Done makes a link, and opens a pasted one', (t) async {
    await open(t, (c) => showCallLinks(c, store));
    await t.enterText(find.byType(TextField).first, 'Standup');
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.pumpAndSettle();
    expect(service.asked, ['make Standup']);
    await t.pumpWidget(const SizedBox());

    await open(t, (c) => showCallLinks(c, store));
    await t.enterText(find.byType(TextField).last, 'https://signal.link/call/#key=bcdf-ghkm-npqr-stxz-bcdf-ghkm-npqr-stxz');
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.pumpAndSettle();
    expect(find.text('Join call'), findsOneWidget, reason: 'the link’s own sheet');
    await t.pumpWidget(const SizedBox());
  });

  testWidgets('a link that is gone says so, and offers no Join', (t) async {
    await open(t, (c) => showCallLink(c, store, 'https://signal.link/call/#key=x'));
    expect(find.text('That call link doesn’t exist.'), findsOneWidget);
    expect(t.widget<FilledButton>(find.ancestor(of: find.text('Join call'), matching: find.bySubtype<FilledButton>())).onPressed, isNull);
  });

  testWidgets('people asking to join our call: let in, refused, removed', (t) async {
    final c = store.calls;
    await c.joinLink('https://signal.link/call/#key=x', title: 'Chess club');
    service.send({'event': 'group', 'group': room1, 'phase': 'waiting'});
    expect(c.waitingWords, 'Waiting to be let in…');
    service.send({'event': 'group', 'group': room1, 'phase': 'joined'});
    expect(c.canRemove, isFalse, reason: 'not our link, that we know');
    service.send({'event': 'join_requests', 'group': room1, 'who': ['ada', 'bo']});
    await t.pumpWidget(MaterialApp(
      home: Scaffold(body: ListenableBuilder(listenable: c, builder: (_, __) => JoinRequests(store: store))),
    ));
    expect(find.text('2 people would like to join'), findsOneWidget);
    await t.tap(find.text('Refuse').first);
    await t.pump();
    expect(find.text('Bo would like to join'), findsOneWidget);
    expect(askingLine(store), 'Bo would like to join');
    await t.tap(find.text('Let in'));
    await t.pump();
    expect(find.text('Let in'), findsNothing);
    expect(service.asked, containsAllInOrder(['refuse ada', 'let in bo']));

    service.send({
      'event': 'group_people',
      'group': room1,
      'people': [
        {'aci': 'bo', 'muted': false, 'demux': 7, 'video': false, 'presenting': false},
      ],
    });
    await open(t, (ctx) => askRemoveFromCall(ctx, store, 'bo'));
    expect(find.text('Remove Bo from the call?'), findsOneWidget);
    await t.tap(find.text('Block from call'));
    await t.pumpAndSettle();
    expect(service.asked.last, 'block bo');
    c.dispose();
  });
}
