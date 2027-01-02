// What TalkBack and VoiceOver get, on core's demo: every screen opened and
// walked as they walk it (docs/design/screen-readers.md). A new button
// without a name fails here, and one on a screen this doesn't open fails
// `every tap has its words`, which reads the source.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show defaultTargetPlatform, listEquals;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show MethodCall, MethodChannel, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/app_lock_view.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/audit.dart';
import 'package:signal_guilds/automod.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/background.dart';
import 'package:signal_guilds/backups.dart';
import 'package:signal_guilds/call_links.dart';
import 'package:signal_guilds/call_ui.dart';
import 'package:signal_guilds/chat_media.dart';
import 'package:signal_guilds/chat_style_page.dart';
import 'package:signal_guilds/commands.dart';
import 'package:signal_guilds/data_storage.dart';
import 'package:signal_guilds/discover.dart';
import 'package:signal_guilds/dms.dart';
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/emoji_use.dart';
import 'package:signal_guilds/events.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/gifs.dart';
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/inbox.dart';
import 'package:signal_guilds/invites.dart';
import 'package:signal_guilds/main.dart' show StartScreen;
import 'package:signal_guilds/messages.dart';
import 'package:signal_guilds/my_profile.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/new_group.dart';
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/notify_profiles.dart';
import 'package:signal_guilds/onboarding.dart';
import 'package:signal_guilds/overrides.dart';
import 'package:signal_guilds/people_sheet.dart';
import 'package:signal_guilds/people_picker.dart';
import 'package:signal_guilds/polls.dart';
import 'package:signal_guilds/privacy_page.dart';
import 'package:signal_guilds/profiles.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/reports.dart';
import 'package:signal_guilds/scheduled.dart';
import 'package:signal_guilds/screen_reader.dart';
import 'package:signal_guilds/search.dart';
import 'package:signal_guilds/server_sheet.dart';
import 'package:signal_guilds/share_contact.dart';
import 'package:signal_guilds/sticker_maker.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/stories/stories_screen.dart';
import 'package:signal_guilds/stories/story_viewer.dart';
import 'package:signal_guilds/switcher.dart';
import 'package:signal_guilds/templates.dart';
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart';
import 'package:signal_guilds/trays.dart';
import 'package:signal_guilds/webhooks.dart';

import 'core_demo.dart';
import 'screen_reader.dart';
import 'sending_words.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);

  /// What the app called.
  final asked = <String>[];

  @override
  Stream<Json> get changes => changesOut.stream;
  /// The last message of a thread hasn't come yet; then it's Ada's.
  bool? threadWaits;

  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    asked.add(method);
    try {
      final r = core.call(method, params);
      final waits = threadWaits;
      if (method != 'thread_messages' || waits == null) return r;
      final all = (r as List).cast<Json>();
      return [...all.take(all.length - 1), if (!waits) {...all.last, 'is_me': false}];
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

/// A dot.
final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

/// The app on core's demo, with a screen reader's tree kept.
class _App {
  _App(this.tester);
  final WidgetTester tester;
  final core = CoreDemo.start();
  late final guild = _Guild(core);
  late final store = GuildStore(guild, demo: true);
  late final _reading = tester.ensureSemantics();

  /// Screens and what's wrong with them.
  final found = <String>[];

  /// [navigates]: as the phone says it with TalkBack or VoiceOver on.
  /// [reader]: with what main.dart puts round the app for one.
  static Future<_App> open(WidgetTester tester, {bool navigates = false, bool reader = false}) async {
    final app = _App(tester);
    app._reading;
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    // The test font is wider than any phone's.
    tester.platformDispatcher.textScaleFactorTestValue = 0.5;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    if (navigates) {
      tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(accessibleNavigation: true);
      addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    }
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
    await app.store.init();
    await tester.pumpWidget(MaterialApp(
        theme: buildTheme(), builder: (_, child) => reader ? ReaderOn(child: child!) : child!, home: HomeScreen(store: app.store)));
    await app.settle();
    return app;
  }

  BuildContext get context => tester.element(find.byType(Trays, skipOffstage: false));
  TraysState get trays => tester.state<TraysState>(find.byType(Trays));

  Future<void> settle() async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
      await tester.pump(const Duration(milliseconds: 300));
    }
  }

  /// The chat read again from core.
  Future<void> again([String? group]) async {
    await store.openGroup(group ?? store.group!, server: store.serverId);
    await settle();
  }

  /// Linus's message (and ours after it) comes in: not there yet, then as
  /// the store reads them from core.
  Future<void> linusSays() async {
    final all = store.messages, linus = all.indexWhere((m) => '${m['body']}'.startsWith('me, unfortunately'));
    store.messages = all.sublist(0, linus);
    store.notifyListeners();
    await settle();
    guild.changesOut.add({'type': 'messages', 'group': store.group});
    await settle();
    expect(store.messages, hasLength(all.length));
  }

  void look(String what) => found.addAll([for (final w in wrong(tester)) '$what: $w']);

  /// Opens one screen, looks, and goes back to the chat.
  Future<void> screen(String what, FutureOr<void> Function() open, {Pattern? shows}) async {
    final before = heardLines(tester);
    final r = open();
    if (r is Future) unawaited(r.catchError((Object e) => found.add('$what didn\'t open: $e')));
    await settle();
    if (listEquals(before, heardLines(tester))) found.add('$what didn\'t open');
    if (shows != null) hear(tester, shows);
    look(what);
    Navigator.of(context).popUntil((r) => r.isFirst);
    await settle();
  }

  Future<void> close() async {
    _reading.dispose();
    await tester.pumpWidget(const SizedBox());
    store.notifier.stop();
    store.dispose();
    core.stop();
    await tester.pump(const Duration(minutes: 1));
    tester.takeException();
  }

  Json person(String name) => store.memberList.firstWhere((m) => m['name'] == name);
  Json channel(String name) => store.allChannels.firstWhere((c) => c['name'] == name);
}

/// What the phone is told about reading, besides the tree.
void _told(WidgetTester tester, void Function(Map m) on) {
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockDecodedMessageHandler<dynamic>(SystemChannels.accessibility, (m) async => on(m as Map));
  addTearDown(() => messenger.setMockDecodedMessageHandler<dynamic>(SystemChannels.accessibility, null));
}

void main() {
  testWidgets('a chat, as it’s read: every message in one piece, then the box', (tester) async {
    final app = await _App.open(tester);
    final clock = RegExp(r'\d+:\d\d( [AP]M)?');
    expect([for (final l in heardLines(tester)) l.replaceAll(clock, '10:24 PM')], [
      'Open navigation menu | button',
      'general / bridged with Discord / Anything goes. Be kind. | heading',
      'Threads | button',
      'Pinned Messages | button',
      'Search this server | button',
      'Members | button',
      startsWith('Welcome to #general! / '),
      'Ada, 10:24 PM, evening owls owl eyes emoji | long press | actions: Reply, React with ❤️, Reply Privately, Profile of Ada, About the owl eyes emoji',
      startsWith('Dee, from Discord, 10:24 PM, waving from the Discord side 👋'),
      startsWith('You, 10:24 PM, replying to Dee, “waving from the Discord side 👋 the bridge carries #general both ways”, welcome over, Dee 🦉 | long press | actions: Reply, React with ❤️, Go to the message replied to'),
      startsWith('Dee, from Discord, 10:24 PM, replying to You, “welcome over, Dee 🦉”, thanks!'),
      'Grace, 10:24 PM, who\'s up for the 2am build?, 1 reaction, 😂 | long press | actions: Reply, React with ❤️, View Reactions, Reply Privately, React with 😂, Profile of Grace',
      startsWith('Linus, 10:24 PM, me, unfortunately'),
      startsWith('You, 10:24 PM, replying to Grace, “who\'s up for the 2am build?”, ship it shipit emoji, 5 reactions, party parrot emoji 2, 👍,'),
      'Upload a File, Create a Poll or Send a Contact | button',
      'Emoji, GIFs and stickers | button',
      'Message #general | text field',
      'Record a voice message | button',
    ]);
    await app.close();
  });

  testWidgets('the rail and the channels, and the chat behind them not', (tester) async {
    final app = await _App.open(tester);
    app.trays.openDrawer();
    await app.settle();
    // (Whoever is in voice comes and goes.)
    final voice = RegExp(r'^(Ada|Grace|Linus)$');
    expect([for (final l in heardLines(tester)) if (!voice.hasMatch(l)) l], [
      'Home, 10 unread messages, from Linus and Grace | button',
      'Inbox | button',
      'Night Owls, unread | button | selected | long press | actions: Open the menu',
      'Add a server | button',
      'Discover | button',
      'Stories, 2 new | button',
      'Friend Map | button',
      'Night Owls | button',
      'Find or start a conversation | button',
      'Events | button',
      startsWith('Text Channels | heading'),
      startsWith('general, text channel, bridged with Discord | button | selected'),
      startsWith('memes, unread, text channel | button'),
      startsWith('night-shift, unread, text channel, private | button'),
      startsWith('Info | heading'),
      startsWith('announcements, announcement channel | button'),
      startsWith('Staff | heading'),
      startsWith('mod-chat, unread, text channel, private | button'),
      startsWith('Voice | heading'),
      startsWith('Lounge, voice channel | button'),
      startsWith('You / '),
      'Settings | button',
      'Back to the chat | button',
    ]);
    await press(tester, 'Back to the chat');
    await app.settle();
    hear(tester, 'Message #general');
    await app.close();
  });

  testWidgets('with a screen reader on, channels are moved by name and not dragged', (tester) async {
    final app = await _App.open(tester, navigates: true);
    app.trays.openDrawer();
    await app.settle();
    expect(find.byType(ReorderableListView), findsNothing);
    expect('${hear(tester, 'memes, ')}', 'memes, unread, text channel | button | long press | actions: Move Up, Move Down, Open the menu');
    List<String> order() => [for (final c in app.store.allChannels) c['name'] as String];
    expect(order().take(3), ['general', 'memes', 'night-shift']);
    await act(tester, 'memes, ', 'Move Down');
    await app.settle();
    expect(order().take(3), ['general', 'night-shift', 'memes']);
    await act(tester, 'memes, ', 'Open the menu');
    await app.settle();
    hear(tester, 'Edit Channel');
    app.look('the drawer');
    expect(app.found, isEmpty);
    await app.close();
  });

  // Android's word for a screen reader is on for anything that reads the
  // tree; a list that changed for it lost its rows while they were read.
  testWidgets('something else reading the tree changes nothing; TalkBack does', (tester) async {
    const channel = MethodChannel('signal_guilds/reader');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (c) async => false);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(accessibleNavigation: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    late bool reader;
    await tester.pumpWidget(MaterialApp(
      builder: (context, child) => ReaderOn(child: child!),
      home: Builder(builder: (context) {
        reader = MediaQuery.accessibleNavigationOf(context);
        return const SizedBox();
      }),
    ));
    await tester.pump();
    expect(reader, defaultTargetPlatform != TargetPlatform.android);
    await messenger.handlePlatformMessage(channel.name, channel.codec.encodeMethodCall(const MethodCall('on', true)), (_) {});
    await tester.pump();
    expect(reader, isTrue);
  }, variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS}));

  testWidgets('what others hold and swipe for is in a message’s actions', (tester) async {
    final app = await _App.open(tester);
    final store = app.store;
    Json grace() => store.messages.firstWhere((m) => '${m['body']}'.startsWith('who\'s up'));
    bool mine() => (grace()['reactions'] as List).any((r) => (r as Map)['me'] == true);
    await act(tester, 'Grace, ', 'React with 😂');
    await app.settle();
    await app.again();
    expect(mine(), isTrue);
    expect('${hear(tester, 'Grace, ')}', contains('2 reactions, 😂 2'), reason: 'and it says so');
    await act(tester, 'Grace, ', 'Take back 😂');
    await app.settle();
    await app.again();
    expect(mine(), isFalse);
    await act(tester, 'Grace, ', 'Reply');
    await app.settle();
    expect(store.replyTo?['sent_at'], grace()['sent_at']);
    await press(tester, 'Cancel the reply');
    await app.settle();
    expect(store.replyTo, isNull);
    // A tap is the menu, there being nothing else on it.
    await press(tester, 'Linus, ');
    await app.settle();
    hear(tester, 'Copy Text');
    Navigator.of(app.context).popUntil((r) => r.isFirst);
    await app.settle();
    await act(tester, 'Ada, ', 'Profile of Ada');
    await app.settle();
    hear(tester, 'View safety number');
    await app.close();
  });

  testWidgets('a new message is said as it comes, and only then', (tester) async {
    final app = await _App.open(tester);
    var now = DateTime.now();
    News.clock = () => now;
    addTearDown(() => News.clock = DateTime.now);
    List<String> live() => [
          for (final h in heard(tester))
            if (h.states.contains('live')) h.words
        ];
    expect(live(), isEmpty, reason: 'what was there when it opened isn\'t news');
    await app.linusSays();
    expect(live(), [allOf(startsWith('Linus, '), contains('me, unfortunately'))]);
    now = now.add(News.fresh);
    app.store.notifyListeners();
    await tester.pump();
    expect(live(), isEmpty);
    await app.close();
  });

  testWidgets('what comes into an open thread is said too', (tester) async {
    final app = await _App.open(tester);
    final ada = app.store.messages.firstWhere((m) => m['author_name'] == 'Ada');
    app.core.call('create_thread', {'group': app.store.group, 'author': ada['author'], 'sent_at': ada['sent_at'], 'name': 'Owl watching'});
    await app.again();
    final thread = app.store.messages.firstWhere((m) => m['thread'] != null)['thread'] as Json;
    app.core.call('send_in_thread', {'server': app.store.serverId, 'id': thread['id'], 'text': 'by the barn'});
    app.guild.threadWaits = true;
    unawaited(openThread(app.context, app.store, thread));
    await app.settle();
    List<Heard> live() => [
          for (final h in heard(tester))
            if (h.states.contains('live')) h
        ];
    expect(live(), isEmpty);
    app.guild.threadWaits = false;
    app.guild.changesOut.add({'type': 'messages', 'group': thread['group']});
    await app.settle();
    expect(live(), hasLength(1));
    expect(live().single.words, contains('by the barn'));
    await app.close();
  });

  // Android passes over live regions, so what the phone is told is what counts.
  testWidgets('on Android what turns up by itself is announced, once', (tester) async {
    const channel = MethodChannel('signal_guilds/reader');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (c) async => true);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final said = <String>[];
    _told(tester, (m) {
      if (m['type'] == 'announce') said.add((m['data'] as Map)['message'] as String);
    });
    final app = await _App.open(tester, navigates: true, reader: true);
    expect(said, isEmpty, reason: 'what was there is read by going to it');
    await app.linusSays();
    expect(said, [allOf(startsWith('Linus, '), contains('me, unfortunately'))]);
    said.clear();
    app.store.showNotice('Saved to your photos');
    await app.settle();
    expect(said, ['Saved to your photos']);
    await app.close();
  });

  testWidgets('sending puts the reader back on the message box', (tester) async {
    final app = await _App.open(tester, navigates: true);
    final to = <int>[];
    _told(tester, (m) {
      if (m['type'] == 'focus') to.add(m['nodeId'] as int);
    });
    await tester.enterText(find.byType(EditableText), 'hello owls');
    await app.settle();
    await press(tester, 'Send');
    await app.settle();
    expect(to, [tester.semantics.find(find.byType(EditableText)).id]);
    hear(tester, 'Record a voice message');
    await app.close();
  });

  test('news: others’ messages at the end, not ours, older ones or a flood', () {
    Json m(int at, {bool me = false}) => {'author': me ? 'me' : 'ada', 'sent_at': at, 'is_me': me};
    final t = DateTime(2026);
    final n = News()..look('a', [m(1), m(2)], now: t);
    expect(n.has(m(2), now: t), isFalse);
    n.look('a', [m(0), m(1), m(2), m(3, me: true), m(4)], now: t);
    expect([for (final i in [0, 1, 2, 3, 4]) if (n.has(m(i, me: i == 3), now: t)) i], [4]);
    n.look('a', [for (var i = 0; i <= 20; i++) m(i)], now: t);
    expect([for (var i = 0; i <= 20; i++) if (n.has(m(i), now: t)) i], [4, 20], reason: 'only the last of many');
    n.look('b', [m(30)], now: t);
    n.look('a', [m(31), m(20)], now: t);
    expect(n.has(m(31), now: t), isFalse, reason: 'come back to: read, not said');
  });

  testWidgets('spoilers are kept until they’re asked for', (tester) async {
    final app = await _App.open(tester);
    app.core.call('send_text', {'group': app.store.group, 'text': 'the owl did ||it in the library||'});
    await app.again();
    await app.settle();
    expect('${hear(tester, RegExp('You, .*the owl did'))}', allOf(contains('the owl did spoiler'), isNot(contains('library'))));
    await act(tester, RegExp('You, .*the owl did'), 'Show spoilers');
    expect('${hear(tester, RegExp('You, .*the owl did'))}', allOf(contains('in the library'), isNot(contains('Show spoilers'))));
    await app.close();
  });

  testWidgets('nothing on any screen is without a name, dead, or read twice', (tester) async {
    final app = await _App.open(tester);
    final store = app.store;
    BuildContext ctx() => app.context;
    final screen = app.screen;
    final ada = app.person('Ada')['aci'] as String, night = store.serverId!;
    final lounge = app.channel('Lounge')['group'] as String;

    app.look('the chat');
    await screen('the message menu', () => tester.longPress(find.byType(MessageTile).at(2)), shows: 'Copy Text');
    await screen('the emoji picker', () => showEmojiPicker(ctx(), store));
    await screen('who reacted', () {
      final m = store.messages.firstWhere((m) => ((m['reactions'] as List?) ?? const []).isNotEmpty);
      return showReactors(ctx(), store, m, (m['reactions'] as List).first as Json);
    });
    await screen('threads', () => showThreads(ctx(), store));
    await screen('pinned', () => showPinned(ctx(), store));
    await screen('search', () => Navigator.of(ctx()).push(MaterialPageRoute<void>(builder: (_) => SearchScreen(store: store, scope: store.serverId, scopeName: 'Night Owls', initial: 'owl'))));
    await screen('the switcher', () => showQuickSwitcher(ctx(), store));
    await screen('mentions', () => showInbox(ctx(), store), shows: '#general, Night Owls, replied to you, ');
    await screen('someone', () => openPerson(ctx(), store, ada));
    await screen('a member', () => showMemberSheet(ctx(), store, app.person('Ada')));
    await screen('my status', () => showMyStatus(ctx(), store));
    await screen('custom status', () => showCustomStatus(ctx(), store));
    await screen('the server menu', () => showServerMenu(ctx(), store));
    await screen('server settings', () => showServerSettings(ctx(), store));
    await screen('a server held', () => showServerActions(ctx(), store, store.servers.last));
    await screen('roles', () => showRoles(ctx(), store));
    await screen('a role', () => showRoleEditor(ctx(), store, role: (store.members?['roles'] as List).cast<Json>().first), shows: 'teal');
    await screen('bans', () => showBans(ctx(), store));
    await screen('emoji and stickers', () => showEmojiManager(ctx(), store));
    await screen('invite', () => showInvite(ctx(), store));
    await screen('transfer', () => showTransferOwnership(ctx(), store));
    await screen('a new server', () => showCreateServer(ctx(), store));
    await screen('a new channel', () => showCreateChannel(ctx(), store));
    await screen('a channel held', () => showChannelSheet(ctx(), store, app.channel('general')));
    await screen('a channel edited', () => showChannelEditor(ctx(), store, channel: app.channel('general')));
    await screen('a channel’s permissions', () => showChannelPermissions(ctx(), store, app.channel('general')));
    await screen('AutoMod', () => showAutomod(ctx(), store));
    await screen('the audit log', () => showAuditLog(ctx(), store));
    await screen('rules', () => showRulesEditor(ctx(), store));
    await screen('onboarding', () => showOnboardingSettings(ctx(), store));
    await screen('events', () => showEvents(ctx(), store));
    await screen('a new event', () => showEventForm(ctx(), store));
    await screen('webhooks', () => showWebhooks(ctx(), store));
    await screen('a template', () => showTemplate(ctx(), store));
    await screen('Discover', () => showDiscover(ctx(), store));
    await screen('discovery', () => showDiscoverySettings(ctx(), store));
    await screen('join a server', () => showJoinServer(ctx(), store));
    await screen('join requests', () => showJoinRequests(ctx(), store));
    await screen('a new poll', () => showCreatePoll(ctx(), store));
    await screen('share a contact', () => showShareContact(ctx(), store));
    await screen('commands', () => showSlashCommands(ctx(), store));
    await screen('a chat’s media', () => showChatMedia(ctx(), store, store.group!, 'general'));
    await screen('when to send', () => showScheduleTimes(ctx()));
    await screen('what waits to be sent', () {
      app.core.call('schedule', {'group': store.group, 'text': 'good morning', 'due': DateTime.now().add(const Duration(hours: 9)).millisecondsSinceEpoch});
      return showScheduled(ctx(), store);
    }, shows: RegExp('.*good morning', dotAll: true));
    await screen('reports', () => showReports(ctx(), store));
    await screen('a report', () => showReportMessage(ctx(), store, store.messages.firstWhere((m) => m['is_me'] != true)));
    await screen('my profile', () => showMyProfile(ctx(), store));
    await screen('appearance', () => showAppearanceSettings(ctx()));
    await screen('a chat’s color and wallpaper', () => showChatStyle(ctx(), store, 'chat:${store.group}'), shows: 'Sunset, yellow to red');
    await screen('a color of my own', () => Navigator.of(ctx()).push(MaterialPageRoute<void>(builder: (_) => ColorEditorPage(store: store, place: '', draft: {...app.core.call('color_draft', const {}) as Json, 'gradient': true}))), shows: 'blue to purple');
    await screen('blocked', () => showBlocked(ctx(), store));
    await screen('data and storage', () => showDataStorage(ctx(), store));
    await screen('manage storage', () => Navigator.of(ctx()).push(MaterialPageRoute<void>(builder: (_) => ManageStorageScreen(store: store))));
    await screen('notification profiles', () => showNotifyProfilesPage(ctx(), store));
    await screen('a profile to turn on', () => showNotifyProfiles(ctx(), store));
    await screen('stories', () => showStories(ctx(), store));
    await screen('GIF search', () => showGifSearchSettings(ctx(), store));
    await screen('background', () => showBackgroundSettings(ctx()));
    await screen('a backup', () => showCreateBackup(ctx(), store));
    await screen('about', () => showAbout(ctx()));
    await screen('quick reactions', () => showCustomizeReactions(ctx(), store));
    await screen('a new message', () => showNewMessage(ctx(), store));
    await screen('a new group', () => showNewGroup(ctx(), store));
    await screen('call links', () => showCallLinks(ctx(), store));
    await screen('stickers to make', () => showStickerMaker(ctx(), store));
    await screen('the friend map', () => showFriendMap(ctx(), store), shows: 'You and Ada, ');
    await screen('a voice channel', () => showVoiceChannel(ctx(), store, app.channel('Lounge')));

    app.trays.openEndDrawer();
    await app.settle();
    app.look('the members');
    hear(tester, 'Ada, Moderator');
    app.trays.closeEndDrawer();
    await app.settle();

    // Every other chat, the voice channel's too.
    for (final c in [...store.allChannels]) {
      await store.openGroup(c['group'] as String, server: night);
      await app.settle();
      app.look('#${c['name']}');
    }
    await screen('a voice call', () => joinGroupCall(ctx(), store, lounge, 'Lounge'), shows: 'Mute');
    app.look('a call’s bar');
    await store.calls.hangup();
    await store.selectServer('home');
    await app.settle();
    for (final c in [...store.allChannels]) {
      await store.openGroup(c['group'] as String);
      await app.settle();
      app.look('Home, ${c['name']}');
      await screen('Home, ${c['name']}, its menu', () => showChatMenu(ctx(), store, store.channel!));
    }
    app.trays.openDrawer();
    await app.settle();
    app.look('Home');
    app.trays.closeDrawer();
    await app.settle();
    await screen('disappearing messages', () => showDisappearing(ctx(), store));
    await screen('a safety number', () => showSafetyNumber(ctx(), store, ada, 'Ada'));
    await screen('a call', () => startDirectCall(ctx(), store, ada), shows: 'Mute');

    expect(app.found, isEmpty);
    await app.close();
  });

  testWidgets('a chat’s color is chosen by name, and one made by its sliders', (tester) async {
    final app = await _App.open(tester);
    final store = app.store;
    final place = 'chat:${store.group}';
    // Core tells the page of each change, as the phone's does.
    Future<void> changed() async {
      app.guild.changesOut.add(const {'type': 'chat_style'});
      await app.settle();
    }

    unawaited(showChatStyle(app.context, store, place));
    await app.settle();
    await press(tester, 'Sunset, yellow to red');
    await changed();
    expect(hear(tester, 'Sunset, ').states, contains('selected'));
    await tester.dragUntilVisible(find.text('Ember'), find.byType(ListView).last, const Offset(0, -80));
    expect(hear(tester, 'Ember, ').states, isNot(contains('selected')));
    await press(tester, 'Ember, orange to dark red');
    await changed();
    expect(hear(tester, 'Ember, ').states, contains('selected'));

    // One of our own: its hue by ten, said with what it looks like.
    await press(tester, 'New color');
    await app.settle();
    expect(hear(tester, RegExp('226, blue')).toString(), startsWith('226, blue, Hue | slider'));
    for (var i = 0; i < 3; i++) {
      await press(tester, RegExp(r'\d+, [a-z ]+, Hue'), action: SemanticsAction.decrease);
      await tester.pump();
    }
    hear(tester, '196, dark blue, Hue');
    expect(hear(tester, 'dark blue').kind, '', reason: 'the color it comes to');
    await press(tester, 'Save');
    await changed();

    // Held for its three buttons, which are its actions too.
    final own = hear(tester, 'Custom color, dark blue');
    expect(own.states, contains('selected'));
    expect(own.actions, ['Edit', 'Duplicate', 'Delete']);
    hear(tester, 'Edit, Custom color');
    await app.close();
  });

  testWidgets('files, polls, threads, posts and what a bot asks', (tester) async {
    final app = await _App.open(tester);
    final store = app.store, core = app.core;
    final general = store.group!;
    final dir = Directory.systemTemp.createTempSync('screen-reader');
    addTearDown(() => dir.deleteSync(recursive: true));
    final png = File('${dir.path}/owl.png')..writeAsBytesSync(_png);
    store.attachOffer = (PickedFile(path: png.path, name: 'owl.png', size: png.lengthSync(), mime: 'image/png'), false);
    store.notifyListeners();
    await app.settle();
    app.look('the box with a file');
    hear(tester, 'Remove Attachment');
    await press(tester, 'Remove Attachment');
    await app.settle();

    await press(tester, 'Emoji, GIFs and stickers');
    await app.settle();
    app.look('the emoji panel');
    for (final part in ['GIFs', 'Stickers']) {
      await press(tester, RegExp('^$part\$'));
      await app.settle();
      app.look('the panel’s $part');
    }
    Navigator.of(app.context).popUntil((r) => r.isFirst);
    await app.settle();

    core.call('send_poll', {'group': general, 'question': 'Tea?', 'options': ['yes', 'no']});
    await app.again();
    app.look('a poll');
    expect('${hear(tester, RegExp('You, .*Tea'))}', contains('poll'));
    await press(tester, RegExp('yes\n'));
    await app.settle();
    await app.again();
    expect(hear(tester, RegExp('yes\n')).states, contains('on'), reason: 'ours, said');

    final ada = store.messages.firstWhere((m) => m['author_name'] == 'Ada');
    core.call('create_thread', {'group': general, 'author': ada['author'], 'sent_at': ada['sent_at'], 'name': 'Owl watching'});
    await app.again();
    app.look('a message with a thread');
    final thread = store.messages.firstWhere((m) => m['thread'] != null)['thread'] as Json;
    await app.screen('a thread', () => openThread(app.context, store, thread), shows: 'Ada, ');
    await app.screen('the threads', () => showThreads(app.context, store), shows: 'Owl watching');

    for (final (kind, name) in [('forum', 'help'), ('media', 'photos')]) {
      core.call('create_channel', {'server': store.serverId, 'name': name, 'forum': true, if (kind == 'media') 'media': true, 'tags': ['Idea']});
      await store.selectServer(store.serverId!);
      final group = app.channel(name)['group'] as String;
      core.call(kind == 'forum' ? 'create_post' : 'create_media_post',
          {'group': group, 'title': 'A nest', 'body': 'where?', 'tags': ['Idea'], if (kind == 'media') 'path': png.path});
      await app.again(group);
      app.look('a $kind channel');
      hear(tester, RegExp('.*A nest', dotAll: true));
    }

    // What the demo has none of, one row each.
    await app.again(general);
    final me = store.me;
    var at = DateTime.now().millisecondsSinceEpoch;
    Json row(String who, String said, Json more) => {
          'group': general, 'author': who == 'You' ? me : 'ada', 'author_name': who, 'is_me': who == 'You', 'sent_at': at++,
          'body': said, 'reactions': const <Json>[], 'attachments': const <Json>[], 'grouped': false,
          'spans': [{'segment': {'t': 'text', 'text': said}}],
          'spoken': {'who': who, 'said': said}, ...more, //
        };
    Json file(String id, String type, String name, [String kind = 'file']) => {'id': id, 'content_type': type, 'file_name': name, 'size': 5000, 'kind': kind};
    Json state(String stage, {String? error}) => withWords({'stage': stage, 'done': 0, 'total': 5000, 'measured': true, 'can_cancel': true, if (error != null) 'error': error});
    for (final (what, rows) in [
      ('files', [
        row('Ada', 'photo', {'attachments': [file('a1', 'image/png', 'sky.png', 'picture')]}),
        row('Ada', 'video', {'attachments': [file('a2', 'video/mp4', 'owl.mp4', 'video')]}),
        row('Ada', 'voice message', {'attachments': [file('a3', 'audio/aac', 'voice.aac', 'voice')]}),
        row('Ada', 'plan.pdf', {'attachments': [file('a4', 'application/pdf', 'plan.pdf')]}),
      ]),
      ('a send', [
        row('You', 'hello', {'sending': state('failed', error: 'no connection')}),
        row('You', 'photo', {'sending': state('uploading'), 'attachments': [file('a5', 'image/png', 'sky.png', 'picture')]}),
      ]),
      ('a bot’s', [
        row('Ada', 'pick one', {
          'buttons': [
            {'id': 'a', 'label': 'Yes', 'style': 'success'},
            {'id': 'b', 'label': 'Which', 'options': [{'value': 'x', 'label': 'X'}, {'value': 'y', 'label': 'Y'}]},
          ],
        }),
        row('Ada', 'only you', {'ephemeral': true}),
        row('Ada', 'This message was deleted.', {'deleted': true}),
        row('Ada', 'hidden by AutoMod', {'flagged': true}),
      ]),
    ]) {
      store.messages = rows;
      store.notifyListeners();
      await app.settle();
      app.look(what);
    }
    hear(tester, 'Dismiss message');

    expect(app.found, isEmpty);
    await app.close();
  });

  testWidgets('a message not sent yet does what its strip does', (tester) async {
    final app = await _App.open(tester);
    final mine = app.store.messages.firstWhere((m) => m['is_me'] == true);
    Json state(String stage, {bool verify = false}) =>
        withWords({'stage': stage, 'done': 0, 'total': 5000, 'measured': true, 'can_cancel': stage == 'uploading', 'verify': verify});
    app.store.messages = [
      {...mine, 'sending': state('uploading'), 'spoken': {'who': 'You', 'said': 'the plan'}, 'attachments': [{'id': 'a1', 'content_type': 'application/pdf', 'file_name': 'plan.pdf', 'size': 5000, 'kind': 'file'}]},
    ];
    app.store.notifyListeners();
    await app.settle();
    List<String> actions() => hear(tester, RegExp('^You, .*the plan')).actions;
    expect(actions(), ['Cancel upload']);
    // A step of the upload changes its strip alone, and what can be done.
    void becomes(Json s) => app.guild.changesOut.add({'type': 'upload', 'group': mine['group'], 'sent_at': mine['sent_at'], 'sending': s});
    becomes(state('sending'));
    await app.settle();
    expect(actions(), isEmpty);
    becomes(state('failed', verify: true));
    await app.settle();
    expect(actions(), ['Verify', 'Retry', 'Delete']);
    app.guild.asked.clear();
    await act(tester, RegExp('^You, .*the plan'), 'Retry');
    await act(tester, RegExp('^You, .*the plan'), 'Delete');
    await app.settle();
    expect(app.guild.asked.where((m) => m.endsWith('_send')), ['retry_send', 'discard_send']);
    await app.close();
  });

  for (final on in [false, true]) {
    testWidgets('Developer Mode ${on ? 'on' : 'off'}: its ids are ${on ? 'an action' : 'nowhere'}', (tester) async {
      final app = await _App.open(tester);
      app.core.call('set_developer_mode', {'on': on});
      final ada = app.store.messages.firstWhere((m) => m['author_name'] == 'Ada');
      app.core.call('create_thread', {'group': app.store.group, 'author': ada['author'], 'sent_at': ada['sent_at'], 'name': 'Owl watching'});
      await app.again();
      final chip = hear(tester, 'Owl watching');
      expect(chip.actions, on ? ['Copy ID'] : isEmpty);
      expect(chip.can(SemanticsAction.longPress), on);
      if (on) {
        await act(tester, 'Owl watching', 'Copy ID');
        await app.settle();
        hear(tester, 'Copy Thread ID');
      }
      await app.close();
    });
  }

  testWidgets('a spot on the map is picked without holding it', (tester) async {
    final app = await _App.open(tester, navigates: true);
    unawaited(showFriendMap(app.context, app.store));
    await app.settle();
    final spot = Pure.mapWord('pick_middle');
    await press(tester, spot);
    await app.settle();
    hear(tester, 'On My Way Here');
    hear(tester, 'Name this place');
    await app.close();
  });

  testWidgets('not sent is said as it happens', (tester) async {
    final app = await _App.open(tester);
    app.store.messages = [
      {...app.store.messages.firstWhere((m) => m['is_me'] == true), 'sending': withWords({'stage': 'failed', 'done': 0, 'total': 0, 'measured': false, 'can_cancel': false, 'error': 'no connection'})},
    ];
    app.store.notifyListeners();
    await app.settle();
    expect([for (final h in heard(tester)) if (h.states.contains('live')) h.words], hasLength(1));
    await app.close();
  });

  testWidgets('a story, a picture full size, and someone calling', (tester) async {
    final app = await _App.open(tester, navigates: true);
    final store = app.store;
    final stories = (app.core.call('stories') as Map)['rows'] as List;
    await app.screen('a story', () => showStoryViewer(app.context, store, rows: stories.cast<Json>()), shows: 'Close');
    await app.screen(
        'a picture',
        () => Navigator.of(app.context).push(PageRouteBuilder<void>(
            opaque: false, pageBuilder: (_, __, ___) => MediaViewer(items: [for (final n in ['one.png', 'two.png']) ViewerItem(name: n, load: () async => _png)], initial: 0))),
        shows: 'Close');

    final ada = app.person('Ada')['aci'];
    void say(Json e) => app.guild.changesOut.add({'type': 'call', ...e});
    say({'event': 'phase', 'peer': ada, 'call': '7', 'phase': 'incoming', 'video': false});
    await app.settle();
    app.look('someone calling');
    hear(tester, 'Accept');
    hear(tester, 'Decline');
    say({'event': 'phase', 'peer': ada, 'call': '7', 'phase': 'ended', 'reason': 'RemoteHangup'});
    await app.settle();
    await tester.pump(const Duration(seconds: 6));
    expect(app.found, isEmpty);
    await app.close();
  });

  // Every InkWell and GestureDetector is drawn by hand and says nothing by
  // itself. Each has a Semantics or Said (screen_reader.dart) round it or
  // first inside it, is left out on purpose, or says in a `// Spoken:`
  // comment what speaks for it.
  test('every tap has its words', () {
    final tap = RegExp(r'\b(InkWell|GestureDetector|InkResponse|RawGestureDetector)\(');
    final presses = RegExp(r'\bon(Tap|TapUp|TapDown|DoubleTap|LongPress|LongPressStart)\b');
    final words = RegExp(r'\b(Exclude)?Semantics\(|excludeSemantics: true|\bSaid\(|\bMessageStop\(|excludeFromSemantics: true|// Spoken:');
    final silent = <String>[];
    var seen = 0;
    for (final f in Directory('lib').listSync(recursive: true).whereType<File>().where((f) => f.path.endsWith('.dart'))) {
      final s = f.readAsStringSync();
      for (final m in tap.allMatches(s)) {
        final line = s.substring(s.lastIndexOf('\n', m.start) + 1, m.start);
        if (line.trimLeft().startsWith('//')) continue;
        final all = callAt(s, m.start);
        if (!presses.hasMatch(all)) continue;
        seen++;
        final before = s.substring(0, m.start).split('\n');
        final near = before.sublist(before.length < 9 ? 0 : before.length - 9).join('\n');
        final head = all.length < 700 ? all : all.substring(0, 700);
        if (!words.hasMatch(near) && !words.hasMatch(head)) silent.add('${f.path}:${before.length} ${m[1]}');
      }
    }
    expect(seen, greaterThan(100), reason: 'the scan finds them');
    expect(silent, isEmpty);
  });

  testWidgets('people to tick are each one stop, with their tick', (tester) async {
    final reading = tester.ensureSemantics();
    final people = <Json>[
      {'aci': 'a', 'name': 'Ada', 'line': '+1 555 010 0101'},
      {'aci': 'g', 'name': 'Grace'},
    ];
    await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Material(
            child: PeoplePicker(
                hint: 'Search people',
                empty: '',
                find: (_) async => people,
                face: (_) => const SizedBox(width: 36),
                picked: const {'g'},
                onTap: (_) {}))));
    await tester.pump();
    expect(wrong(tester), isEmpty);
    expect(heardLines(tester).skip(1), ['Ada / +1 555 010 0101 | checkbox | off', 'Grace | checkbox | on']);
    reading.dispose();
  });

  testWidgets('the lock, the first screen and privacy', (tester) async {
    final reading = tester.ensureSemantics();
    final dir = Directory.systemTemp.createTempSync('screen-reader');
    File('${dir.path}/privacy.json').writeAsStringSync(jsonEncode({'on': true, 'after': 60, 'hide': true}));
    final lock = AppLock.instance;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(lock.channel, (c) async => null);
    lock.start(dir.path, fresh: true, sdk: 35);
    addTearDown(() {
      lock.start(null, fresh: true);
      dir.deleteSync(recursive: true);
    });
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: LockScreen(lock: lock)));
    expect(wrong(tester), isEmpty);
    hear(tester, RegExp(r'Unlock$'));
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: PrivacyPage(lock: lock)));
    expect(wrong(tester), isEmpty);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: const StartScreen()));
    await tester.pump(const Duration(seconds: 1));
    expect(wrong(tester), isEmpty);
    hear(tester, RegExp('Start with Signal'));
    reading.dispose();
  });
}
