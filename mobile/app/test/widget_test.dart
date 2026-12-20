// The native library isn't loaded under `flutter test`, so these cover the
// pure-Dart pieces; the FFI is tested in mobile/rust/guild-ffi.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/activities.dart' show ActivityCard, ActivityTray;
import 'package:signal_guilds/background.dart' show BackgroundSettings;
import 'package:signal_guilds/attachments.dart' show gifHeaderSize;
import 'package:signal_guilds/commands.dart' show CommandOptionsHint;
import 'package:signal_guilds/discover.dart' show AppCard;
import 'package:signal_guilds/gifs.dart' show gifAttachmentIndex;
import 'package:signal_guilds/home.dart' show channelIcon;
import 'package:signal_guilds/invites.dart' show inviteStatusLine;
import 'package:signal_guilds/main.dart';
import 'package:signal_guilds/calls.dart' show isCallChannel;
import 'package:signal_guilds/messages.dart' show CallLine;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/theme.dart';

void main() {
  test('contacts without a name: an initial, never a crash', () {
    expect(initialOf(''), '?');
    expect(initialOf(null), '?');
    expect(initialOf('  '), '?');
    expect(initialOf('ada'), 'A');
    expect(initialOf('👩‍🚀 Ada'), 'A', reason: 'letters first (core’s initials)');
    expect(initialOf('👩‍🚀'), '👩‍🚀');
  });

  test('avatar colours are stable', () {
    expect(avatarColor('abc'), avatarColor('abc'));
    expect(roleColor(0x2ECC71), const Color(0xFF2ECC71));
    expect(roleColor(null), isNull);
  });

  testWidgets('call lines: wording, colours, Join', (tester) async {
    var joined = 0;
    Future<void> show(Map<String, dynamic> call, {bool join = true}) =>
        tester.pumpWidget(MaterialApp(home: Scaffold(body: CallLine(call: call, sentAt: 0, onJoin: join ? () => joined++ : null))));
    Color? colorOf(String text) => tester.widget<RichText>(find.byType(RichText).first).text.style?.color;

    await show({'state': 'missed', 'video': false, 'group': false, 'outgoing': false, 'text': '📞 Missed voice call'});
    expect(find.text('Missed voice call', findRichText: true), findsOneWidget);
    expect(find.textContaining('📞', findRichText: true), findsNothing);
    expect(find.byIcon(Icons.phone_missed_rounded), findsOneWidget);
    expect(colorOf('Missed voice call'), Palette.danger);

    await show(
        {'state': 'ringing', 'video': true, 'group': false, 'outgoing': false, 'text': '📞 Incoming video call · answer on your phone'});
    expect(find.byIcon(Icons.videocam_rounded), findsOneWidget);
    expect(colorOf(''), Palette.blurple);
    expect(find.text('Join'), findsNothing, reason: 'only a started group call has Join');

    final started = {'state': 'started', 'video': false, 'group': true, 'outgoing': false, 'text': '📞 Ada started a group call'};
    await show(started);
    expect(find.textContaining('Ada started a group call', findRichText: true), findsOneWidget);
    expect(colorOf(''), Palette.muted);
    await tester.tap(find.text('Join'));
    expect(joined, 1);
    await show(started, join: false);
    expect(find.text('Join'), findsNothing, reason: 'nowhere to join from (a list of pins)');
  });

  test('GIFs, vanity names, tags and audit wording', () {
    Map<String, dynamic> msg(List<Map<String, dynamic>> a) => {'attachments': a};
    expect(
        gifAttachmentIndex(msg([
          {'content_type': 'image/png'},
          {'content_type': 'image/gif'}
        ])),
        1);
    expect(
        gifAttachmentIndex(msg([
          {'content_type': 'video/mp4', 'gif': true}
        ])),
        0);
    expect(
        gifAttachmentIndex(msg([
          {'content_type': 'video/mp4'}
        ])),
        isNull);
    expect(gifAttachmentIndex({}), isNull);

    // Join a server: core says link or name (anything not a link is a name).
    expect(Pure.joinInput('@nightowls.01'), {'kind': 'vanity', 'value': 'nightowls.01'});
    expect(Pure.joinInput('https://signal.group/#abc'), {'kind': 'link', 'value': 'https://signal.group/#abc'});

    expect(gifHeaderSize([0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 48, 0, 40, 0]), const Size(48, 40));
    expect(gifHeaderSize([0x89, 0x50, 0x4E, 0x47, 0, 0, 0, 0, 0, 0]), isNull);
    expect(Pure.listingTags(const [], ' #Late Night , Owls!'), ['late-night', 'owls']);
  });

  test('voice channels and stages: icons, unknown kinds', () {
    expect(channelIcon({'kind': 'voice'}), Icons.volume_up_rounded);
    expect(channelIcon({'kind': 'voice', 'locked': true}), Icons.volume_up_rounded);
    expect(channelIcon({'kind': 'stage'}), Icons.podcasts_rounded);
    expect(channelIcon({'kind': 'forum-of-the-future'}), Icons.tag, reason: 'a kind from a newer core is a plain channel');
    expect(channelIcon({'kind': 'forum-of-the-future', 'locked': true}), Icons.lock_rounded);
    expect([
      for (final k in ['voice', 'stage', 'text', null]) isCallChannel(k)
    ], [
      true,
      true,
      false,
      false
    ]);
  });

  testWidgets('command options: chips, choices and what is missing', (tester) async {
    final added = <String>[], picked = <String>[];
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: CommandOptionsHint(
          hint: const {
            'name': 'weather',
            'options': [
              {'name': 'city', 'kind': 'text', 'required': true, 'filled': true},
              {'name': 'units', 'kind': 'text', 'description': 'Degrees in', 'filled': false},
              {'name': 'days', 'kind': 'whole number', 'filled': false},
            ],
            'current': 'units',
            'typed': 'c',
            'choices': ['celsius'],
            'problem': 'units is one of: celsius, fahrenheit',
            'app': 'Ada',
          },
          onAdd: added.add,
          onChoice: picked.add,
        ),
      ),
    ));
    expect(find.text('/weather'), findsOneWidget);
    expect(find.text('city *'), findsOneWidget);
    expect(find.text('units is one of: celsius, fahrenheit'), findsOneWidget);
    expect(find.text('Goes to Ada privately. Its answer is posted here under your name.'), findsOneWidget);
    await tester.tap(find.text('days'));
    await tester.tap(find.text('celsius'));
    await tester.tap(find.text('city *'));
    expect(added, ['days']);
    expect(picked, ['celsius']);
  });

  test('ring notices, in words from core: who, and what kind of call', () {
    expect(Pure.ringWords(name: 'Ada'), {'title': 'Ada', 'body': 'Incoming voice call'});
    expect(Pure.ringWords(name: 'Ada', video: true)['body'], 'Incoming video call');
    expect(Pure.ringWords(from: 'Grace', place: 'Family'), {'title': 'Family', 'body': 'Grace is calling you'});
    expect(Pure.ringWords(from: 'Grace', place: 'Lounge', server: 'Night Owls')['title'], 'Lounge / Night Owls');
    expect(Pure.ringWords(from: 'Grace')['title'], 'Group call');
  });

  testWidgets('stay connected: the switch, and what Android still needs', (tester) async {
    Future<void> show(Map<String, dynamic> s) =>
        tester.pumpWidget(MaterialApp(home: Scaffold(body: BackgroundSettings(key: UniqueKey(), initial: s))));
    await show({'stay': false, 'battery_exempt': false, 'full_screen': false});
    expect(find.text('Stay connected'), findsOneWidget);
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isFalse);
    expect(find.text('Let it run in the background'), findsNothing, reason: 'only asked once it is on');
    await show({'stay': true, 'battery_exempt': false, 'full_screen': false});
    expect(find.text('Let it run in the background'), findsOneWidget);
    expect(find.text('Show calls on the lock screen'), findsOneWidget);
    await show({'stay': true, 'battery_exempt': true, 'full_screen': true});
    expect(find.text('Let it run in the background'), findsNothing);
    expect(find.text('Show calls on the lock screen'), findsNothing);
  });

  testWidgets('activities: the card joins its session, the tray starts one', (tester) async {
    final opened = <String>[];
    const url = 'https://example.com/sketch?instance=0123456789abcdef';
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ActivityCard(a: const {'name': 'Sketch Together', 'app': 'Ada', 'host': 'example.com', 'url': url}, onJoin: opened.add),
      ),
    ));
    expect(find.text('An activity by Ada · example.com'), findsOneWidget);
    await tester.tap(find.text('Join'));
    expect(opened, [url]);

    final started = <String>[];
    Future<void> tray(List<Map<String, dynamic>> offered, List<Map<String, dynamic>> running) => tester.pumpWidget(MaterialApp(
          home: Scaffold(
            body: ActivityTray(offered: offered, running: running, onStart: (a) => started.add(a['name'] as String), onJoin: opened.add),
          ),
        ));
    await tray(const [], const []);
    expect(find.textContaining('No activities here yet'), findsOneWidget);
    expect(find.text('IN THIS CHAT'), findsNothing);
    await tray(
      const [{'bot': 'ada', 'app': 'Ada', 'name': 'Sketch Together', 'url': 'https://example.com/sketch', 'host': 'example.com'}],
      const [{'app': 'Ada', 'name': 'Chess', 'url': 'https://chess.example/?instance=1', 'host': 'chess.example', 'by_name': 'Mo'}],
    );
    expect(find.text('Started by Mo · chess.example'), findsOneWidget);
    await tester.tap(find.text('Sketch Together'));
    expect(started, ['Sketch Together']);
    await tester.tap(find.text('Join'));
    expect(opened.last, 'https://chess.example/?instance=1');
  });

  testWidgets('app directory: an app, its commands and Add to', (tester) async {
    final adds = <String>[];
    Future<void> show(Set<String> asked) => tester.pumpWidget(MaterialApp(
          home: Scaffold(
            body: AppCard(
              app: const {
                'bot': 'ada',
                'name': 'Ada',
                'description': 'Tonight’s sky',
                'commands': ['weather', 'moon'],
                'directory': 'Night Owls',
                'channel': 'announcements',
                'installable': true,
                'added': ['Night Owls'],
                'addable': [
                  {'server': 'den', 'name': 'Owl Den'},
                  {'server': 'nest', 'name': 'Nest'},
                ],
              },
              asked: asked,
              onAdd: (t) => adds.add(t['server'] as String),
              onInstall: (on) => adds.add(on ? 'mine' : 'not mine'),
            ),
          ),
        ));
    await show({});
    expect(find.text('APP'), findsOneWidget);
    expect(find.text('/weather'), findsOneWidget);
    expect(find.text('In Night Owls · listed in Night Owls #announcements'), findsOneWidget);
    await tester.tap(find.text('Add to Owl Den'));
    expect(adds, ['den']);
    await show({'ada|den'});
    expect(find.text('Asked to join Owl Den'), findsOneWidget);
    await tester.tap(find.text('Asked to join Owl Den'));
    expect(adds, ['den'], reason: 'asked once');
    expect(find.text('Add to Nest'), findsOneWidget);
    await tester.tap(find.text('Add to My Apps'));
    expect(adds.last, 'mine');
  });

  test('invite codes: core’s status line, its time in our words', () {
    final later = DateTime.now().millisecondsSinceEpoch + 3600 * 1000;
    expect(inviteStatusLine({'line': '3 of 10 uses · Never expires', 'spent': false}), '3 of 10 uses · Never expires');
    expect(inviteStatusLine({'line': 'Used once · Expires', 'expires_at': later, 'spent': false}), startsWith('Used once · Expires '));
    expect(inviteStatusLine({'line': 'Used up', 'spent': true}), 'Used up');
    expect(inviteStatusLine(null), '');
  });

  testWidgets('start screen offers demo and linking', (tester) async {
    await tester.pumpWidget(const SignalGuildsApp());
    expect(find.text('Try the demo server'), findsOneWidget);
    expect(find.text('Link your Signal account'), findsOneWidget);
  });
}
