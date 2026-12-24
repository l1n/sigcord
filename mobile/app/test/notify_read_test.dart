// A notification's Reply reads its chat as its Mark read does: answered once
// the read is saved and told, as iOS may suspend the app as soon as the
// press is answered (lib/notify.dart). The app's own Mark as read doesn't
// wait for it.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;

class _Guild extends Fake implements Guild {
  final log = <String>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add('$method ${params['group']}');
    return method == 'start_text' ? 42 : null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) async {
    log.add('$method ${params['group']} apart');
    return 'sent';
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('a reply from a notification reads its chat once saved and told; the app’s own Mark as read doesn’t wait', () async {
    final g = _Guild();
    final store = GuildStore(g);
    await Future<void>.delayed(Duration.zero);
    g.log.clear(); // the store's own start
    expect(await store.replyIn('g1', 'on my way'), isNull);
    expect(g.log, ['start_text g1', 'send_outcome g1 apart', 'mark_read_reported g1']);
    g.log.clear();
    await store.markReadIn('g1');
    expect(g.log, ['mark_read g1']);
  });
}
