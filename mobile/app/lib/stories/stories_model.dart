// Stories (see DESIGN.md, Stories): the list as guild-core works it out
// (its `stories`: ours, everyone else's rows in Signal's order, the hidden
// ones, the unviewed count) and the calls that change it. One per store,
// made on first use, so the rail button, the list and the viewer share it;
// it asks again whenever `{"type":"stories"}` comes on the change stream.
// The store itself doesn't know about stories (it is a merge hotspot).

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../pure.dart';
import '../store.dart';

class StoriesModel extends ChangeNotifier {
  StoriesModel(this.store) {
    _sub = store.guild.changes.where((c) => c['type'] == 'stories').listen((_) => load());
    load();
  }

  static final _byStore = Expando<StoriesModel>('stories');

  /// The model for [store], made the first time it's asked for.
  static StoriesModel of(GuildStore store) => _byStore[store] ??= StoriesModel(store);

  final GuildStore store;
  late final StreamSubscription<Json> _sub;

  /// Core's StoriesView: {on, mine, rows, hidden, unviewed, view_receipts};
  /// null until the first answer.
  Json? view;
  int _seq = 0;
  bool _gone = false;

  bool get loaded => view != null;

  /// Stories on (Signal's "Turn off stories" hides the tab).
  bool get on => view?['on'] == true;

  /// People and groups with a story not yet viewed (not hidden ones).
  int get unviewed => (view?['unviewed'] as num?)?.toInt() ?? 0;
  bool get viewReceipts => view?['view_receipts'] == true;
  List<Json> get mine => _list('mine');
  List<Json> get rows => _list('rows');
  List<Json> get hidden => _list('hidden');

  List<Json> _list(String k) => ((view?[k] as List?) ?? const []).cast<Map>().map((m) => m.cast<String, dynamic>()).toList();

  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) => store.guild.call(method, params);

  /// Ask core again. Only the newest answer counts.
  Future<void> load() async {
    final seq = ++_seq;
    try {
      final v = await call('stories');
      if (_gone || seq != _seq || v is! Map) return;
      view = v.cast<String, dynamic>();
      notifyListeners();
    } catch (e) {
      debugPrint('stories: $e');
    }
  }

  /// A story is on screen (core ignores repeats and ours).
  Future<void> viewed(Json story) async {
    if (story['is_me'] == true) return;
    try {
      await call('story_view', {'author': story['author'], 'sent_at': story['sent_at']});
    } catch (e) {
      debugPrint('story_view: $e');
    }
  }

  Future<dynamic> reply(Json story, String text) => call('story_reply', {'author': story['author'], 'sent_at': story['sent_at'], 'text': text});
  Future<dynamic> react(Json story, String emoji) => call('story_react', {'author': story['author'], 'sent_at': story['sent_at'], 'emoji': emoji});

  Future<void> delete(Json story) async {
    await call('story_delete', {'sent_at': story['sent_at']});
    await load();
  }

  Future<void> setOn(bool on) async {
    await call('stories_on', {'on': on});
    await load();
  }

  Future<void> hide(Json row, bool hidden) async {
    await call('story_hide', {'chat': row['chat'], 'hidden': hidden});
    await load();
  }

  /// The story [author] sent at [sentAt], as it is now, if it's still here.
  Json? find(String author, int sentAt) {
    for (final s in [...mine, for (final r in [...rows, ...hidden]) ...stories(r)]) {
      if (s['author'] == author && s['sent_at'] == sentAt) return s;
    }
    return null;
  }

  @override
  void dispose() {
    _gone = true;
    _sub.cancel();
    super.dispose();
  }
}

/// A row's stories, oldest first.
List<Json> stories(Json row) => ((row['stories'] as List?) ?? const []).cast<Map>().map((m) => m.cast<String, dynamic>()).toList();

/// A story's identity: Signal names one by its author and time.
String storyKey(Json s) => '${s['author']}:${s['sent_at']}';

/// Ours, played as one row ("My Stories"), starting at [start].
Json myRow(List<Json> mine, {int start = 0}) => {'chat': '', 'name': Pure.chat('stories', 'mine'), 'is_group': false, 'unviewed': false, 'stories': mine, 'start': start, 'hidden': false};

/// A story's file, for a photo or video one.
Json? storyFile(Json s) {
  final body = (s['body'] as Map?)?.cast<String, dynamic>();
  if (body?['kind'] != 'file') return null;
  return (body?['attachment'] as Map?)?.cast<String, dynamic>();
}

/// A photo's caption (videos have none).
String storyCaption(Json s) => ((s['body'] as Map?)?['caption'] as String?) ?? '';
