// The lists a composer opens above its box as you type: "@" (whom to
// mention), ":" (emoji) and "/" (commands, then what one takes). The
// channel's composer and a thread's or post's both have them, so they live
// here. What opens each, what it offers and how what's picked goes out are
// core's (guild_core::mention, emoji::complete, slash_builtin), as on the
// computer (app/composer_lists.rs).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'commands.dart' show CommandOptionsHint, CommandSuggestions;
import 'emoji.dart' show EmojiText;
import 'emoji_suggest.dart';
import 'mention_field.dart';
import 'dms.dart' show PersonAvatar;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What's open for one box, following what's typed in [text].
class ComposerLists extends ChangeNotifier {
  ComposerLists({required this.store, required this.text, required this.editing, this.focus, this.thread}) {
    text.addListener(_typed);
  }
  final GuildStore store;
  final MentionController text;
  final FocusNode? focus;

  /// An edit takes no commands.
  final bool Function() editing;

  /// The channel of the thread this box is for (null: the open chat's own).
  final String? thread;

  String? get _group => thread ?? store.group;

  /// The @query being typed, where its "@" is, and whom core offers for it.
  /// Of each list the newest lookup wins.
  String? mentionQuery;
  int _mentionStart = 0;
  List<Json> _candidates = const [];
  String? _candidatesFor;
  int _mentionAsk = 0;
  List<Json> get candidates => mentionQuery == null ? const [] : _candidates;

  /// The :name being typed (core's emoji_query_at) and what it could be.
  ({int at, String query, String header})? emojiQuery;
  List<Json> emojiFound = const [];

  /// "/we": the slash commands it could start.
  String? commandQuery;
  List<Json> commands = const [];
  int _commandAsk = 0;

  /// What the command being typed takes (its options).
  Json? hint;
  int _hintAsk = 0;

  bool _gone = false;

  @override
  void dispose() {
    _gone = true;
    text.removeListener(_typed);
    super.dispose();
  }

  void _set(void Function() f) {
    if (_gone) return;
    f();
    notifyListeners();
  }

  void _typed() {
    // "@ada" before the cursor opens member autocomplete: the query is
    // core's (mention_query_at), as is whom it offers.
    final sel = text.selection;
    final at = sel.isValid && sel.isCollapsed ? sel.baseOffset : -1;
    final picked = [for (final m in text.mentions) m.toJson()];
    final found = Pure.mentionQueryAt(text.text, at, picked);
    if (found != null) _mentionStart = found.at;
    if (found?.query != mentionQuery) _set(() => mentionQuery = found?.query);
    _lookUpMentions();
    _lookUpEmoji(Pure.emojiQueryAt(text.text, at, picked));
    _lookUpCommands();
    _lookUpHint();
  }

  void _lookUpMentions() {
    final q = mentionQuery;
    final group = _group;
    final key = q == null || group == null ? null : '$group\n$q';
    if (key == _candidatesFor) return;
    _candidatesFor = key;
    final ask = ++_mentionAsk;
    if (key == null) {
      if (_candidates.isNotEmpty) _set(() => _candidates = const []);
      return;
    }
    store.guild.call('mention_candidates', {'group': group, 'query': q, 'limit': 9}).then((r) {
      if (ask == _mentionAsk) _set(() => _candidates = (r as List).cast<Json>());
    }).catchError((_) {});
  }

  void _lookUpEmoji(({int at, String query, String header})? q) {
    if (q == emojiQuery) return;
    final group = _group;
    _set(() {
      emojiQuery = q;
      if (q == null || group == null) emojiFound = const [];
    });
    if (q == null || group == null) return;
    store.guild.call('emoji_suggestions', {'group': group, 'query': q.query}).then((r) {
      if (q == emojiQuery && group == _group) _set(() => emojiFound = (r as List).cast<Json>());
    }).catchError((_) {});
  }

  /// A draft that's "/" and a name (no space yet) offers the server's
  /// slash commands, and our installed apps' (in any chat, Home's too).
  void _lookUpCommands() {
    final t = text.text;
    final group = _group;
    final q = group != null && !editing() && RegExp(r'^/[^\s]{0,32}$').hasMatch(t) ? t : null;
    if (q == commandQuery) return;
    commandQuery = q;
    final ask = ++_commandAsk;
    if (q == null) {
      if (commands.isNotEmpty) _set(() => commands = const []);
      return;
    }
    // Only those we may use here (a command's roles and channels).
    store.guild.call('commands', {'server': store.serverId ?? '', 'prefix': q, 'group': group, if (thread != null) 'in_thread': true}).then((r) {
      // Message and user commands live in Apps menus, as in Discord.
      final typed = (r as List).cast<Json>().where((c) => (c['kind'] ?? 'chat') == 'chat');
      if (ask == _commandAsk) _set(() => commands = typed.take(25).toList());
    }).catchError((_) {});
  }

  /// "/weather Paris …": what the command takes, for the hint above the box.
  void _lookUpHint() {
    final group = _group;
    final ask = ++_hintAsk;
    if (group == null || editing() || !RegExp(r'^/[^\s]+\s').hasMatch(text.text)) {
      if (hint != null) _set(() => hint = null);
      return;
    }
    encodeMentions(store, text).then((t) => store.guild.call('command_hint', {'group': group, 'text': t, if (thread != null) 'in_thread': true})).then((r) {
      if (ask == _hintAsk) _set(() => hint = r as Json?);
    }).catchError((_) {});
  }

  void _put(String t, int cursor) {
    text.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: cursor));
    focus?.requestFocus();
  }

  void pickMention(Json m) {
    final end = _mentionStart + 1 + (mentionQuery ?? '').length;
    if (m['kind'] == 'person') {
      text.insertMention(_mentionStart, end, m['name'] as String? ?? '', m['aci'] as String);
      return;
    }
    // @everyone, @here and roles go as text; core finds them there.
    final t = '@${m['name']} ';
    _put(text.text.replaceRange(_mentionStart, end, t), _mentionStart + t.length);
  }

  void pickEmoji(Json e) {
    final q = emojiQuery;
    if (q == null) return;
    final put = e['insert'] as String;
    _put(text.text.replaceRange(q.at, q.at + 1 + q.query.length, put), q.at + put.length);
  }

  void pickCommand(Json c) {
    final t = '/${c['name']} ';
    _put(t, t.length);
  }

  /// Put [add] at the end of the box, first taking away the last [drop]
  /// characters (what was typed of a choice).
  void append(String add, {int drop = 0}) {
    var t = text.text;
    if (drop > 0 && drop <= t.length) {
      t = t.substring(0, t.length - drop);
    } else if (t.isNotEmpty && !t.endsWith(' ')) {
      t = '$t ';
    }
    t = '$t$add';
    _put(t, t.length);
  }
}

/// The one to show above the box: never two at a time.
class ComposerListsView extends StatelessWidget {
  const ComposerListsView({super.key, required this.lists});
  final ComposerLists lists;

  @override
  Widget build(BuildContext context) => ListenableBuilder(listenable: lists, builder: (context, _) => _shown(lists));

  Widget _shown(ComposerLists l) {
    if (l.candidates.isNotEmpty) return _mentions(l);
    if (l.commands.isNotEmpty && l.commandQuery != null) {
      return CommandSuggestions(store: l.store, typed: l.commandQuery!, commands: l.commands, onPick: l.pickCommand);
    }
    final emoji = l.emojiQuery;
    if (emoji != null && l.emojiFound.isNotEmpty) {
      return EmojiSuggestions(store: l.store, header: emoji.header, found: l.emojiFound, onPick: l.pickEmoji);
    }
    final hint = l.hint;
    if (hint != null && l.commandQuery == null) {
      return CommandOptionsHint(
        hint: hint,
        onAdd: (name) => l.append('$name: '),
        onChoice: (c) => l.append('$c ', drop: (hint['typed'] as String? ?? '').length),
      );
    }
    return const SizedBox.shrink();
  }

  Widget _mentions(ComposerLists l) =>
      Container(
        constraints: const BoxConstraints(maxHeight: 240),
        decoration: BoxDecoration(color: Palette.sidebar, border: Border(top: BorderSide(color: Palette.rail))),
        // The tiles' ink paints on this, above the box's colour.
        child: Material(
          type: MaterialType.transparency,
          child: ListView(shrinkWrap: true, padding: const EdgeInsets.symmetric(vertical: 4), children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 6, 16, 2),
              child: Text(Pure.mentionHeader(l.mentionQuery!),
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
            ),
            for (final m in l.candidates)
              ListTile(
                dense: true,
                visualDensity: VisualDensity.compact,
                leading: m['kind'] != 'person'
                    ? CircleAvatar(
                        radius: 14,
                        backgroundColor: Palette.rail,
                        child: Icon(m['kind'] == 'role' ? Icons.shield_rounded : Icons.alternate_email_rounded,
                            size: 16, color: roleColor(m['color']) ?? Palette.blurple),
                      )
                    : PersonAvatar(store: l.store, name: m['name'] as String? ?? '', seed: m['aci'] as String, radius: 14),
                title: EmojiText(m['kind'] != 'person' ? '@${m['name']}' : m['name'] as String? ?? '',
                    store: l.store, style: TextStyle(fontWeight: FontWeight.w600, color: roleColor(m['color']) ?? Palette.header)),
                trailing: (m['detail'] as String? ?? '').isNotEmpty
                    ? EmojiText(m['detail'] as String, store: l.store, style: TextStyle(fontSize: 12, color: Palette.muted))
                    : null,
                onTap: () => l.pickMention(m),
              ),
          ]),
        ),
      );
}

/// The box's text with its picked mentions as <@aci>: core encodes the
/// picked ranges (mention_encode), so both apps send the same bytes.
Future<String> encodeMentions(GuildStore store, MentionController text) async {
  final t = text.text;
  final picked = text.mentions;
  if (picked.isEmpty) return t;
  return await store.guild.call('mention_encode', {'text': t, 'mentions': [for (final m in picked) m.toJson()]}) as String;
}

/// A message's markdown source for the box, to edit: its <@aci> back to
/// "@Name", picked.
(String, List<PickedMention>) sourceForBox(GuildStore store, Json msg) {
  final src = msg['source'] as String? ?? '';
  if (src.isEmpty) return (msg['body'] as String? ?? '', const []);
  final names = <String, String>{
    for (final sp in ((msg['spans'] as List?) ?? []).cast<Json>())
      if (sp['mention'] != null) sp['mention'] as String: ((sp['segment'] as Json?)?['text'] as String?) ?? '',
  };
  return decodeMentions(src, (aci) {
    final name = names[aci] ?? '';
    if (name.isNotEmpty) return name;
    return '@${store.memberList.where((x) => x['aci'] == aci).firstOrNull?['name'] ?? aci}';
  });
}

/// A command missing what it takes stays in the box, as on Discord, with
/// core's words for what's missing.
Future<bool> commandUnfinished(GuildStore store, String group, String text, {bool inThread = false}) async {
  if (!text.startsWith('/')) return false;
  try {
    final h = await store.guild.call('command_hint', {'group': group, 'text': text, if (inThread) 'in_thread': true}) as Json?;
    final problem = h?['problem'] as String? ?? '';
    if (problem.isEmpty) return false;
    store.showNotice('/${h!['name']}: $problem');
    return true;
  } catch (_) {
    return false;
  }
}
