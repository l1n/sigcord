// An error from core shows core's words wherever a screen shows '$e' (an
// activity's start, a report, a bot's form), as the computer's do
// (ClientError::user_text); the raw message where core has none.
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show NativeError;

void main() {
  test('a refusal reads in core’s words, anything else as it came', () {
    final timedOut = NativeError('you\'re timed out in this server', code: 'timed_out', until: 1, text: 'You’re timed out until 9:00.');
    expect('$timedOut', 'You’re timed out until 9:00.');
    expect(timedOut.message, 'you\'re timed out in this server', reason: 'still there for what reads it');
    expect('${NativeError('unknown server')}', 'unknown server');
  });
}
