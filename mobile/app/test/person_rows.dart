// member_actions as core answers it, for tests' fake cores: `rows` made
// from the flags (guild_core::person_menu::rows, whose own tests check it).
import 'package:signal_guilds/store.dart' show Json;

Json withRows(Json a, {bool inServer = true}) {
  final labels = (a['labels'] as Map?) ?? const {};
  final me = a['me'] == true;
  bool red(String ask) => (a[ask] as Map?)?['danger'] == true;
  final parts = [
    [
      (true, 'profile', 'Profile', false),
      (!me, 'message', 'Message', false),
      (a['introduce'] == true, 'introduce', 'Introduce to…', false),
      (((a['invite_to'] as List?) ?? const []).isNotEmpty, 'invite', 'Invite to Server', false),
    ],
    [
      (a['buzz'] == true, 'buzz', 'Buzz', false),
      (a['share_location'] != null, 'share_location', a['share_location'], false),
    ],
    [(inServer, 'apps', 'Apps', false)],
    [(a['nickname'] == true, 'nickname', labels['nickname'], false), (a['transfer'] == true, 'transfer', labels['transfer'], false)],
    [
      (a['untimeout'] == true, 'untimeout', labels['remove_timeout'], false),
      (a['timeout'] == true, 'timeout', labels['time_out'], true),
      (a['kick'] == true, 'kick', labels['kick'], red('kick_confirm')),
      (a['ban'] == true, 'ban', labels['ban'], red('ban_confirm')),
    ],
    [(inServer && !me, 'report', 'Report', true), (!me, 'block', a['blocked'] == true ? 'Unblock' : 'Block', a['blocked'] != true)],
  ];
  return {
    ...a,
    'rows': [
      for (final part in parts)
        for (final (i, r) in part.where((r) => r.$1).indexed) {'key': r.$2, 'label': r.$3 ?? r.$2, 'danger': r.$4, 'first': i == 0},
    ],
  };
}
