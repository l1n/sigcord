// The old sigcord bringing everything over (lib/bring_over.dart): what's
// asked first, the screen that covers it while the copy is made, every way
// it can go wrong, and its end, once the new one has restored
// (lib/move.dart's stopHere). The new one's side is in move_in_test.dart.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/bring_over.dart';
import 'package:signal_guilds/main.dart' show appNavigator;
import 'package:signal_guilds/move.dart';
import 'package:signal_guilds/move_in.dart' show MoveNative;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/updates.dart';

import 'updates_test.dart' show FakeNative;

const beside = {'old': true, 'moved': false, 'installed': true, 'pinned': true, 'takes': true, 'play': true, 'later': 0};

class _Out extends Fake implements MoveOut {
  final did = <String>[];
  bool goes = true, goesOn = true;
  Json? behind;
  Completer<void>? holdsCatchUp, holdsCopy;
  Object? copyFails;
  String problem = '';

  @override
  Future<bool> ask(BuildContext context) async {
    did.add('ask');
    return goes;
  }

  @override
  Future<Json?> catchUp() async {
    did.add('catch up');
    await holdsCatchUp?.future;
    return behind;
  }

  @override
  Future<bool> goOn(BuildContext context, Json ask) async {
    did.add('go on? ${ask['title']}');
    return goesOn;
  }

  @override
  Future<MoveCopy> copy() async {
    did.add('copy');
    await holdsCopy?.future;
    if (copyFails != null) throw copyFails!;
    return (path: '/m', key: 'KEY');
  }

  @override
  Future<String> handOver(MoveCopy c) async {
    did.add('hand over ${c.path} ${c.key}');
    return problem;
  }

  @override
  Future<void> openNew() async => did.add('open new');
  @override
  Future<void> drop() async => did.add('drop');
}

class _Native extends FakeNative {
  _Native() : super('/nowhere') {
    moveState_ = {...beside};
  }

  /// The new app: linked, and waiting for us.
  Json? says = {'linked': false, 'waiting': true, 'same': true};
  String? wanted;
  VoidCallback? refusedCb;

  @override
  Future<Json?> newState() async => says;
  @override
  Future<String?> moveWanted() async {
    final w = wanted;
    wanted = null;
    return w;
  }

  @override
  void onRefused(VoidCallback f) => refusedCb = f;
}

class _Guild extends Fake implements Guild {
  final calls = <String>[];

  /// What's still going out, asked each time.
  List<Json?> last = [];

  /// catch_up never answers: the screen stays as it is.
  bool holds = false;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(params['leaving'] == null ? method : '$method ${params['leaving']}');
    if (method == 'catch_up' && holds) return Completer<void>().future;
    if (params['leaving'] == 'moved' && last.isNotEmpty) return last.removeAt(0);
    return null;
  }

  @override
  Future<void> stop() async => calls.add('stop');
}

class _Store extends Fake implements GuildStore {
  _Store(this.updates);
  @override
  final UpdateWatcher updates;
  @override
  final _Guild guild = _Guild();
  @override
  bool get demo => false;
  @override
  String get me => 'ACI';
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  UpdateWatcher watcher(_Native n) {
    final w = UpdateWatcher(
        call: (m, [p = const {}]) async => null,
        callApart: (m, [p = const {}]) async => null,
        changes: const Stream.empty(),
        native: n,
        config: () async => UpdateConfig.off);
    addTearDown(w.dispose);
    return w;
  }

  Future<void> phone(WidgetTester tester, {double text = 1, Size size = const Size(393, 852)}) async {
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      navigatorKey: appNavigator,
      builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(text)), child: child!),
      home: const Scaffold(body: Text('chat')),
    ));
  }

  const working = 'Bringing everything over…', there = 'Carry on in the new sigcord', back = 'Go back to this copy';

  group('bringing it over', () {
    late _Out out;
    late _Native n;
    late UpdateWatcher w;
    Future<void> begin(WidgetTester tester, {double text = 1, Size size = const Size(393, 852)}) async {
      n = _Native();
      w = watcher(n);
      await phone(tester, text: text, size: size);
      await tester.runAsync(w.beside.start);
      unawaited(bringOver(appNavigator.currentContext!, out, w.beside));
      // Not pumpAndSettle: the spinner turns for good.
      for (var i = 0; i < 5; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }
    }

    setUp(() => out = _Out());

    testWidgets('caught up first, then the copy, then the new app; this one is covered all the while', (tester) async {
      out
        ..holdsCatchUp = Completer()
        ..holdsCopy = Completer();
      await begin(tester);
      expect(find.text(working), findsOneWidget);
      expect(find.text('Getting the last of your messages from Signal.'), findsOneWidget);
      expect(find.text('chat'), findsNothing);
      // The phone's back button doesn't uncover it.
      await tester.binding.handlePopRoute();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text(working), findsOneWidget);
      expect(out.did, ['ask', 'catch up']);
      out.holdsCatchUp!.complete();
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('Making a copy'), findsOneWidget);
      expect(out.did.last, 'copy');
      out.holdsCopy!.complete();
      await tester.pumpAndSettle();
      expect(out.did, ['ask', 'catch up', 'copy', 'hand over /m KEY']);
      expect(find.text(there), findsOneWidget);
      expect(find.textContaining('This one keeps receiving until that’s done'), findsOneWidget);
      await tester.tap(find.text('Open the new sigcord'));
      expect(out.did.last, 'open new');
    });

    testWidgets('scheduled or unsent messages stay here: not now, so nothing is covered or copied', (tester) async {
      out.goes = false;
      await begin(tester);
      expect(find.text('chat'), findsOneWidget);
      expect(out.did, ['ask']);
    });

    testWidgets('Signal can’t be reached: asked, and it goes on, or doesn’t', (tester) async {
      out
        ..behind = {'title': 'Signal can’t be reached'}
        ..goesOn = false;
      await begin(tester);
      await tester.pumpAndSettle();
      expect(out.did, ['ask', 'catch up', 'go on? Signal can’t be reached', 'drop']);
      expect(find.text('chat'), findsOneWidget);
      out
        ..did.clear()
        ..goesOn = true;
      unawaited(bringOver(appNavigator.currentContext!, out, w.beside));
      await tester.pumpAndSettle();
      expect(out.did, ['ask', 'catch up', 'go on? Signal can’t be reached', 'copy', 'hand over /m KEY']);
    });

    testWidgets('gone back from while the copy is made: it’s thrown away, not handed over', (tester) async {
      out.holdsCopy = Completer();
      await begin(tester);
      await tester.tap(find.text(back));
      await tester.pumpAndSettle();
      expect(find.text('chat'), findsOneWidget);
      out.holdsCopy!.complete();
      await tester.pumpAndSettle();
      expect(out.did, ['ask', 'catch up', 'copy', 'drop']);
    });

    testWidgets('it can’t be made, or not handed over: why, and Try again makes a new one', (tester) async {
      out.copyFails = 'No space left on device';
      await begin(tester);
      await tester.pumpAndSettle();
      expect(find.text('That didn’t work'), findsOneWidget);
      expect(find.text('No space left on device'), findsOneWidget);
      out
        ..copyFails = null
        ..problem = 'The new sigcord is linked to another Signal account.';
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text(out.problem), findsOneWidget);
      out.problem = '';
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text(there), findsOneWidget);
      expect(out.did.where((d) => d == 'copy').length, 3);
    });

    testWidgets('asked again, the new one having ended with its copy: it gets another; not while one is being made', (tester) async {
      out.holdsCopy = Completer();
      await begin(tester);
      Future<void> again() async {
        unawaited(bringOver(appNavigator.currentContext!, out, w.beside));
        for (var i = 0; i < 4; i++) {
          await tester.pump(const Duration(milliseconds: 200));
        }
      }

      await again();
      expect(out.did, ['ask', 'catch up', 'copy']);
      out.holdsCopy!.complete();
      await tester.pumpAndSettle();
      expect(find.text(there), findsOneWidget);
      out.did.clear();
      await again();
      await tester.pumpAndSettle();
      expect(out.did, ['catch up', 'copy', 'hand over /m KEY'], reason: 'what stays here was asked about already');
      expect(find.byType(BringingScreen, skipOffstage: false), findsOneWidget);
    });

    testWidgets('the new one had no room for it: said here', (tester) async {
      await begin(tester);
      await tester.pumpAndSettle();
      n.moveState_ = {...beside, 'refused': 'space', 'need': '332 MB'};
      n.refusedCb!();
      await tester.pumpAndSettle();
      expect(find.textContaining('it needs about 332 MB free'), findsOneWidget);
      expect(find.text('Try again'), findsOneWidget);
    });

    testWidgets('with very large text on a small phone it all fits, scrolled', (tester) async {
      await begin(tester, text: 3.1, size: const Size(320, 568));
      await tester.pumpAndSettle();
      expect(tester.takeException(), null);
      await tester.ensureVisible(find.text(back));
      await tester.pumpAndSettle();
      await tester.tap(find.text(back));
      await tester.pumpAndSettle();
      expect(find.text('chat'), findsOneWidget);
    });
  });

  group('the new app opens this one', () {
    /// Its intent's "show the move screen", once.
    void opened(WidgetTester tester) {
      var show = true;
      final m = tester.binding.defaultBinaryMessenger;
      m.setMockMethodCallHandler(MoveNative.ch, (c) async {
        if (c.method != 'show') return null;
        final s = show;
        show = false;
        return s;
      });
      addTearDown(() => m.setMockMethodCallHandler(MoveNative.ch, null));
    }

    Future<_Store> open(WidgetTester tester, _Native n) async {
      opened(tester);
      final store = _Store(watcher(n))..guild.holds = true;
      await phone(tester);
      watchForMove(store);
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }
      return store;
    }

    testWidgets('it has asked for everything, for this account: it’s brought, no more pressing', (tester) async {
      final store = await open(tester, _Native()..wanted = 'ACI');
      expect(find.text(working), findsOneWidget);
      expect(store.guild.calls, ['scheduled_leaving move', 'catch_up']);
    });

    testWidgets('it asked for another account, or some app opened us so: only the move screen', (tester) async {
      for (final wanted in ['ANOTHER', null]) {
        final store = await open(tester, _Native()..wanted = wanted);
        expect(find.byType(MoveScreen), findsOneWidget, reason: '$wanted');
        expect(find.text(working), findsNothing);
        expect(store.guild.calls, isEmpty);
        await tester.pumpWidget(const SizedBox());
      }
    });
  });

  testWidgets('the theme goes with the copy, and whether App lock is on', (tester) async {
    addTearDown(() {
      AppLock.instance.view = const {};
      Appearance.instance.load(null);
    });
    Appearance.instance
      ..load(null)
      ..choose('onyx');
    AppLock.instance.view = const {'on': true};
    final n = _Native();
    expect(await MoveOut(_Store(watcher(n))).handOver((path: '/m', key: 'KEY')), '');
    expect(n.asked.where((a) => a.startsWith('move open')), ['move open /m KEY ACI false onyx true']);
  });

  group('the end', () {
    testWidgets('what’s still going out goes first, then it stops', (tester) async {
      final n = _Native();
      final store = _Store(watcher(n));
      const one = {'title': '1 message is still going out', 'body': 'This copy stops once it’s sent.', 'action': 'Stop Anyway'};
      store.guild.last = [one, one];
      await phone(tester);
      unawaited(stopHere(store));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('1 message is still going out'), findsOneWidget);
      expect(find.text('sigcord moved'), findsNothing);
      expect(store.guild.calls, isNot(contains('stop')));
      await tester.pump(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(find.text('sigcord moved'), findsOneWidget);
      expect(store.guild.calls.where((c) => c == 'stop').length, 1);
      expect(n.asked, contains('move stop'), reason: 'its last notifications go too');
    });

    testWidgets('or the person stops it now', (tester) async {
      final store = _Store(watcher(_Native()));
      store.guild.last = List.filled(99, {'title': '2 messages are still going out', 'body': '', 'action': 'Stop Anyway'}, growable: true);
      await phone(tester);
      unawaited(stopHere(store));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.tap(find.text('Stop Anyway'));
      await tester.pump();
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.text('sigcord moved'), findsOneWidget);
      expect(store.guild.calls.last, 'stop');
    });
  });
}
