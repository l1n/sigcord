// A sending state as core's view of it carries it: with its words and
// figures (SendingView's label, percent and bytes_label, which
// crates/guild-core/tests/vectors/sending_view.json pins), so the strip's
// tests show what the phone draws from core's JSON. Sizes come from core
// itself, through the pure door.

import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show Json;

Json withWords(Json s) {
  final total = (s['total'] as num?)?.toInt() ?? 0;
  final done = ((s['done'] as num?)?.toInt() ?? 0).clamp(0, total > 0 ? total : 0);
  final percent = s['measured'] == true && total > 0 && s['stage'] == 'uploading' ? done * 100 ~/ total : null;
  final label = switch (s['stage']) {
    'failed' => s['posted'] == true ? "Couldn't make the thread" : "Couldn't send",
    'preparing' => 'Preparing…',
    _ => percent == null ? 'Sending…' : 'Sending… $percent%',
  };
  return {
    ...s,
    'label': label,
    if (percent != null) 'percent': percent,
    if (percent != null) 'bytes_label': '${Pure.sizeText(done)} of ${Pure.sizeText(total)}',
  };
}
