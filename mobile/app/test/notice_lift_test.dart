// Notices keep above the composer and Jump to present (notice_lift.dart): a
// SnackBar in a Scaffold under [NoticeLift] rests just above where the
// messages end ([NoticeClear.composerTop]), floats just above a bar under
// [NoticeClear] while the bar shows, follows both when what's under them
// grows, and goes back above the composer once the bar goes. With neither,
// it sits at the bottom as Flutter puts it. Where exactly is core's rule
// (present::notice_bottom), tested in guild-core and guild-ffi.
// [NoticeLift.over] does the same round a chat that trays push aside, and
// its notices don't go with it.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/notice_lift.dart';
import 'package:signal_guilds/trays.dart';

class _Chat extends StatefulWidget {
  const _Chat({super.key, this.composerTop = true});

  /// A line where the messages end, over the composer.
  final bool composerTop;

  @override
  State<_Chat> createState() => _ChatState();
}

class _ChatState extends State<_Chat> {
  bool bar = true;

  /// The composer's height.
  double composer = 60;

  void grow(double to) => setState(() => composer = to);
  void hideBar() => setState(() => bar = false);

  @override
  Widget build(BuildContext context) => NoticeLift(
        child: Scaffold(
          body: Column(children: [
            Expanded(
              child: Stack(children: [
                const Positioned.fill(child: ColoredBox(color: Colors.black)),
                if (bar) Positioned(left: 12, right: 12, bottom: 8, child: NoticeClear(child: const SizedBox(key: ValueKey('bar'), height: 36))),
              ]),
            ),
            if (widget.composerTop) const NoticeClear.composerTop(),
            SizedBox(height: composer),
          ]),
        ),
      );
}

Finder get noticeBox => find.descendant(of: find.byType(SnackBar), matching: find.byType(Material)).first;

void main() {
  testWidgets('a notice floats just above Jump to present, and back down once it goes', (tester) async {
    final chat = GlobalKey<_ChatState>();
    await tester.pumpWidget(MaterialApp(home: _Chat(key: chat)));
    final screen = tester.getRect(find.byType(Scaffold));
    ScaffoldMessenger.of(chat.currentContext!).showSnackBar(const SnackBar(content: Text('Saved to Downloads'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    var bar = tester.getRect(find.byKey(const ValueKey('bar')));
    expect(tester.getRect(noticeBox).bottom, closeTo(bar.top - 8, 0.5), reason: '8 px above the bar');

    // The composer grows: the bar moves up without being built again, and
    // the notice follows.
    chat.currentState!.grow(120);
    await tester.pumpAndSettle();
    bar = tester.getRect(find.byKey(const ValueKey('bar')));
    expect(bar.bottom, closeTo(screen.bottom - 120 - 8, 0.5));
    expect(tester.getRect(noticeBox).bottom, closeTo(bar.top - 8, 0.5), reason: 'still just above it');

    // The bar goes: the notice rests just above the composer, as the
    // desktop's toasts do.
    chat.currentState!.hideBar();
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('bar')), findsNothing);
    expect(tester.getRect(noticeBox).bottom, closeTo(screen.bottom - 120 - 8, 0.5));
  });

  testWidgets('with no bar a notice rests just above the composer, and follows it as it grows', (tester) async {
    final chat = GlobalKey<_ChatState>();
    await tester.pumpWidget(MaterialApp(home: _Chat(key: chat)));
    chat.currentState!.hideBar();
    await tester.pumpAndSettle();
    final screen = tester.getRect(find.byType(Scaffold));
    ScaffoldMessenger.of(chat.currentContext!).showSnackBar(const SnackBar(content: Text('Group link copied.'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    expect(tester.getRect(noticeBox).bottom, closeTo(screen.bottom - 60 - 8, 0.5), reason: '8 px above the composer, not over it');

    chat.currentState!.grow(140);
    await tester.pumpAndSettle();
    expect(tester.getRect(noticeBox).bottom, closeTo(screen.bottom - 140 - 8, 0.5), reason: 'still just above it');
  });

  testWidgets('with no composer and no bar a notice sits at the bottom, as Flutter puts it', (tester) async {
    final chat = GlobalKey<_ChatState>();
    await tester.pumpWidget(MaterialApp(home: _Chat(key: chat, composerTop: false)));
    chat.currentState!.hideBar();
    await tester.pumpAndSettle();
    final screen = tester.getRect(find.byType(Scaffold));
    ScaffoldMessenger.of(chat.currentContext!).showSnackBar(const SnackBar(content: Text('Saved to Downloads'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    expect(tester.getRect(noticeBox).bottom, closeTo(screen.bottom, 0.5));
  });

  // The Scaffold sets a floating SnackBar above the system's bottom inset
  // (Android's gesture bar, iOS's home indicator), and above the keyboard
  // when it's up: the lift counts from there, so it's still 8 px.
  testWidgets('just above the bar over a gesture bar, and with the keyboard up', (tester) async {
    final dpr = tester.view.devicePixelRatio;
    tester.view.padding = FakeViewPadding(bottom: 24 * dpr);
    tester.view.viewPadding = FakeViewPadding(bottom: 24 * dpr);
    addTearDown(tester.view.reset);
    final chat = GlobalKey<_ChatState>();
    await tester.pumpWidget(MaterialApp(home: _Chat(key: chat)));
    ScaffoldMessenger.of(chat.currentContext!).showSnackBar(const SnackBar(content: Text('Saved to Downloads'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    final bar = tester.getRect(find.byKey(const ValueKey('bar')));
    expect(tester.getRect(noticeBox).bottom, closeTo(bar.top - 8, 0.5), reason: 'over a gesture bar');

    tester.view.viewInsets = FakeViewPadding(bottom: 300 * dpr);
    await tester.pumpAndSettle();
    final moved = tester.getRect(find.byKey(const ValueKey('bar')));
    expect(moved.top, lessThan(bar.top - 200), reason: 'the keyboard pushed the bar up');
    expect(tester.getRect(noticeBox).bottom, closeTo(moved.top - 8, 0.5), reason: 'with the keyboard up');
  });

  /// Home, as far as its notices go: trays round a chat with a composer.
  Widget home(GlobalKey<TraysState> trays, {bool composer = true, VoidCallback? themed}) => MaterialApp(
        home: NoticeLift.over(
          child: Trays(
            key: trays,
            left: const ColoredBox(color: Colors.black),
            child: Scaffold(
              body: Column(children: [
                Expanded(
                  child: Builder(builder: (context) {
                    Theme.of(context);
                    themed?.call();
                    return const SizedBox.expand();
                  }),
                ),
                if (composer) const NoticeClear.composerTop(),
                const SafeArea(top: false, child: SizedBox(key: ValueKey('composer'), height: 60, width: double.infinity)),
              ]),
            ),
          ),
        ),
      );

  testWidgets('over trays: across the screen, where it is in the chat, whatever is out', (tester) async {
    final read = tester.ensureSemantics();
    final trays = GlobalKey<TraysState>();
    await tester.pumpWidget(home(trays));
    await tester.pumpAndSettle();
    final screen = tester.getRect(find.byType(Trays));
    ScaffoldMessenger.of(trays.currentContext!).showSnackBar(const SnackBar(content: Text('AutoMod saved.'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    final shut = tester.getRect(noticeBox);
    expect((shut.left, shut.right), (12, screen.right - 12));
    expect(shut.bottom, closeTo(tester.getRect(find.byKey(const ValueKey('composer'))).top - 8, 0.5));

    trays.currentState!.openDrawer();
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byKey(const ValueKey('composer'))).left, greaterThan(300), reason: 'the chat is aside');
    expect(find.byType(SnackBar), findsOneWidget);
    expect(tester.getRect(noticeBox), shut);
    expect(find.bySemanticsLabel('AutoMod saved.'), findsOneWidget, reason: 'the chat isn’t read while it’s aside');
    read.dispose();
  });

  testWidgets('over trays: the keyboard moves the notice, and the chat as it would without', (tester) async {
    final dpr = tester.view.devicePixelRatio;
    addTearDown(tester.view.reset);
    void insets({required double keyboard}) {
      tester.view.viewPadding = FakeViewPadding(bottom: 24 * dpr);
      // As the system says it: nothing of its bar shows under the keyboard.
      tester.view.padding = FakeViewPadding(bottom: keyboard > 0 ? 0 : 24 * dpr);
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard * dpr);
    }

    insets(keyboard: 0);
    final trays = GlobalKey<TraysState>();
    var drawn = 0;
    await tester.pumpWidget(home(trays, themed: () => drawn++));
    ScaffoldMessenger.of(trays.currentContext!).showSnackBar(const SnackBar(content: Text('AutoMod saved.'), duration: Duration(minutes: 1)));
    await tester.pumpAndSettle();
    final screen = tester.getRect(find.byType(Trays));
    var box = tester.getRect(find.byKey(const ValueKey('composer')));
    expect(box.bottom, screen.bottom - 24);
    expect(tester.getRect(noticeBox).bottom, closeTo(box.top - 8, 0.5), reason: 'over a gesture bar');

    drawn = 0;
    for (final keyboard in [100.0, 200.0, 300.0]) {
      insets(keyboard: keyboard);
      await tester.pumpAndSettle();
    }
    box = tester.getRect(find.byKey(const ValueKey('composer')));
    expect(box.bottom, screen.bottom - 300, reason: 'right on the keyboard, the gesture bar’s room gone');
    expect(tester.getRect(noticeBox).bottom, closeTo(box.top - 8, 0.5), reason: 'with the keyboard up');
    expect(drawn, 0, reason: 'all that has a theme isn’t built again for each step of it');

    await tester.pumpWidget(home(trays, composer: false));
    await tester.pumpAndSettle();
    expect(tester.getRect(noticeBox).bottom, closeTo(screen.bottom - 300, 0.5), reason: 'no composer: not under the keyboard');
  });
}
