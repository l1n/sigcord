// Scheduled messages on the phone (scheduled.dart), on core's own demo: a
// long press on Send has the times, what's written goes to the schedule
// and comes back if it's refused, and the list over the box sends, puts
// off, edits and deletes. The alarms the phone sets hear of each, without
// a word of what's in them (scheduled_alarms.dart).
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backups.dart' show showCreateBackup;
import 'package:signal_guilds/messages.dart' show ChannelView, MessageTile;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/scheduled.dart' show Scheduling, showScheduled;
import 'package:signal_guilds/scheduled_alarms.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'core_demo.dart';

const _ours = {
  'schedule', 'scheduled', 'open_scheduled', 'close_scheduled', 'edit_scheduled', 'reschedule', 'send_scheduled_now', 'delete_scheduled', //
  'scheduled_leaving', 'scheduled_reminders', 'delete_chat_ask', 'unreadable_seen',
};

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  /// Said in place of core's answer, which it gives all the same.
  final instead = <String, Object?>{};

  /// Every method asked for, in order.
  final asked = <String>[];

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    asked.add(method);
    if (!_ours.contains(method)) return const {'messages', 'follow_targets', 'threads'}.contains(method) ? <dynamic>[] : null;
    final Object? out;
    try {
      out = core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
    if (method != 'scheduled' && !method.startsWith('scheduled_') && method != 'delete_chat_ask') _changes.add({'type': 'scheduled'});
    return instead.containsKey(method) ? instead[method] : out;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late CoreDemo core;
  late GuildStore store;
  late _Guild guild;
  late String general;

  setUp(() {
    core = CoreDemo.start();
    guild = _Guild(core);
    store = GuildStore(guild);
    general = core.channel('general');
  });
  tearDown(() async {
    await LaterAlarms.stop();
    core.stop();
  });

  Future<void> open(WidgetTester tester, {Json more = const {}}) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    await tester.runAsync(() => store.selectChannel({'group': general, 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true, ...more}));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
  }

  /// The app goes behind another and comes back, by each step a phone tells
  /// it of.
  void steps(List<AppLifecycleState> to) => to.forEach(TestWidgetsFlutterBinding.instance.handleAppLifecycleStateChanged);
  void leave() => steps(const [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]);
  void comeBack() => steps(const [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]);

  List<Json> waiting() => ((core.call('scheduled', {'chat': general}) as Map)['items'] as List).cast<Json>();
  final send = find.widgetWithIcon(IconButton, Icons.send_rounded);
  String typed(WidgetTester tester) => tester.widget<TextField>(find.byType(TextField)).controller!.text;

  Future<void> hold(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump();
    await tester.longPress(send);
    await tester.pumpAndSettle();
  }

  testWidgets('a long press on Send has the times, and one waits over the box', (tester) async {
    await open(tester);
    await hold(tester, '**good** morning');
    expect(find.text('Schedule message'), findsOneWidget);
    expect(find.text('Pick Date & Time'), findsOneWidget);
    // Nothing here stays connected while closed: it reminds instead.
    expect(find.textContaining('you\'ll get a reminder'), findsOneWidget);
    final first = Pure.scheduleOffers().first;
    await tester.tap(find.text(first['label'] as String));
    await tester.pumpAndSettle();
    expect((waiting().single['source'], waiting().single['due']), ('**good** morning', first['at']));
    expect(typed(tester), '');
    expect(find.text('1 message scheduled'), findsOneWidget);

    await tester.tap(find.text('See all'));
    await tester.pumpAndSettle();
    expect(find.text(first['label'] as String), findsOneWidget);
    final said = find.descendant(of: find.byType(MessageTile), matching: find.textContaining('good morning', findRichText: true)).last;
    expect(tester.getTopLeft(said).dx, tester.getTopLeft(find.text(first['label'] as String)).dx, reason: 'under its time, no room for a face');
    await tester.tap(find.byIcon(Icons.more_vert_rounded));
    await tester.pumpAndSettle();
    expect([for (final t in tester.widgetList<ListTile>(find.byType(ListTile))) (t.title as Text).data], ['Reschedule', 'Send now', 'Edit', 'Copy', 'Delete']);
    await tester.tap(find.text('Send now'));
    await tester.pumpAndSettle();
    expect(waiting(), isEmpty);
    expect(find.text('Nothing is scheduled here.'), findsOneWidget);
    final sent = (core.call('messages', {'group': general, 'limit': 5}) as List).cast<Json>();
    expect(sent.where((m) => m['is_me'] == true && m['body'] == 'good morning'), hasLength(1));
  });

  testWidgets('it is put off, changed and deleted from the list', (tester) async {
    await open(tester);
    await hold(tester, 'helo');
    await tester.tap(find.text('Pick Date & Time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Schedule send'));
    await tester.pumpAndSettle();
    final due = waiting().single['due'] as int;
    expect(due - DateTime.now().millisecondsSinceEpoch, inInclusiveRange(0, 5 * 60000));

    Future<void> act(String label) async {
      await tester.tap(find.byIcon(Icons.more_vert_rounded));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
    }

    await tester.tap(find.text('See all'));
    await tester.pumpAndSettle();
    // A day later, by its picker.
    await act('Reschedule');
    expect(find.byKey(const ValueKey('schedule-send')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('schedule-day')));
    await tester.pumpAndSettle();
    final day = DateTime.fromMillisecondsSinceEpoch(due).add(const Duration(days: 1));
    if (day.day == 1) await tester.tap(find.byIcon(Icons.chevron_right));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(DatePickerDialog), matching: find.text('${day.day}')).first);
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('schedule-send')));
    await tester.pumpAndSettle();
    expect(DateTime.fromMillisecondsSinceEpoch(waiting().single['due'] as int).day, day.day);

    // Its time comes while it's open: core says so on saving, and the list
    // shows it.
    guild.instead['edit_scheduled'] = 'Its time came while you were changing it.';
    await act('Edit');
    expect(tester.widget<TextField>(find.byKey(const ValueKey('scheduled-text'))).controller!.text, 'helo');
    await tester.enterText(find.byKey(const ValueKey('scheduled-text')), 'hello');
    await tester.tap(find.byKey(const ValueKey('scheduled-save')));
    await tester.pumpAndSettle();
    expect(waiting().single['source'], 'hello');
    expect(find.descendant(of: find.byKey(const ValueKey('scheduled-said')), matching: find.text('Its time came while you were changing it.')), findsOneWidget);

    // Swept away without saving, the same: core is told it's closed.
    guild.instead['close_scheduled'] = 'Closed too late.';
    await act('Edit');
    await tester.tapAt(const Offset(200, 20));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('scheduled-text')), findsNothing);
    expect(find.text('Closed too late.'), findsOneWidget);

    await act('Delete');
    expect(waiting(), hasLength(1), reason: 'asks first');
    await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
    await tester.pumpAndSettle();
    expect(waiting(), isEmpty);
  });

  testWidgets('in a thread: it waits there and in its channel', (tester) async {
    final root = (core.call('messages', {'group': general, 'limit': 5}) as List).cast<Json>().firstWhere((m) => m['deleted'] != true && m['system'] == null);
    final id = core.call('create_thread', {'group': general, 'author': root['author'], 'sent_at': root['sent_at'], 'name': 'Owls'}) as String;
    await open(tester);
    store.serverId = core.server;
    final thread = {'id': id, 'name': 'Owls', 'group': general, 'root_author': root['author'], 'root_sent_at': root['sent_at'], 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    await tester.pump(const Duration(milliseconds: 100));
    await hold(tester, 'to the owls');
    await tester.tap(find.text(Pure.scheduleOffers().last['label'] as String));
    await tester.pumpAndSettle();
    final one = waiting().single;
    expect((one['source'], one['thread'], one['thread_line']), ('to the owls', id, 'In Owls'));
    expect(typed(tester), '');
    expect(find.text('1 message scheduled'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('refused, what was typed comes back', (tester) async {
    await open(tester);
    await hold(tester, '/shrug');
    await tester.tap(find.text(Pure.scheduleOffers().first['label'] as String));
    await tester.pumpAndSettle();
    expect(waiting(), isEmpty);
    expect(typed(tester), '/shrug');
    expect(store.notice, contains('can\'t be scheduled'));
  });

  testWidgets('slowmode holds Send, not scheduling', (tester) async {
    await open(tester, more: {'slowmode': 30, 'slowmode_wait': 25});
    await tester.enterText(find.byType(TextField), 'later');
    await tester.pump();
    expect(tester.widget<IconButton>(send).onPressed, isNull);
    await tester.longPress(send);
    await tester.pumpAndSettle();
    expect(find.text('Schedule message'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a backup says first that they stay behind', (tester) async {
    core.call('schedule', {'group': general, 'text': 'later', 'due': DateTime.now().millisecondsSinceEpoch + 3600000});
    await open(tester);
    unawaited(showCreateBackup(tester.element(find.byType(ChannelView)), store));
    await tester.pumpAndSettle();
    expect(find.text('1 scheduled message isn\'t in the backup'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.text('Create backup'), findsNothing);
  });

  testWidgets('the phone\'s alarms follow what waits, and say nothing of it', (tester) async {
    final told = <List<dynamic>>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(LaterAlarms.ch, (call) async {
      if (call.method == 'allowed') return true;
      told.add((call.arguments as Map)['items'] as List);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(LaterAlarms.ch, null));
    final due = DateTime.now().millisecondsSinceEpoch + 3600000;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    LaterAlarms.start(store);
    await tester.pump();
    expect(told, [isEmpty]);
    final id = await guild.call('schedule', {'group': general, 'text': 'the surprise', 'due': due});
    await tester.pump();
    final one = told.last.single as Map;
    expect((one['id'], one['at'], one['remind'], one['group'], one['server']), (id, due, due, general, core.server));
    expect(one['title'], 'Scheduled message');
    expect(one['body'], contains('general'));
    expect('$one', isNot(contains('surprise')));
    await guild.call('delete_scheduled', {'id': id});
    await tester.pump();
    expect(told.last, isEmpty);

    // Left with one that's due and hasn't gone: core is asked again, for
    // when to remind of it now.
    final again = {
      'id': 7,
      'at': 1000,
      'remind_at': 61000,
      'shown': {'title': 'Scheduled message', 'body': 'Open sigcord to send it to Ada.', 'group': 'g', 'server': null},
    };
    guild.instead['scheduled_reminders'] = [again];
    told.clear();
    leave();
    addTearDown(comeBack);
    await tester.pump();
    expect(told.single.single, containsPair('remind', 61000));
    expect(told.single.single, containsPair('at', 1000));
  });

  testWidgets('with notifications off it doesn’t promise a reminder', (tester) async {
    var on = false;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(LaterAlarms.ch, (call) async => call.method == 'allowed' ? on : null);
    addTearDown(() {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(LaterAlarms.ch, null);
      LaterAlarms.reminds.value = true;
    });
    String note(String runs) => Pure.scheduleWords(runs)['note'] as String;
    await open(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    LaterAlarms.start(store);
    await tester.pump();
    await hold(tester, 'later');
    expect(find.text(note('unreminded')), findsOneWidget);
    expect(note('unreminded'), isNot(contains('you\'ll get a reminder')));
    // Turned on in the phone's settings, it's said at once on coming back.
    on = true;
    leave();
    comeBack();
    await tester.pumpAndSettle();
    expect(find.text(note('open')), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('one that can’t be read is said from Home until it’s seen', (tester) async {
    const line = 'Ada: a scheduled message couldn\'t be read, so it won\'t be sent.';
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: Builder(
          builder: (context) => Column(children: [
            TextButton(onPressed: () => showScheduled(context, store), child: const Text('Home')),
            TextButton(onPressed: () => showScheduled(context, store, group: general), child: const Text('the chat')),
          ]),
        ),
      ),
    ));
    // A chat's own list says nothing of it, and closing that isn't seeing it.
    await tester.tap(find.text('the chat'));
    await tester.pumpAndSettle();
    Navigator.pop(tester.element(find.text('Nothing is scheduled here.')));
    await tester.pumpAndSettle();
    expect(guild.asked, isNot(contains('unreadable_seen')));

    guild.instead['scheduled'] = {'items': <Json>[], 'bar': '1 scheduled message wasn\'t sent', 'alert': true, 'unreadable': [line]};
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    expect(find.text(line), findsOneWidget);
    expect(find.text('Nothing is scheduled here.'), findsNothing);
    expect(guild.asked, isNot(contains('unreadable_seen')), reason: 'still there while it’s read');
    Navigator.pop(tester.element(find.text(line)));
    await tester.pumpAndSettle();
    expect(guild.asked, contains('unreadable_seen'));
  });

  test('deleting a chat says what’s scheduled in it', () async {
    final due = DateTime.now().millisecondsSinceEpoch + 3600000;
    final before = await store.askDeletingChat(general, 'Ada');
    expect(before, Pure.deleteChatConfirm('Ada'));
    core.call('schedule', {'group': general, 'text': 'later', 'due': due});
    final ask = await store.askDeletingChat(general, 'Ada');
    expect(ask['body'], '${before['body']} The message scheduled in it goes too, without being sent.');
    expect(ask['title'], before['title']);
  });
}
