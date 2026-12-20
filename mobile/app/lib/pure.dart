// Core's pure helpers (guild-ffi/src/pure.rs's sg_pure): core's logic with
// no session, answered at once. They take microseconds, so the UI isolate
// calls them as it builds, synchronously, as NativeLog.info does; no
// isolate, no Future. Use one of these instead of writing core's logic
// again in Dart (docs/design/shared-logic.md, which says how to add one).
//
// Under `flutter test` this opens a host build of the library:
// SG_FFI_HOST_LIB, which ./dev test-all builds and sets, else
// ../rust/target/debug from a `cargo build -p guild-ffi` in mobile/rust.

import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:ui' show PlatformDispatcher;

import 'package:ffi/ffi.dart';

typedef _ReqC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);

/// What sg_pure refused, in its words.
class PureError implements Exception {
  PureError(this.message);
  final String message;
  @override
  String toString() => message;
}

class Pure {
  Pure._(DynamicLibrary lib)
      : _pure = lib.lookupFunction<_ReqC, _ReqC>('sg_pure'),
        _free = lib.lookupFunction<_FreeC, _FreeD>('sg_free');

  final _ReqC _pure;
  final _FreeD _free;

  static Pure? _loaded;
  static Pure get _lib => _loaded ??= Pure._(_open());

  /// The host library's path under `flutter test` (the app ships only on
  /// Android and iOS, so any other platform is a test run).
  static String get hostLibrary =>
      Platform.environment['SG_FFI_HOST_LIB'] ??
      '${Directory.current.path}/../rust/target/debug/libguild_ffi.${Platform.isMacOS ? 'dylib' : 'so'}';

  static DynamicLibrary _open() {
    if (Platform.isAndroid) return DynamicLibrary.open('libguild_ffi.so');
    // iOS: linked statically into Runner (see ios/Flutter/*.xcconfig).
    if (Platform.isIOS) return DynamicLibrary.process();
    return DynamicLibrary.open(hostLibrary);
  }

  /// [method] with [params], answered by core: its `ok`. Throws
  /// [PureError] if core refuses.
  static dynamic call(String method, [Map<String, dynamic> params = const {}]) {
    final lib = _lib;
    final req = jsonEncode({...params, 'method': method}).toNativeUtf8();
    final String res;
    try {
      final p = lib._pure(req);
      res = p.toDartString();
      lib._free(p);
    } finally {
      malloc.free(req);
    }
    final out = jsonDecode(res) as Map<String, dynamic>;
    if (out.containsKey('err')) throw PureError(out['err'] as String);
    return out['ok'];
  }

  // One line per helper (guild-ffi/src/pure.rs lists them).

  /// "820 B", "2.1 KB", "15 KB", "3.4 MB".
  static String sizeText(int bytes) => call('size_text', {'bytes': bytes}) as String;

  /// "0:07", "1:02:03": a length, or how far into one.
  static String clock(int ms) => call('clock', {'ms': ms}) as String;

  /// "30s", "1m 30s", "1w".
  static String shortDuration(int secs) => call('short_duration', {'secs': secs}) as String;

  /// "30 seconds", "1 minute 30 seconds", "1 week".
  static String longDuration(int secs) => call('long_duration', {'secs': secs}) as String;

  /// "now", "45s", "5m": what's left, in its largest unit.
  static String countdown(int secs) => call('countdown', {'secs': secs}) as String;

  /// A disappearing message's tooltip: "Disappears in 5m 3s", "Disappears
  /// 1 week after it's seen".
  static String expiryTip({int? expiresAt, int? expiresIn, DateTime? now}) =>
      call('expiry_tip', {'expires_at': expiresAt, 'expires_in': expiresIn, 'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as String;

  /// Which of theme.dart's avatarColors someone without a picture gets.
  static int avatarIndex(String seed) => _avatars[seed] ??= call('avatar_index', {'seed': seed}) as int;
  static final _avatars = _Memo<int>();

  /// "AL", "🦉", or "?": an avatar's letters.
  static String initials(String name) => _initials[name] ??= call('initials', {'name': name}) as String;
  static final _initials = _Memo<String>();

  /// "Online", "Do Not Disturb"; our own offline is "Invisible".
  static String presenceLabel(String? state, {bool me = false}) => call('presence_label', {'state': state ?? '', 'me': me}) as String;

  // Times: each moment with this phone's UTC offset at that moment (DST
  // included), and its 12- or 24-hour clock (guild_core::when).

  static Map<String, int> _at(int ms) =>
      {'ms': ms, 'offset': DateTime.fromMillisecondsSinceEpoch(ms).timeZoneOffset.inSeconds};
  static Map<String, dynamic> _times(int ms, DateTime? now) {
    final n = (now ?? DateTime.now()).millisecondsSinceEpoch;
    return {'at': _at(ms), 'now': _at(n), 'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat};
  }

  /// "Today at 2:05 PM", "Yesterday at …", "Mon, Dec 15 at …".
  static String whenLabel(int ms, {DateTime? now}) => call('when_label', _times(ms, now)) as String;

  /// [whenLabel], but only the time for today ("until 11:00 PM").
  static String whenShort(int ms, {DateTime? now}) => call('when_short', _times(ms, now)) as String;

  /// "10:15 PM", "yesterday at 10:15 PM", "Dec 13 at 10:15 PM".
  static String sinceLabel(int ms, {DateTime? now}) => call('since_label', _times(ms, now)) as String;

  /// "4 new messages since 10:15 PM".
  static String unreadBar(int count, bool more, int ms, {DateTime? now}) =>
      call('unread_bar', {..._times(ms, now), 'count': count, 'more': more}) as String;

  /// "20261215-191402-123", local: a file we name.
  static String fileStamp(DateTime t) => call('file_stamp', {'at': _at(t.millisecondsSinceEpoch)}) as String;

  // Calls (guild_core::calls::words).

  /// Why a 1:1 call ended, {text, bad}; null closes it quietly.
  static Map<String, dynamic>? callEndWords(
          {required bool rejected, String? reason, required bool incoming, required bool answered, required String name}) =>
      (call('call_end_words', {'phase': rejected ? 'rejected' : 'ended', 'reason': reason, 'incoming': incoming, 'answered': answered, 'name': name})
              as Map?)
          ?.cast<String, dynamic>();

  /// Why we're out of a group call; null when we left.
  static String? groupEndWords(String reason) => call('group_end_words', {'reason': reason}) as String?;

  /// A call link's name as shown ("Call link" when it has none).
  static String callLinkTitle(String name) => call('call_link_title', {'name': name}) as String;

  /// A Signal call link's key, or null for text that isn't one.
  static String? parseCallLink(String text) => call('parse_call_link', {'text': text}) as String?;

  /// A ring's system notification, {title, body}: a 1:1 call's ([name],
  /// [video]) or a group's (who [from], where: [place] and its [server]).
  static Map<String, dynamic> ringWords({String? name, bool video = false, String? from, String place = '', String? server}) =>
      (call('ring_words', {
        'ring': from == null
            ? {'direct': {'name': name ?? '', 'video': video}}
            : {'group': {'from': from, 'place': place, 'server': server}}
      }) as Map).cast<String, dynamic>();

  /// A group call's place: "Lounge / Night Owls", a group's name, or
  /// "Group call".
  static String callPlaceLabel(String channel, {String? server}) =>
      call('call_place_label', {'channel': channel, 'server': server}) as String;

  /// How a 1:1 call is going ([phase] as the call state's view names it):
  /// "Calling…", "Connected · 0:42".
  static String callStatus(String phase, {bool video = false, int elapsedMs = 0}) =>
      call('call_status', {'phase': phase, 'video': video, 'elapsed': elapsedMs < 0 ? 0 : elapsedMs}) as String;

  /// A 1:1 call's Reactions button (into our own video): {hint} (why it
  /// rests, or null), or null for no button.
  static Map<String, dynamic>? videoReact({required bool connected, required bool canVideo, required bool sending}) =>
      (call('video_react', {'connected': connected, 'can_video': canVideo, 'sending': sending}) as Map?)?.cast<String, dynamic>();

  // The friend map (guild_core::friend_map::words).

  /// "40 m", "1.3 km", "12 km".
  static String mapDistance(num m) => call('map_distance', {'m': m.toDouble()}) as String;

  /// "about 10 min".
  static String mapEta(int secs) => call('map_eta', {'secs': secs}) as String;

  /// "just now", "5 min ago".
  static String mapAgo(int ms, {DateTime? now}) => call('map_ago', {'ms': ms, 'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as String;

  /// "Precise · for 30 more min", "Not sharing".
  static String mapShareLabel(String mode, int? until, {DateTime? now}) =>
      call('map_share_label', {'mode': mode, 'until': until, 'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as String;

  /// "2 servers and 1 group in common".
  static String inCommonSummary(int servers, int groups) => call('in_common_summary', {'servers': servers, 'groups': groups}) as String;

  /// "Member of A, B and C", or null for none.
  static String? memberOf(List<String> names) => call('member_of', {'names': names}) as String?;

  /// Twemoji's file names for [emoji], best first ("1f44d.png").
  static List<String> twemojiFiles(String emoji) => (call('twemoji_files', {'emoji': emoji}) as List).cast<String>();

  /// How a text story's card sets [story]'s text (core's TextLayout).
  static Map<String, dynamic> storyTextLayout(Map<String, dynamic> story) =>
      (call('story_text_layout', {'story': story}) as Map).cast<String, dynamic>();

  /// The story composer's backgrounds, in Signal's order.
  static List<Map<String, dynamic>> storyBackgrounds() => [for (final b in call('story_backgrounds') as List) (b as Map).cast<String, dynamic>()];

  /// "Ada and Bo are typing…", or "" for no one.
  static String typingLine(List<String> names) => call('typing_line', {'names': names}) as String;

  /// AutoMod's preset word lists: {id, label, words (how many)}.
  static List<Map<String, dynamic>> automodPresets() => [for (final p in call('automod_presets') as List) (p as Map).cast<String, dynamic>()];

  /// A new custom emoji's name from its file's, and the fallback it starts with.
  static ({String name, String fallback}) newEmoji(String file) {
    final o = call('new_emoji', {'file': file}) as Map;
    return (name: o['name'] as String, fallback: o['fallback'] as String);
  }

  /// Why an animated emoji's file of [size] bytes can't go up as it is
  /// (Signal's sticker limit), or null.
  static String? animatedEmojiTooBig(int size) => call('animated_emoji_too_big', {'size': size}) as String?;

  /// [tags] with the Discovery tags typed in [text] added.
  static List<String> listingTags(List<String> tags, String text) => (call('listing_tags', {'tags': tags, 'text': text}) as List).cast<String>();

  /// [words] with the AutoMod words typed in [text] added.
  static List<String> automodWords(List<String> words, String text) => (call('automod_words', {'words': words, 'text': text}) as List).cast<String>();

  /// What Join a server was given: {kind: link | vanity, value}.
  static Map<String, dynamic> joinInput(String text) => (call('join_input', {'text': text}) as Map).cast<String, dynamic>();

  /// A pasted server template: {name, summary, error}.
  static Map<String, dynamic> templatePreview(String text) => (call('template_preview', {'text': text}) as Map).cast<String, dynamic>();

  /// Where a new [kind] channel goes among [categories] ({id, name}).
  static String? defaultCategory(List<Map<String, dynamic>> categories, String kind) =>
      call('default_category', {'categories': categories, 'kind': kind}) as String?;

  /// The invite pickers' choices: {modes, expiries, max_uses}; [maxUses], set elsewhere, stays one.
  static Map<String, dynamic> inviteChoices([int? maxUses]) => (call('invite_choices', {'max_uses': maxUses}) as Map).cast<String, dynamic>();

  /// The audit log's filter groups: {key, label}.
  static List<Map<String, dynamic>> auditGroups() => [for (final g in call('audit_groups') as List) (g as Map).cast<String, dynamic>()];

  /// update.json read: {enabled, link, publishers, developer, error}.
  static Map<String, dynamic> updateConfig(String text) => (call('update_config', {'text': text}) as Map).cast<String, dynamic>();

  /// What to show for core's [batch] of notifications (guild_core::notify_fold):
  /// {shown, wake_at, state}; pass the last fold's state back each time.
  /// [open]: the chat in front of the user, if the app is.
  static Map<String, dynamic> notifyFold(List<Map<String, dynamic>> batch, Map<String, dynamic> state, {String? open, DateTime? now}) =>
      (call('notify_fold', {'batch': batch, 'state': state, 'open': open, 'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as Map)
          .cast<String, dynamic>();

  /// A custom status as one line ("🦉 on owl watch"), or null.
  static String? statusLine(String? text, String? emoji) => call('status_line', {'text': text, 'emoji': emoji}) as String?;

  /// When a new custom status clears: [choice] indexes my_presence's
  /// clear_after; null never.
  static int? statusClearAt(int choice, {DateTime? now}) =>
      call('status_clear_at', {'choice': choice, 'now': _at((now ?? DateTime.now()).millisecondsSinceEpoch)}) as int?;

  /// Message search's heading: "1 Result", "50+ Results".
  static String searchCount(int hits) => call('search_count', {'hits': hits}) as String;

  /// What an empty quick switcher says for [query].
  static String switchEmpty(String query) => call('switch_empty', {'query': query}) as String;

  /// The extension a picked file goes view-once with (its path's, its
  /// name's, or its type's), or null: only photos and videos go view-once.
  static String? viewOnceExt(String path, String name, String mime) =>
      call('view_once_ext', {'path': path, 'name': name, 'mime': mime}) as String?;

  /// The pack a signal.art (or sgnl://) sticker pack link names, or null.
  static ({String packId, String packKey})? stickerLink(String text) {
    final p = call('sticker_link', {'text': text}) as Map?;
    return p == null ? null : (packId: p['pack_id'] as String, packKey: p['pack_key'] as String);
  }

  /// A text story's text colour and the fill behind it, for the text
  /// background [mode] ("none", "background", "inverse") and [color].
  static ({int text, int? fill}) storyTextColors(String mode, int color) {
    final c = call('story_text_colors', {'mode': mode, 'color': color}) as Map;
    return (text: c['text'] as int, fill: c['fill'] as int?);
  }

  /// The @query the composer's cursor is just after: where its @ is and
  /// what's typed after it, or null. [picked]: the mentions already picked,
  /// as PickedMention.toJson ({start, len}); offsets in UTF-16 code units,
  /// as Dart's. A mention already picked isn't a query, nor "me@example".
  static ({int at, String query})? mentionQueryAt(String text, int cursor, List<Map<String, dynamic>> picked) {
    if (cursor < 0) return null;
    final r = call('mention_query_at', {'text': text, 'cursor': cursor, 'picked': picked}) as Map?;
    return r == null ? null : (at: r['at'] as int, query: r['query'] as String);
  }

  /// Whom New Message's search for [query] finds among [people]
  /// (new_message_people's), in their order.
  static List<Map<String, dynamic>> newMessageMatching(List<Map<String, dynamic>> people, String query) =>
      [for (final p in call('new_message_matching', {'people': people, 'query': query}) as List) (p as Map).cast<String, dynamic>()];

  /// Block's question for [name] (a Confirm: title, body, action, danger),
  /// wherever someone is blocked. Unblocking doesn't ask.
  static Map<String, dynamic> blockConfirm(String name) => (call('block_confirm', {'name': name}) as Map).cast<String, dynamic>();

  /// A message request's [answer]'s question ("block", "delete",
  /// "block_and_delete"), or null for "accept", which goes ahead.
  static Map<String, dynamic>? requestConfirm(String answer, String name) =>
      (call('request_confirm', {'answer': answer, 'name': name}) as Map?)?.cast<String, dynamic>();

  /// Delete Chat's question for the chat named [name].
  static Map<String, dynamic> deleteChatConfirm(String name) => (call('delete_chat_confirm', {'name': name}) as Map).cast<String, dynamic>();

  static Map<String, dynamic> _ask(String method, [Map<String, dynamic> args = const {}]) => (call(method, args) as Map).cast<String, dynamic>();

  /// Leave Server's question for the server named [name] ('' for "this server").
  static Map<String, dynamic> leaveServerConfirm(String name) => _ask('leave_server_confirm', {'name': name});

  /// Report Spam's question on [target], spam_target's answer: title, body,
  /// report, report_and_block, danger (the second button's red).
  static Map<String, dynamic> reportSpamConfirm(Map<String, dynamic> target) => _ask('report_spam_confirm', {'target': target});

  /// Delete for everyone's question: our own message ([ours]), or [author]'s.
  static Map<String, dynamic> deleteMessageConfirm(String author, bool ours) => _ask('delete_message_confirm', {'author': author, 'ours': ours});

  static Map<String, dynamic> deleteChannelConfirm(String name) => _ask('delete_channel_confirm', {'name': name});

  /// Delete Category's question; its [channels] stay, uncategorised.
  static Map<String, dynamic> deleteCategoryConfirm(String name, int channels) =>
      _ask('delete_category_confirm', {'name': name, 'channels': channels});

  static Map<String, dynamic> removeEmojiConfirm(String name) => _ask('remove_emoji_confirm', {'name': name});

  /// Transfer Ownership's question: [name] becomes the owner of [server].
  static Map<String, dynamic> transferOwnershipConfirm(String name, String server) =>
      _ask('transfer_ownership_confirm', {'name': name, 'server': server});

  static Map<String, dynamic> endPollConfirm() => _ask('end_poll_confirm');

  static Map<String, dynamic> storiesOffConfirm() => _ask('stories_off_confirm');

  static Map<String, dynamic> hideStoryConfirm(String name) => _ask('hide_story_confirm', {'name': name});

  static Map<String, dynamic> deleteStoryConfirm() => _ask('delete_story_confirm');

  /// Which of [targets] (share_targets') the share picker's search for
  /// [query] finds, in their order.
  static List<Map<String, dynamic>> shareMatching(List<Map<String, dynamic>> targets, String query) =>
      [for (final t in call('share_matching', {'targets': targets, 'query': query}) as List) (t as Map).cast<String, dynamic>()];

  /// The calls' state, one step on (guild-ffi's call_state.rs; the
  /// desktop holds the same, guild_core::calls::GroupCallState: a 1:1
  /// call, a group call and the rings coming in): [state]
  /// (null: none yet, as [me]), an [input] or a call [event], what's
  /// [around] it. {state, actions, view}.
  static Map<String, dynamic> callState(Map<String, dynamic>? state,
          {String? me, Map<String, dynamic>? input, Map<String, dynamic>? event, Map<String, dynamic> around = const {}, DateTime? now}) =>
      call('call_state', {
        'state': state,
        if (me != null) 'me': me,
        if (input != null) 'input': input,
        if (event != null) 'event': event,
        'around': around,
        'now': (now ?? DateTime.now()).millisecondsSinceEpoch,
      }) as Map<String, dynamic>;

  /// A 1:1 call's phase [event] into the call log [log] (null: none yet):
  /// {log, line}, line what to write once the call's over.
  static Map<String, dynamic> callLogTrack(Map<String, dynamic>? log, Map<String, dynamic> event, {DateTime? now}) =>
      call('call_log_track', {'log': log, 'event': event, 'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as Map<String, dynamic>;
}

/// Answers kept for a list's rebuilds (an avatar's colour and letters
/// never change for a seed), up to a bound.
class _Memo<T> {
  final _m = <String, T>{};
  T? operator [](String k) => _m[k];
  void operator []=(String k, T v) {
    if (_m.length >= 4096) _m.clear();
    _m[k] = v;
  }
}
