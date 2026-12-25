// On the device, on the demo (./dev itest; see itest.dart): a text that
// fails stays, faded, as Couldn't send with Retry and Delete, and the next
// one still goes (sending.dart; DESIGN.md, Sending files); the emoji
// picker's search, asked of core, with server emoji first (emoji.dart); a
// plain Signal group's settings (plain_group.dart; DESIGN.md, Plain Signal
// groups); and groups in common on a profile, at the start of a 1:1 chat
// and in its details (in_common.dart; DESIGN.md, Groups in common); the
// quick switcher finding a server (switcher.dart). A server's emoji is
// Twemoji in both, as on the rail. The demo's sends fail through
// guild-ffi's demo_send_trouble, as a dropped connection would.

import 'dart:async';

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/copied.dart' show appConfirmsCopy;
import 'package:signal_guilds/emoji.dart' show EmojiText;
import 'package:signal_guilds/expressions.dart' show ExpressionPanel;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/messages.dart' show MessageTile, PackImage;
import 'package:signal_guilds/plain_group.dart' show AddPeopleScreen, GroupSettingsScreen;
import 'package:signal_guilds/profiles.dart' show showProfile;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/switcher.dart' show showQuickSwitcher;

import 'itest.dart';

Finder tileOf(Json m) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == m['sent_at'] && w.msg['author'] == m['author']);

/// The chat's composer field.
Finder get composer => find.descendant(of: find.byKey(const ValueKey('composer-box')), matching: find.byType(TextField)).last;

Future<void> typeAndSend(WidgetTester tester, String words) async {
  await tapStill(tester, composer);
  await pumpFor(tester, const Duration(milliseconds: 600));
  await tester.enterText(composer, words);
  await pumpFor(tester, const Duration(milliseconds: 300));
  await tapStill(tester, find.byTooltip('Send'));
  await pumpFor(tester, const Duration(milliseconds: 300));
}

Json? ours(GuildStore store, String body) => store.messages.where((m) => m['is_me'] == true && m['body'] == body).lastOrNull;

String? stage(Json? m) => (m?['sending'] as Map?)?['stage'] as String?;

/// Asks core until [ok] holds of its answer (pumping meanwhile).
Future<dynamic> askUntil(WidgetTester tester, Future<dynamic> Function() ask, bool Function(dynamic) ok, String what) async {
  final end = DateTime.now().add(const Duration(seconds: 30));
  while (true) {
    final r = await ask();
    if (ok(r)) return r;
    if (DateTime.now().isAfter(end)) throw TestFailure('timed out waiting for $what: $r');
    await pumpFor(tester, const Duration(milliseconds: 300));
  }
}

void main() {
  initBinding();

  testWidgets('a failed text stays to retry or delete, and the next one goes', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    // The next text fails, the one after goes.
    await store.guild.call('demo_send_trouble', {
      'plan': [
        [0, true],
        [0, false],
      ]
    });
    await typeAndSend(tester, 'lost in the night');
    await pumpUntil(tester, () => stage(ours(store, 'lost in the night')) == 'failed', 'the first text to fail');
    final failed = ours(store, 'lost in the night')!;
    final at = failed['sent_at'];
    final s = (failed['sending'] as Map).cast<String, dynamic>();
    final tile = tileOf(failed);
    await showsUp(tester, find.descendant(of: tile, matching: find.text(s['label'] as String)));
    expect(s['label'], "Couldn't send");
    expect((s['error'] as String?) ?? '', isNotEmpty, reason: 'with its reason');
    expect(find.descendant(of: tile, matching: find.byKey(const ValueKey('send-retry'))), findsOneWidget);
    expect(find.descendant(of: tile, matching: find.byKey(const ValueKey('send-delete'))), findsOneWidget);
    await shot(tester, 'retry-failed');

    // The next goes though the first failed.
    await typeAndSend(tester, 'but this one made it');
    await pumpUntil(
        tester, () => ours(store, 'but this one made it')?['sending'] == null && ours(store, 'but this one made it') != null, 'the second text sent');
    expect(stage(ours(store, 'lost in the night')), 'failed', reason: 'the failed one stays');

    // Retry: sent, under the same timestamp.
    await tapStill(tester, find.descendant(of: tileOf(failed), matching: find.byKey(const ValueKey('send-retry'))));
    await pumpUntil(tester, () => ours(store, 'lost in the night')?['sending'] == null, 'sent on Retry');
    expect(ours(store, 'lost in the night')!['sent_at'], at, reason: 'the same timestamp, so it arrives once');
    expect(store.messages.where((m) => m['is_me'] == true && m['body'] == 'lost in the night'), hasLength(1));
    await shot(tester, 'retry-sent');

    // Another fails; Delete takes it away.
    await store.guild.call('demo_send_trouble', {
      'plan': [
        [0, true]
      ]
    });
    await typeAndSend(tester, 'never mind');
    await pumpUntil(tester, () => stage(ours(store, 'never mind')) == 'failed', 'the third text to fail');
    await tapStill(tester, find.descendant(of: tileOf(ours(store, 'never mind')!), matching: find.byKey(const ValueKey('send-delete'))));
    await pumpUntil(tester, () => ours(store, 'never mind') == null, 'the failed text deleted');
    expect(find.text('never mind'), findsNothing);
  });

  testWidgets('the emoji picker’s search: server emoji first, then the rest', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    await tapStill(tester, find.byKey(const ValueKey('expressions')));
    final sheet = find.byType(ExpressionPanel);
    await showsUp(tester, sheet);
    await tapStill(tester, find.byKey(const ValueKey('expression-emoji')));
    await tapStill(tester, find.byKey(const ValueKey('expression-search')));
    final search = find.descendant(of: sheet, matching: find.byType(TextField));
    await showsUp(tester, search);
    Future<List> ask(String q) async => await store.guild.call('emoji.search', {'query': q, 'server': store.serverId, 'limit': 400}) as List;
    Finder cells() => find.descendant(of: find.descendant(of: sheet, matching: find.byKey(const ValueKey('section-scroll'))), matching: find.byType(InkWell));

    // "owl": the server's :owl_eyes: before the standard 🦉, as core ranks.
    final want = await ask('owl');
    expect((want.first as Map)['t'], 'custom');
    expect(want.any((e) => (e as Map)['emoji'] == '🦉'), isTrue);
    await tester.enterText(search, 'owl');
    await showsUp(tester, find.descendant(of: sheet, matching: find.text('Results')));
    await showsUp(tester, find.descendant(of: sheet, matching: find.byTooltip(':owl:')));
    expect(find.descendant(of: cells().first, matching: find.byType(PackImage)), findsOneWidget, reason: 'a server emoji first');
    await shot(tester, 'emoji-search-owl');

    // Colons, case and underscores don't matter.
    await tester.enterText(search, ':OWL eyes:');
    await pumpUntil(tester, () => find.descendant(of: sheet, matching: find.byTooltip(':owl:')).evaluate().isEmpty, 'the results for :OWL eyes:');
    expect(((await ask(':OWL eyes:')).first as Map)['name'], 'owl_eyes');
    expect(find.descendant(of: cells().first, matching: find.byType(PackImage)), findsOneWidget);

    // Nothing: said so.
    await tester.enterText(search, 'qqzzxx');
    await showsUp(tester, find.descendant(of: sheet, matching: find.text('No emoji match that search.')));
    await shot(tester, 'emoji-search-none');

    // A pick goes into the box.
    await tester.enterText(search, 'owl');
    final owl = find.descendant(of: sheet, matching: find.byTooltip(':owl:'));
    await tapStill(tester, owl);
    await pumpUntil(tester, () => (tester.widget<TextField>(composer).controller?.text ?? '').contains('🦉'), '🦉 in the box');
    await shot(tester, 'emoji-search-picked');
    tester.widget<TextField>(composer).controller?.clear();
  });

  testWidgets('a plain Signal group’s settings', (tester) async {
    final store = await openDemo(tester);
    await store.selectServer('home');
    await pumpFor(tester, const Duration(milliseconds: 600));
    final family = store.allChannels.firstWhere((c) => c['name'] == 'Family');
    final g = family['group'] as String;
    // The demo makes us its admin a moment after it starts.
    await askUntil(tester, () => store.guild.call('plain_group', {'group': g}), (v) => (v as Map)['powers']['admin'] == true, 'us an admin of Family');
    await store.selectChannel(family);
    await pumpFor(tester, const Duration(milliseconds: 600));

    // The chat's menu: Invite people, Group settings.
    final title = find.descendant(of: find.byType(AppBar), matching: find.text('Family'));
    await tapStill(tester, title);
    await showsUp(tester, find.byKey(const ValueKey('group-settings')));
    expect(find.byKey(const ValueKey('group-invite')), findsOneWidget);
    await shot(tester, 'group-menu');
    await tapStill(tester, find.byKey(const ValueKey('group-settings')));
    await showsUp(tester, find.byType(GroupSettingsScreen));
    await showsUp(tester, find.byKey(const ValueKey('group-edit')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await shot(tester, 'group-settings');
    final list = find.descendant(of: find.byKey(const ValueKey('group-settings-list')), matching: find.byType(Scrollable)).first;
    Future<void> show(Finder f) async {
      await tester.scrollUntilVisible(f, 120, scrollable: list);
      await pumpFor(tester, const Duration(milliseconds: 300));
    }

    Future<Map> view() async => await store.guild.call('plain_group', {'group': g}) as Map;

    // Details: a description.
    await tapStill(tester, find.byKey(const ValueKey('group-edit')));
    await showsUp(tester, find.byKey(const ValueKey('group-description')));
    await tester.enterText(find.byKey(const ValueKey('group-description')), 'sunday dinners at six');
    await tapStill(tester, find.byKey(const ValueKey('group-save')));
    // The dialog's field still says it while the dialog closes: wait for
    // core, then the screen's own line.
    await goesAway(tester, find.byKey(const ValueKey('group-description')));
    await askUntil(tester, view, (v) => (v as Map)['description'] == 'sunday dinners at six', 'the description saved');
    await showsUp(tester, find.text('sunday dinners at six'));

    // Add people: Ada, found by search.
    final ada = (await store.contacts()).firstWhere((c) => c['name'] == 'Ada')['aci'] as String;
    await show(find.byKey(const ValueKey('group-add-people')));
    await tapStill(tester, find.byKey(const ValueKey('group-add-people')));
    await showsUp(tester, find.byType(AddPeopleScreen));
    await tester.enterText(find.byKey(const ValueKey('add-people-search')), 'Ad');
    await showsUp(tester, find.byKey(ValueKey('add-$ada')));
    await shot(tester, 'group-add-people');
    await tapStill(tester, find.byKey(ValueKey('add-$ada')));
    await askUntil(tester, view, (v) => ((v as Map)['members'] as List).any((m) => (m as Map)['aci'] == ada), 'Ada in Family');
    // Her row says so, in place of its Add button.
    await showsUp(tester, find.descendant(of: find.byKey(ValueKey('candidate-$ada')), matching: find.text('Added')));
    Navigator.of(tester.element(find.byType(AddPeopleScreen))).pop();
    await goesAway(tester, find.byType(AddPeopleScreen));

    // Ada made an admin, from her row's sheet.
    final adaRow = find.byKey(ValueKey('person-$ada'));
    await show(adaRow);
    await tapStill(tester, adaRow);
    await showsUp(tester, find.byKey(const ValueKey('member-make-admin')));
    expect(find.byKey(const ValueKey('member-remove')), findsOneWidget);
    await shot(tester, 'group-person');
    await tapStill(tester, find.byKey(const ValueKey('member-make-admin')));
    await askUntil(tester, view, (v) => ((v as Map)['members'] as List).any((m) => (m as Map)['aci'] == ada && m['admin'] == true), 'Ada an admin');
    await showsUp(tester, find.descendant(of: adaRow, matching: find.textContaining('Admin')));

    // Removing her asks first; Cancel keeps her.
    await tapStill(tester, adaRow);
    await showsUp(tester, find.byKey(const ValueKey('member-remove')));
    // The sheet slides up: tap it once it's still.
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tapStill(tester, find.byKey(const ValueKey('member-remove')));
    await showsUp(tester, find.byKey(const ValueKey('confirm-action')));
    await shot(tester, 'group-remove-asks');
    await tapStill(tester, find.text('Cancel'));
    await goesAway(tester, find.byKey(const ValueKey('confirm-action')));
    expect(((await view())['members'] as List).any((m) => (m as Map)['aci'] == ada), isTrue);

    // The group link: on, Approve new members, Copy; Reset asks first.
    await show(find.byKey(const ValueKey('group-link-on')));
    await tapStill(tester, find.byKey(const ValueKey('group-link-on')));
    await showsUp(tester, find.byKey(const ValueKey('group-link-copy')));
    final url = ((await view())['link'] as Map)['url'] as String;
    expect(url, isNotEmpty);
    await show(find.byKey(const ValueKey('group-link-approval')));
    await tapStill(tester, find.byKey(const ValueKey('group-link-approval')));
    await askUntil(tester, view, (v) => ((v as Map)['link'] as Map)['approval'] == true, 'Approve new members on');
    await show(find.byKey(const ValueKey('group-link-copy')));
    await tapStill(tester, find.byKey(const ValueKey('group-link-copy')));
    // One confirmation: ours where nothing else says it (iOS, Android 12L
    // and earlier), Android 13 and later's own over the app otherwise
    // (copied.dart); the shot shows whichever.
    if (defaultTargetPlatform == TargetPlatform.android) {
      // The level MainActivity gives as the app starts; Android 13 is 33.
      final api = await const MethodChannel('signal_guilds/files').invokeMethod<int>('sdkInt');
      expect(appConfirmsCopy(), api! < 33, reason: 'Android API $api');
    }
    if (appConfirmsCopy()) {
      await showsUp(tester, find.text('Group link copied.'));
    } else {
      await pumpFor(tester, const Duration(milliseconds: 800));
      expect(find.text('Group link copied.'), findsNothing, reason: 'Android says it itself');
    }
    await shot(tester, 'group-link');
    await tapStill(tester, find.byKey(const ValueKey('group-link-reset')));
    await showsUp(tester, find.byKey(const ValueKey('confirm-action')));
    await tapStill(tester, find.text('Cancel'));
    await goesAway(tester, find.byKey(const ValueKey('confirm-action')));
    expect(((await view())['link'] as Map)['url'], url, reason: 'Cancel kept the link');

    // Who may add people: All members.
    final perm = find.byKey(const ValueKey('perm-row-add_members'));
    await show(perm);
    await tapStill(tester, perm);
    await showsUp(tester, find.byKey(const ValueKey('perm-members')));
    await shot(tester, 'group-permission');
    await tapStill(tester, find.byKey(const ValueKey('perm-members')));
    await askUntil(tester, view, (v) => (((v as Map)['permissions'] as List).first as Map)['label'] == 'All members', 'add_members: All members');
    await showsUp(tester, find.descendant(of: perm, matching: find.text('All members')));

    // Leave asks first; Cancel stays.
    final leave = find.byKey(const ValueKey('group-leave'));
    await show(leave);
    await tapStill(tester, leave);
    await showsUp(tester, find.byKey(const ValueKey('confirm-action')));
    await shot(tester, 'group-leave-asks');
    await tapStill(tester, find.text('Cancel'));
    await goesAway(tester, find.byKey(const ValueKey('confirm-action')));
    expect(find.byType(GroupSettingsScreen), findsOneWidget);
    expect(((await view())['members'] as List).any((m) => (m as Map)['me'] == true), isTrue);
  });

  testWidgets('groups in common: a profile, a 1:1 chat’s start and its details', (tester) async {
    final store = await openDemo(tester);
    final owls = store.servers.firstWhere((s) => s['name'] == 'Night Owls')['id'] as String;
    await store.selectServer(owls);
    await openChannel(tester, store, 'general');
    final ada = store.memberList.firstWhere((m) => m['name'] == 'Ada')['aci'] as String;
    final want = await store.guild.call('groups_in_common', {'member': ada}) as Map;
    final servers = (want['servers'] as List).cast<Map>(), groups = (want['groups'] as List).cast<Map>();
    expect(servers.map((s) => s['name']), contains('Night Owls'));
    expect(groups.map((g) => g['name']), contains('Book Club'));
    final book = groups.firstWhere((x) => x['name'] == 'Book Club')['group'] as String;

    // Her profile: the summary; a tap lists them; Book Club opens.
    showProfile(tester.element(find.byType(HomeScreen)), store, ada);
    final view = find.byKey(ValueKey('in-common-$ada'));
    await showsUp(tester, view);
    await showsUp(tester, find.descendant(of: view, matching: find.text(want['summary'] as String)));
    await tapStill(tester, find.descendant(of: view, matching: find.byKey(const ValueKey('in-common-row'))));
    for (final s in servers) {
      await showsUp(tester, find.byKey(ValueKey('in-common-server-${s['id']}')));
    }
    expect(find.descendant(of: find.byKey(ValueKey('in-common-server-$owls')), matching: find.byWidgetPredicate((w) => w is EmojiText && w.text == '🦉')),
        findsOneWidget,
        reason: 'its 🦉 as Twemoji');
    await showsUp(tester, find.byKey(ValueKey('in-common-group-$book')));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'in-common-profile');
    await tapStill(tester, find.byKey(ValueKey('in-common-group-$book')));
    await goesAway(tester, view);
    await pumpUntil(tester, () => store.group == book, 'Book Club open');
    await shot(tester, 'in-common-opened');

    // Her 1:1 chat starts with Signal's "Member of …".
    await store.openDm(ada);
    await pumpUntil(tester, () => store.channel?['peer'] == ada, 'Ada’s chat');
    final memberOf = want['member_of'] as String;
    expect(memberOf, startsWith('Member of'));
    final start = find.byKey(ValueKey('in-common-$ada'));
    await reveal(tester, find.text(memberOf));
    await showsUp(tester, find.descendant(of: start, matching: find.text(memberOf)));
    await shot(tester, 'in-common-dm-start');
    await tapStill(tester, find.descendant(of: start, matching: find.byKey(const ValueKey('in-common-row'))));
    await tapStill(tester, find.byKey(ValueKey('in-common-server-$owls')));
    // Its first channel we share, opened as a jump (Back is set once it's open).
    await pumpUntil(tester, () => store.serverId == owls && store.backTo != null, 'Night Owls open from the chat’s start');
    // Back: Ada's chat again.
    expect(await store.jumpBack(), isTrue);
    await pumpUntil(tester, () => store.channel?['peer'] == ada, 'back in Ada’s chat');

    // Its details (the header's menu): the list under core's heading.
    final title = find.descendant(of: find.byType(AppBar), matching: find.text('Ada'));
    await tapStill(tester, title);
    final list = find.byKey(ValueKey('in-common-$ada'));
    await showsUp(tester, find.descendant(of: list, matching: find.text((want['summary'] as String).toUpperCase())));
    await showsUp(tester, find.descendant(of: list, matching: find.byKey(ValueKey('in-common-group-$book'))));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'in-common-dm-details');
  });

  testWidgets('the quick switcher: a server by name, with its emoji, opens', (tester) async {
    final store = await openDemo(tester);
    final owls = store.servers.firstWhere((s) => s['name'] == 'Night Owls')['id'] as String;
    await store.selectServer('home');
    await pumpUntil(tester, () => store.serverId == 'home', 'Home');
    unawaited(showQuickSwitcher(tester.element(find.byType(HomeScreen)), store));
    final box = find.byKey(const ValueKey('switcher-box'));
    await showsUp(tester, box);
    await tester.enterText(box, 'night owls');
    final hit = find.byKey(ValueKey('switch:server:$owls'));
    await showsUp(tester, hit);
    expect(find.descendant(of: hit, matching: find.byWidgetPredicate((w) => w is EmojiText && w.text == '🦉')), findsOneWidget, reason: 'its 🦉 as Twemoji');
    await shot(tester, 'switcher-server');
    await tapStill(tester, hit);
    await goesAway(tester, box);
    await pumpUntil(tester, () => store.serverId == owls && store.group != null, 'Night Owls open');
  });
}
