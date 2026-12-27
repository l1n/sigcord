// A file or voice message sent while "Replying to …" shows quotes that
// message, as the desktop's does (store.dart sendAttachment, sendVoice), and
// the reply bar closes once core has it. A
// caption and an edit go to core as typed: core makes them as it makes a
// message (guild-core client/prepare_text.rs), so both apps send the same.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];

  /// Core's answer to a voice message, while it's thinking.
  Completer<int>? voice;
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    if (method == 'send_voice') return voice!.future;
    return switch (method) { 'messages' => <dynamic>[], 'send_attachment' => 1, _ => null };
  }

  Map<String, dynamic>? last(String method) => calls.where((c) => c.$1 == method).lastOrNull?.$2;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const general = {'group': 'g1', 'name': 'general', 'kind': 'text'};
  final photo = PickedFile(path: '/tmp/owl.png', name: 'owl.png', size: 3, mime: 'image/png');

  test('a file sent while replying quotes the message, and the reply closes', () async {
    final g = _Guild();
    final store = GuildStore(g);
    await store.selectChannel(general);
    store.replyTo = {'author': 'a0000000-0000-4000-8000-000000000001', 'sent_at': 42, 'body': 'photos?'};
    await store.sendAttachment(photo, '  here :fire: ');
    final sent = g.last('send_attachment')!;
    expect(sent['reply_to'], {'author': 'a0000000-0000-4000-8000-000000000001', 'sent_at': 42});
    expect(sent['caption'], '  here :fire: ', reason: 'as typed: core trims and expands it');
    expect(store.replyTo, isNull);

    // With no reply showing, none goes.
    await store.sendAttachment(photo, '');
    expect(g.last('send_attachment')!.containsKey('reply_to'), isFalse);
  });

  test('a voice message does too: the reply closes once core has it, and stays if it’s refused', () async {
    final g = _Guild();
    final store = GuildStore(g);
    await store.selectChannel(general);
    final reply = {'author': 'a0000000-0000-4000-8000-000000000001', 'sent_at': 42, 'body': 'how was it?'};
    store.replyTo = reply;
    g.voice = Completer();
    var going = store.sendVoice('/tmp/voice-message.m4a');
    expect(g.last('send_voice'), {
      'group': 'g1',
      'path': '/tmp/voice-message.m4a',
      'reply_to': {'author': 'a0000000-0000-4000-8000-000000000001', 'sent_at': 42},
    });
    await pumpEventQueue();
    expect(store.replyTo, same(reply), reason: 'core hasn’t said');
    g.voice!.completeError(NativeError('slowmode', code: 'slowmode', wait: 5, text: 'Slowmode is on.'));
    expect(await going, isFalse);
    expect(store.replyTo, same(reply));

    g.voice = Completer();
    going = store.sendVoice('/tmp/voice-message.m4a');
    g.voice!.complete(1);
    expect(await going, isTrue);
    expect(store.replyTo, isNull);

    // With no reply showing, none goes.
    await store.sendVoice('/tmp/voice-message.m4a');
    expect(g.last('send_voice')!.containsKey('reply_to'), isFalse);
  });

  test('an edit goes as typed; an emptied or unchanged one does not go', () async {
    final g = _Guild();
    final store = GuildStore(g);
    await store.selectChannel(general);
    const msg = {'group': 'g1', 'sent_at': 7, 'source': 'on it', 'body': 'on it'};
    await store.editMessage(msg, '   ');
    await store.editMessage(msg, 'on it  ');
    expect(g.last('edit'), isNull);
    await store.editMessage(msg, 'done :white_check_mark:  ');
    expect(g.last('edit'), {'group': 'g1', 'sent_at': 7, 'text': 'done :white_check_mark:  '});
  });
}
