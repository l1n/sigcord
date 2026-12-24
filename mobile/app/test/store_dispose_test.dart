// The account closes (GuildStore.dispose) while a refresh is waiting on
// core: its timer had fired, so dispose couldn't cancel it, and it told a
// disposed store's listeners ("A GuildStore was used after being
// disposed"). ring_notice_test hit it whenever its steps took over 120 ms.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;

class _Guild extends Fake implements Guild {
  /// Holds `servers` until completed (core slow to answer).
  final gate = Completer<void>();
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'servers') {
      await gate.future;
      return <dynamic>[];
    }
    return null;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('a refresh still on its way when the account closes tells no one', () async {
    final g = _Guild();
    final store = GuildStore(g);
    g.changesOut.add({'type': 'servers'});
    // Its timer fires; the refresh waits on core.
    await Future<void>.delayed(const Duration(milliseconds: 300));
    store.dispose();
    g.gate.complete();
    await Future<void>.delayed(const Duration(milliseconds: 50));
  });
}
