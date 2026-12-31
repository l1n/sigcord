// On the device, on the demo (./dev itest; see itest.dart): the system's
// clock can be read wherever it is (system_bars.dart): over the chat, over
// the open channel list as a light theme comes on, beside a wallpaper, and on
// a picture. The pictures are the check that the system does as it's told.

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer, ViewerItem, viewerRoute;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('the clock can be read on every screen', (tester) async {
    final store = await openDemo(tester);
    final chat = {'place': 'chat:${store.channel!['group']}'};
    Future<void> wallpaper(Map<String, dynamic> paper) async {
      await store.guild.call('set_wallpaper', {...chat, 'paper': paper});
      await pumpUntil(tester, () => Palette.onPaper == (paper['kind'] != 'none'), 'the wallpaper ${paper['kind']}');
    }

    addTearDown(() async {
      Appearance.instance.choose(defaultPalette.id);
      await store.guild.call('set_wallpaper', {...chat, 'paper': {'kind': 'none'}});
    });
    // An iPhone is told what's behind the clock, Android how it looks.
    bool darkClock() {
      final s = SystemChrome.latestStyle!;
      return defaultTargetPlatform == TargetPlatform.android ? s.statusBarIconBrightness == Brightness.dark : s.statusBarBrightness == Brightness.light;
    }

    Future<void> shows(String name, {required bool dark}) async {
      await shot(tester, 'clock-$name');
      expect(darkClock(), dark, reason: name);
    }

    Appearance.instance.choose('light');
    await shows('chat-light', dark: true);
    Appearance.instance.choose(defaultPalette.id);
    await shows('chat', dark: false);
    final trays = tester.state<TraysState>(find.byType(Trays));
    trays.openDrawer();
    await shows('channels', dark: false);
    Appearance.instance.choose('light');
    await shows('channels-light', dark: true);
    await wallpaper({'kind': 'preset', 'id': 'sunset'});
    await shows('wallpaper-light', dark: true);
    Appearance.instance.choose(defaultPalette.id);
    await shows('wallpaper', dark: false);
    await wallpaper({'kind': 'none'});
    Appearance.instance.choose('light');
    trays.closeDrawer();

    final nav = Navigator.of(tester.element(find.byType(Trays)));
    final picture = (await rootBundle.load('assets/brand/home.png')).buffer.asUint8List();
    nav.push(viewerRoute(nav.context, MediaViewer(items: [ViewerItem(name: 'home.png', mime: 'image/png', load: () async => picture)])));
    await shows('picture-light', dark: false);
    nav.pop();
    await shows('back-light', dark: true);
  });
}
