// Edge to edge on Android (docs/design/android-target-sdk.md): the app asks
// for it on Android only; screens stay off the navigation bar and cutout
// (bottom and sides, not the status bar, and not under the keyboard); the
// see-through bar gets buttons in the theme's contrast.
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderRepaintBoundary, debugDisableShadows;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer, ViewerItem, viewerRoute;
import 'package:signal_guilds/system_bars.dart';
import 'package:signal_guilds/trays.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  /// What Flutter sends the platform for the system UI.
  List<MethodCall> chrome(WidgetTester tester) {
    final calls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method.startsWith('SystemChrome.')) calls.add(c);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    return calls;
  }

  SystemUiOverlayStyle? bottomStyle(WidgetTester tester) {
    final view = tester.view;
    final size = view.physicalSize / view.devicePixelRatio;
    final layer = tester.binding.renderViews.first.debugLayer!;
    return layer.find<SystemUiOverlayStyle>(Offset(size.width / 2, size.height - 1));
  }

  Widget app(ThemeData theme) => MaterialApp(
        theme: theme,
        builder: (context, child) => SystemBars(child: child!),
        home: Scaffold(appBar: AppBar(title: const Text('general')), body: const SizedBox.expand(key: Key('body'))),
      );

  testWidgets('Android: the clock on a screen without an app bar has no veil behind it', variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    await tester.pumpWidget(MaterialApp(builder: (context, child) => SystemBars(child: child!), home: const Scaffold(body: SizedBox.expand())));
    final style = tester.binding.renderViews.first.debugLayer!.find<SystemUiOverlayStyle>(const Offset(10, 1))!;
    expect(style.statusBarColor, const Color(0x00000000));
  });

  testWidgets('Android: edge to edge, and nav bar buttons that contrast with the theme', variant: TargetPlatformVariant.only(TargetPlatform.android),
      (tester) async {
    final calls = chrome(tester);

    edgeToEdge();
    await tester.pump();
    expect(calls.where((c) => c.method == 'SystemChrome.setEnabledSystemUIMode').map((c) => c.arguments), ['SystemUiMode.edgeToEdge']);

    await tester.pumpWidget(app(ThemeData.dark(useMaterial3: true)));
    var style = bottomStyle(tester)!;
    expect(style.systemNavigationBarColor, const Color(0x00000000));
    expect(style.systemNavigationBarIconBrightness, Brightness.light);
    expect(style.systemNavigationBarContrastEnforced, isFalse);

    await tester.pumpWidget(app(ThemeData.light(useMaterial3: true)));
    await tester.pumpAndSettle(); // MaterialApp's theme animation
    style = bottomStyle(tester)!;
    expect(style.systemNavigationBarIconBrightness, Brightness.dark);
  });

  testWidgets('Android: screens end above the navigation bar and beside the cutout, and the keyboard takes over',
      variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    chrome(tester);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(400, 800);
    // Landscape-ish insets: a status bar, a cutout at the left, the bar
    // at the bottom.
    tester.view.padding = const FakeViewPadding(top: 24, left: 30, bottom: 48);
    tester.view.viewPadding = const FakeViewPadding(top: 24, left: 30, bottom: 48);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app(ThemeData.dark(useMaterial3: true)));
    final body = find.byKey(const Key('body'));
    var r = tester.getRect(body);
    expect(r.left, 30);
    expect(r.bottom, 800 - 48);
    // The status bar is the app bar's to pad, as always.
    expect(tester.getRect(find.byType(AppBar)).top, 0);
    expect(MediaQuery.paddingOf(tester.element(body)).bottom, 0);

    // The keyboard up: no bar to keep off, the Scaffold makes room.
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    tester.view.padding = const FakeViewPadding(top: 24, left: 30);
    await tester.pump();
    r = tester.getRect(body);
    expect(r.bottom, 800 - 300);
  });

  testWidgets('Android: a picture full screen is black to the edges, bars and all, while it is the screen showing',
      variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    chrome(tester);
    final light = ThemeData.light(useMaterial3: true);
    await tester.pumpWidget(app(light));
    // What's behind the lower bar, and the buttons on it, which go with the
    // clock.
    (Color, Brightness?) bar() {
      final under = find.descendant(of: find.byType(SystemBars), matching: find.byType(ColoredBox)).first;
      final now = SystemChrome.latestStyle!;
      expect(now.statusBarIconBrightness, now.systemNavigationBarIconBrightness);
      return (tester.widget<ColoredBox>(under).color, bottomStyle(tester)!.systemNavigationBarIconBrightness);
    }

    final plain = (light.scaffoldBackgroundColor, Brightness.dark), black = (Colors.black, Brightness.light);
    expect(bar(), plain);
    final nav = tester.state<NavigatorState>(find.byType(Navigator));
    final viewer = MediaViewer(items: [ViewerItem(name: 'owl.png', mime: 'image/png', load: () async => throw 'none')]);
    nav.push(viewerRoute(nav.context, viewer));
    await tester.pumpAndSettle();
    expect(bar(), black);
    // Something small over it leaves it showing; a whole screen doesn't.
    showModalBottomSheet<void>(context: nav.context, builder: (_) => const SizedBox(height: 100));
    await tester.pumpAndSettle();
    expect(bar(), black);
    nav.pop();
    await tester.pumpAndSettle();
    nav.push(MaterialPageRoute<void>(builder: (_) => const Scaffold()));
    await tester.pumpAndSettle();
    expect(bar(), plain);
    nav.pop();
    await tester.pumpAndSettle();
    expect(bar(), black);
    nav.pop();
    await tester.pumpAndSettle();
    expect(bar(), plain);
    // Taken down whole.
    nav.push(viewerRoute(nav.context, viewer));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(app(light));
    await tester.pumpAndSettle();
    expect(bar(), plain);
  });

  const foot = Key('foot');
  Widget trays() => MaterialApp(
        theme: ThemeData(drawerTheme: const DrawerThemeData(backgroundColor: Colors.teal), scaffoldBackgroundColor: Colors.amber),
        builder: (context, child) => SystemBars(child: child!),
        home: Trays(left: const SizedBox(), leftFoot: const SizedBox(key: foot), right: const SizedBox(), child: const Scaffold(body: SizedBox.expand())),
      );

  /// A phone with a bar at the bottom.
  void phone(WidgetTester tester, double bar) {
    chrome(tester);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(400, 800);
    tester.view.padding = FakeViewPadding(top: 24, bottom: bar);
    tester.view.viewPadding = FakeViewPadding(top: 24, bottom: bar);
    addTearDown(tester.view.reset);
  }

  testWidgets('Android: the open trays go on behind the bar, and the chat slides over them there',
      variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    phone(tester, 48);
    await tester.pumpWidget(trays());
    final at = tester.state<TraysState>(find.byType(Trays));
    // What's behind the bar: each colour, and where.
    final strip = find.descendant(of: find.byType(SystemBars), matching: find.byType(Stack)).first;
    Rect? over(Color c) {
      final hit = find.descendant(of: strip, matching: find.byWidgetPredicate((w) => (w is ColoredBox && w.color == c) || (w is DecoratedBox && w.decoration is BoxDecoration && (w.decoration as BoxDecoration).color == c)));
      final boxes = [for (final e in hit.evaluate()) tester.getRect(find.byWidget(e.widget))].where((r) => r.top == 800 - 48);
      return boxes.isEmpty ? null : boxes.single;
    }

    // (The tray has a place for it too, as high as the bar it's told of.)
    List<Rect> feet() => [for (final e in find.byKey(foot).evaluate()) tester.getRect(find.byElementPredicate((x) => x == e))].where((r) => r.height > 0).toList();
    const under = Rect.fromLTRB(0, 752, 344, 800);
    expect(feet(), isEmpty);
    expect(over(Colors.teal), isNull);
    at.openDrawer();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    final chat = tester.getRect(find.byKey(const ValueKey('tray-shut')));
    expect(chat.left, allOf(greaterThan(0), lessThan(344)), reason: 'on its way');
    expect(over(Colors.amber)!.left, chat.left);
    await tester.pumpAndSettle();
    expect(feet(), [under]);
    expect(over(Colors.amber)!.left, 344);
    // A whole screen over them, and back.
    final nav = tester.state<NavigatorState>(find.byType(Navigator));
    nav.push(MaterialPageRoute<void>(builder: (_) => const Scaffold()));
    await tester.pumpAndSettle();
    expect(feet(), isEmpty);
    nav.pop();
    await tester.pumpAndSettle();
    expect(feet(), [under]);
    at.closeDrawer();
    await tester.pumpAndSettle();
    expect(feet(), isEmpty);
    // The members': their panel's colour.
    at.openEndDrawer();
    await tester.pumpAndSettle();
    expect(over(Colors.teal), const Rect.fromLTRB(56, 752, 400, 800));
    expect(over(Colors.amber)!.left, 56 - 400);
  });

  testWidgets('Android: the open tray\'s chat has no shadow on its own strip', variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    phone(tester, 48);
    // Soft ones, as on a phone (tests draw them hard).
    debugDisableShadows = false;
    await tester.pumpWidget(RepaintBoundary(key: const Key('all'), child: trays()));
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await tester.pumpAndSettle();
    final all = tester.renderObject<RenderRepaintBoundary>(find.byKey(const Key('all')));
    final rgba = await tester.runAsync(() async => (await (await all.toImage()).toByteData())!);
    debugDisableShadows = true;
    Color at(int x, int y) {
      final i = (y * 400 + x) * 4;
      return Color.fromARGB(255, rgba!.getUint8(i), rgba.getUint8(i + 1), rgba.getUint8(i + 2));
    }

    expect(at(395, 740), at(395, 799), reason: 'the chat, and its strip');
    expect(at(395, 752), at(395, 799), reason: 'just under the chat');
    // It does fall on what's uncovered, there too.
    expect(at(343, 799), isNot(at(300, 799)));
  });

  testWidgets('iPhone: the channel list\'s foot is under its bar', variant: TargetPlatformVariant.only(TargetPlatform.iOS), (tester) async {
    phone(tester, 34);
    await tester.pumpWidget(trays());
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byKey(foot)), const Rect.fromLTRB(0, 766, 344, 800));
  });

  testWidgets('the clock can be read over an open tray too, whatever theme comes on under it',
      variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS}), (tester) async {
    phone(tester, 48);
    Future<void> show(ThemeData theme) async {
      await tester.pumpWidget(MaterialApp(
        theme: theme,
        themeAnimationDuration: Duration.zero,
        builder: (context, child) => SystemBars(child: child!),
        home: Trays(left: const SizedBox(), leftFoot: const SizedBox(), right: const SizedBox(), child: Scaffold(appBar: AppBar())),
      ));
      await tester.pumpAndSettle();
    }

    // Android is told what the clock is to look like, an iPhone what's behind it.
    Brightness? clock() {
      final s = SystemChrome.latestStyle!;
      if (defaultTargetPlatform == TargetPlatform.android) return s.statusBarIconBrightness;
      return switch (s.statusBarBrightness) { Brightness.light => Brightness.dark, Brightness.dark => Brightness.light, null => null };
    }

    final light = ThemeData.light(useMaterial3: true), dark = ThemeData.dark(useMaterial3: true);
    await show(light);
    expect(clock(), Brightness.dark, reason: 'the chat, light');
    final at = tester.state<TraysState>(find.byType(Trays));
    at.openDrawer();
    await tester.pumpAndSettle();
    expect(clock(), Brightness.dark, reason: 'the channels, light');
    await show(dark);
    expect(clock(), Brightness.light, reason: 'dark came on meanwhile');
    await show(light);
    expect(clock(), Brightness.dark, reason: 'and light again');
    at.closeDrawer();
    await tester.pumpAndSettle();
    expect(clock(), Brightness.dark, reason: 'the chat again');
    // A picture on black, with the chat and its app bar still under it.
    final nav = tester.state<NavigatorState>(find.byType(Navigator));
    nav.push(PageRouteBuilder<void>(opaque: false, pageBuilder: (_, __, ___) => const BehindBars(color: Colors.black, child: ColoredBox(color: Colors.black))));
    await tester.pumpAndSettle();
    expect(clock(), Brightness.light, reason: 'a picture');
    nav.pop();
    await tester.pumpAndSettle();
    expect(clock(), Brightness.dark, reason: 'and back');
    // One that covers all of it, with no app bar of its own (a story, a call).
    nav.push(MaterialPageRoute<void>(builder: (_) => const BehindBars(color: Colors.black, child: Scaffold(backgroundColor: Colors.black))));
    await tester.pumpAndSettle();
    expect(clock(), Brightness.light, reason: 'a story');
    // And one with neither, as App lock's is.
    nav.push(MaterialPageRoute<void>(builder: (_) => const Scaffold()));
    await tester.pumpAndSettle();
    expect(clock(), Brightness.dark, reason: 'a bare screen');
    nav.pop();
    await tester.pumpAndSettle();
    expect(clock(), Brightness.light, reason: 'the story again');
    nav.pop();
    await tester.pumpAndSettle();
    expect(clock(), Brightness.dark, reason: 'and back again');
  });

  testWidgets('elsewhere: nothing asked, nothing added', variant: TargetPlatformVariant.only(TargetPlatform.iOS), (tester) async {
    final calls = chrome(tester);

    edgeToEdge();
    await tester.pumpWidget(app(ThemeData.dark(useMaterial3: true)));
    expect(calls.where((c) => c.method == 'SystemChrome.setEnabledSystemUIMode'), isEmpty);
    expect(find.byWidgetPredicate((w) => w is AnnotatedRegion<SystemUiOverlayStyle> && w.value.systemNavigationBarColor != null), findsNothing);
  });
}
