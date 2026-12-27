// Edge to edge on Android (docs/design/android-target-sdk.md): the app asks
// for it on Android only; screens stay off the navigation bar and cutout
// (bottom and sides, not the status bar, and not under the keyboard); the
// see-through bar gets buttons in the theme's contrast.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer, ViewerItem, viewerRoute;
import 'package:signal_guilds/system_bars.dart';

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
    // What's behind the lower bar, and the buttons on it.
    (Color, Brightness?) bar() {
      final under = find.descendant(of: find.byType(SystemBars), matching: find.byType(ColoredBox)).first;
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

  testWidgets('elsewhere: nothing asked, nothing added', variant: TargetPlatformVariant.only(TargetPlatform.iOS), (tester) async {
    final calls = chrome(tester);

    edgeToEdge();
    await tester.pumpWidget(app(ThemeData.dark(useMaterial3: true)));
    expect(calls.where((c) => c.method == 'SystemChrome.setEnabledSystemUIMode'), isEmpty);
    expect(find.byWidgetPredicate((w) => w is AnnotatedRegion<SystemUiOverlayStyle> && w.value.systemNavigationBarColor != null), findsNothing);
  });
}
