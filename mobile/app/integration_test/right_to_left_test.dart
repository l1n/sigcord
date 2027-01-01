// Arabic and Hebrew, and both ways in one line, on a phone
// (docs/design/right-to-left.md): the same messages as in the computer's
// pictures (apps/desktop/src/shots/rtl.rs). Every sentence is made up.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/store.dart';

import 'itest.dart';

const said = [
  'صباح الخير، هل قرأتم عن المرصد القديم فوق التل؟ ما زالوا يفتحون القبة في أول يوم جمعة صافٍ من كل شهر، ويمكن للجميع الحضور قبل أن تُطفأ الأنوار. أحضروا معكم شيئًا دافئًا، فالجو بارد هناك (حوالي 5 درجات) 🦉',
  'היי <@ada>, **חשוב מאוד**: נפגשים בשעה `19:30` ליד הספרייה 🦉 וכל הפרטים כאן: https://example.org/owls?id=2 (שלושה עמודים). הסוף: ||הינשוף חוזר הביתה!||',
  'See https://example.org/notes אחרי הצהריים (2)',
  'the sign said שלום עולם (hello, world), and under it: 3 ינשופים!',
  'רשימה:\n- שמיכות (4)\n- תרמוס *גדול*\n- `let owls = 3;` בקובץ\n\nand one line in English (with brackets).',
  '> מי שמחכה, רואה!\nנכון, <@ada>? כן: 100%',
  'مرحبا <@ada>! **مهم جدًا**: الشفرة `owl_count(3)` في الملف، والرابط https://example.org/ar ثم ||النهاية السعيدة||.',
];

void main() {
  initBinding();

  testWidgets('what reads from the right starts there', (tester) async {
    final store = await openDemo(tester);
    final people = [for (final s in (store.members!['sections'] as List).cast<Json>()) ...(s['members'] as List).cast<Json>()];
    final ada = people.firstWhere((m) => m['name'] == 'Ada')['aci'] as String;
    await store.guild.call('set_nickname', {'server': store.serverId, 'nickname': 'נועה (ינשוף)'});
    await openChannel(tester, store, 'memes');
    final g = store.group;
    var first = 0;
    for (final s in said) {
      final at = await store.guild.call('send_text', {'group': g, 'text': s.replaceAll('<@ada>', '<@$ada>')}) as int;
      if (first == 0) first = at;
    }
    await openChannel(tester, store, 'memes', ready: () => store.messages.any((m) => '${m['body']}'.startsWith('مرحبا')));
    await store.guild.call('send_text', {
      'group': g,
      'text': 'שאלה טובה!',
      'reply_to': {'author': store.me, 'sent_at': first},
    });
    await store.guild.call('edit', {'group': g, 'sent_at': first, 'text': said.first});
    await store.guild.call('send_poll', {
      'group': g,
      'question': 'איזה יום מתאים לכולם לביקור במצפה הכוכבים הישן שעל הגבעה, לפני שמכבים את האורות (בערב)?',
      'options': ['יום שישי (19:30)', 'יום שבת, אחרי הצהריים'],
      'allow_multiple': false,
    });
    await openChannel(tester, store, 'memes', ready: () => store.messages.any((m) => m['poll'] != null));
    await pumpFor(tester, const Duration(seconds: 2));
    await shot(tester, 'rtl-end');
    final list = find.ancestor(of: find.byType(MessageTile).first, matching: find.byType(Scrollable)).first;
    await tester.drag(list, const Offset(0, 420));
    await shot(tester, 'rtl-middle');
    await tester.drag(list, const Offset(0, 420));
    await shot(tester, 'rtl-start');
  });
}
