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

  /// Bytes of decoded pictures to keep that aren't on the screen
  /// (pictures::KEPT_ON_A_PHONE).
  static int get pictureBudget => call('picture_budget') as int;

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

  /// [method]'s words, asked once in each language: a phrase costs its
  /// first asking, and [forget] when the language changes. Words kept
  /// anywhere else don't change with it.
  static Map<String, dynamic> _once(String method) => _memo[method] ??= (call(method) as Map).cast<String, dynamic>();
  static final _memo = <String, Map<String, dynamic>>{};

  /// The words are in another language now (language.dart).
  static void forget() {
    _memo.clear();
    _does.clear();
    _rows.clear();
  }

  // Whole phrases one after the other, as the language puts them
  // (docs/design/languages.md, In a row). Empty ones and null fall away.

  /// "3 members · Signal group": facts on a line.
  static String facts(Iterable<String?> parts) => _row('facts', parts);

  /// "Ada, online, typing": what a screen reader says of one thing.
  static String said(Iterable<String?> parts) => _row('said', parts);

  /// "Ada, Bo, Cy": names where there's no room for a sentence.
  static String commas(Iterable<String?> parts) => _row('commas', parts);

  /// "It's off. Turn it on.": whole sentences.
  static String sentences(Iterable<String?> parts) => _row('sentences', parts);

  /// "Roles — 3": a heading and how many are under it.
  static String headed(String heading, int n) => _rows['headed\u0000$n\u0000$heading'] ??= call('headed', {'heading': heading, 'n': n}) as String;

  static String _row(String way, Iterable<String?> parts) {
    final p = [for (final s in parts) if (s != null && s.isNotEmpty) s];
    return _rows[[way, ...p].join('\u0000')] ??= call('in_a_row', {'way': way, 'parts': p}) as String;
  }

  // Kept: a row asks for its line each time it's drawn.
  static final _rows = _Memo<String>();

  // One line per helper (guild-ffi/src/pure.rs lists them).

  /// Core's words in the language that fits what the system asks for
  /// ([system], its favourite first) or what was chosen in Settings, which
  /// is kept in [dir]. The app's native side has done this before Dart
  /// starts.
  static String startLanguage(String dir, List<String> system) => call('language_start', {'dir': dir, 'system': system}) as String;

  /// Settings' [choice]; null for the system's.
  static String chooseLanguage(String dir, String? choice, List<String> system) =>
      call('language_choose', {'dir': dir, 'choice': choice, 'system': system}) as String;

  /// {code, rtl, choice, choices: [{code, name}]}: the one there is now,
  /// what was chosen (null: the system's), and what there is to choose.
  static Map<String, dynamic> language(String? dir) => _ask('language', {'dir': dir});

  /// What Settings and Appearance say (guild_core::settings_words): a row's
  /// title and note by its name, and what's under none.
  static Map<String, dynamic> get settingsWords => _once('settings_words');
  static String settingsTitle(String row) => ((settingsWords['rows'] as Map)[row] as Map)['title'] as String;
  static String settingsNote(String row) => ((settingsWords['rows'] as Map)[row] as Map)['note'] as String;

  /// "Theme: Nested", under Settings' Appearance; [theme] is its key.
  static String themeLine(String theme) => call('theme_line', {'theme': theme}) as String;

  // The app's own pages (guild-ffi's app_pages.rs): what each says, by
  // core's names for it, and its lines with a name or a time in them.

  /// The start, and waiting for anything (guild_core::start_words).
  static String start(String key) => _once('start_words')[key] as String;

  /// Backups (guild_core::backup_words).
  static String backup(String key) => _once('backup_words')[key] as String;
  static String backupInStorage(String file) => call('backup_in_storage', {'file': file}) as String;
  static Map<String, dynamic> backupDelete(String file) => _ask('backup_delete', {'file': file});

  /// The move (guild_core::move_words): what the old app says, and the new
  /// one; and {stop, without_it: a Confirm, keep, use_again_first}.
  static String moveOld(String key) => (moveWords['old'] as Map)[key] as String;
  static String moveNew(String key) => (moveWords['new'] as Map)[key] as String;
  static Map<String, dynamic> get moveWords => _once('move_words');

  /// Over the move's steps, with the new app's [version] if it's offered.
  static String moveIntro(String? version) => call('move_intro', {'version': version}) as String;

  /// The copy needs [size] free: what the old app says, and the new one,
  /// which says it didn't arrive if that's not why (null).
  static String moveNoRoom(String size) => call('move_no_room', {'size': size}) as String;
  static String moveNotTaken(String? size) => call('move_not_taken', {'size': size}) as String;

  /// Why the old app won't bring anything over ("account", "nothing"; null:
  /// no answer), and why it can't be opened.
  static String moveWontBring(String? why) => call('move_wont_bring', {'why': why}) as String;
  static String moveNotOpened(String why) => call('move_not_opened', {'why': why}) as String;

  /// The bar over the chat about [version] of sigcord (guild_core::
  /// update_words): {line, action: its button, or null}.
  static Map<String, dynamic> updateBar(String phase, String version, {String? site, String? why}) =>
      _memo[['update_bar', phase, version, site, why].join('\u0000')] ??= _ask('update_bar', {'phase': phase, 'version': version, 'site': site, 'why': why});
  static String get updateLater => _once('update_words')['later'] as String;
  static String get updateAllow => _once('update_words')['allow'] as String;

  /// What went wrong with one: [what] is install, download, open, allow or
  /// none; [name] the version, or the page to open.
  static String updateFailed(String what, {String name = '', String? why}) => call('update_failed', {'what': what, 'name': name, 'why': why}) as String;

  /// My Profile and our status (guild_core::profile_words).
  static String profile(String key) => _once('profile_words')[key] as String;
  static String profileNotLoaded(String why) => call('profile_not_loaded', {'why': why}) as String;

  /// "Clears Today at 11:59 PM", under our custom status.
  static String statusClears(String when) => call('status_clears', {'when': when}) as String;

  /// A moment's notice, and who somebody is without a name (guild_core::
  /// notice_words). [following]: a channel the open one's posts go to now.
  static String notice(String key) => _once('notice_words')[key] as String;
  static String mutedYou(String name) => call('notice_muted_you', {'name': name}) as String;
  static String following(String channel) => call('notice_following', {'channel': channel}) as String;
  static String notDownloaded(String file) => call('notice_not_downloaded', {'file': file}) as String;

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

  /// Whether the "GIF" label ([text] high, as drawn) goes on a GIF drawn
  /// [w] by [h]: none on one too small for it.
  static bool gifLabelFits(double w, double h, double text) => call('gif_label_fits', {'w': w, 'h': h, 'text': text}) as bool;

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

  /// "December", or "December 2025": the heading over a month's photos.
  static String monthLabel(int ms, {DateTime? now}) => call('month_label', {..._times(ms, now)}..remove('clock24')) as String;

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

  /// How long (ms) before looking into a group's call again, after
  /// [failures] looks in a row failed.
  static int peekWait(int failures) => call('peek_wait', {'failures': failures}) as int;

  /// A call link's name as shown ("Call link" when it has none).
  static String callLinkTitle(String name) => call('call_link_title', {'name': name}) as String;

  /// A Signal call link's key, or null for text that isn't one.
  static String? parseCallLink(String text) => call('parse_call_link', {'text': text}) as String?;

  /// Whether a name, a title or a preview is read from the right
  /// (emoji.dart's `directionOf` asks, where it can be).
  static bool fromRight(String text) => call('from_right', {'text': text}) as bool;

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

  /// The map as it moves (guild_core::map_stage; map_stage.dart keeps the
  /// stage and draws the frame).
  static Map<String, dynamic> mapOpening(List<Map<String, dynamic>> pins, Map<String, dynamic> view) =>
      (call('map_opening', {'pins': pins, 'view': view}) as Map).cast<String, dynamic>();
  static Map<String, dynamic> mapFrame(
          Map<String, dynamic> stage, List<Map<String, dynamic>> acts, List<Map<String, dynamic>> pins, Map<String, dynamic> view) =>
      (call('map_frame', {'stage': stage, 'acts': acts, 'pins': pins, 'view': view}) as Map).cast<String, dynamic>();

  /// The map's words (guild_core::map_stage::look::Words). Asked once.
  static String mapWord(String key) => _once('map_words')[key] as String;

  /// "Ada, Grace and 3 more".
  static String mapTogether(List<String> names) => _rows[['together', ...names].join('\u0000')] ??= call('map_together', {'names': names}) as String;

  /// What a screen reader says of a pin: who's there, then what each
  /// friend is doing.
  static String mapSpot(List<String> names, List<(String name, String line)> friends) =>
      _rows[['spot', ...names, for (final f in friends) ...['', f.$1, f.$2]].join('\u0000')] ??=
          call('map_spot', {'names': names, 'friends': [for (final f in friends) [f.$1, f.$2]]}) as String;

  /// {more: "2 more", say: "3 waiting"} for [n] rows with one shown; null
  /// from a library too old to say.
  static Map<String, dynamic>? mapWaiting(int n) => _mapWaiting.putIfAbsent(n, () {
        try {
          return (call('map_waiting', {'n': n}) as Map).cast<String, dynamic>();
        } on PureError {
          return null;
        }
      });
  static final _mapWaiting = <int, Map<String, dynamic>?>{};

  /// {hint, sent}: the message box on a friend's card.
  static Map<String, dynamic> mapMessageWords(String name) => (call('map_message_words', {'name': name}) as Map).cast<String, dynamic>();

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

  /// Create Poll's words and Signal's lengths, with [answers] boxes, in the
  /// chat [ch] (a channel view: its kind and name): {title, note,
  /// question_hint, answer_hint, add (null: no room), count, multiple,
  /// send, question_max, option_max, min_options, max_options}.
  static Map<String, dynamic> pollForm(int answers, {Map<String, dynamic>? ch}) =>
      (call('poll_form', {'answers': answers, 'kind': ch?['kind'] ?? '', 'name': ch?['name'] ?? ''}) as Map).cast<String, dynamic>();

  /// A composer's + ([thread]: a thread's): {tip, title, rows: [{id, label,
  /// note, off}]}. [now]: a message may go now, as a poll and a contact do
  /// at once.
  static Map<String, dynamic> attachMenu({bool thread = false, required bool now}) =>
      (call('attach_menu', {'thread': thread, 'now': now, 'photos': true}) as Map).cast<String, dynamic>();

  /// What a message box's panel offers ("emoji", "gifs", "stickers"),
  /// [editing] a message, or while one may go [now].
  static List<String> pickerChoices({required bool editing, required bool now}) =>
      (call('picker_choices', {'editing': editing, 'now': now}) as List).cast<String>();

  /// Said before [what] ("poll" or "view_once") goes while replying to
  /// [who]: it carries no reply, which waits for the next message.
  static String noReply(String what, String who) => call('no_reply', {'what': what, 'who': who}) as String;

  /// Search's options while the box is empty ({key, example}, Discord's,
  /// as the desktop's popup lists them) and the filters a chip puts in.
  static ({List<Map<String, dynamic>> options, List<String> filters}) searchOptions() {
    final o = call('search_options') as Map;
    return (options: [for (final x in o['options'] as List) (x as Map).cast<String, dynamic>()], filters: (o['filters'] as List).cast<String>());
  }

  /// The debug log screen's words: {note, copy_bytes, not_linked, send,
  /// share, clear (each a Confirm), copied, sent, shake_off, page: {title,
  /// about, off, empty, copy, shaken, turn_off}}. Asked once.
  static Map<String, dynamic> get debugLogWords => _once('debug_log_words');

  /// Send to Developer that didn't go, and [why].
  static String debugLogNotSent(String why) => call('debug_log_not_sent', {'why': why}) as String;
  static String debugLogFailed(String why) => call('debug_log_failed', {'why': why}) as String;

  // A thread's words (guild_core::thread_words), the desktop's too.

  /// Create Thread's dialog on a message saying [body]: {title, note,
  /// hint, name (the suggested one), max, action}.
  static Map<String, dynamic> threadCreateForm(String body) => (call('thread_create_form', {'body': body}) as Map).cast<String, dynamic>();

  /// Rename Thread's dialog for the thread named [name].
  static Map<String, dynamic> threadRenameForm(String name) => (call('thread_rename_form', {'name': name}) as Map).cast<String, dynamic>();

  /// What's typed as a thread's name, as it's saved, or null: it can't be.
  static String? threadName(String typed) => call('thread_name', {'typed': typed}) as String?;

  /// "No messages yet", "1 message", "3 messages".
  static String threadCount(int count) => call('thread_count', {'count': count}) as String;

  /// A thread's line in the list: "3 messages · Today at 2:05 PM · started by Ada".
  static String threadLine(int count, int? lastAt, String by, {DateTime? now}) {
    final n = (now ?? DateTime.now()).millisecondsSinceEpoch;
    return call('thread_line', {
      'count': count,
      'at': lastAt == null || lastAt <= 0 ? null : _at(lastAt),
      'now': _at(n),
      'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
      'by': by,
    }) as String;
  }

  /// AutoMod's mention limit row (guild_core::automod_mentions): {title,
  /// summary, min, max, value} for the limit [limit] (null: off).
  static Map<String, dynamic> automodMentionLimit(int? limit) => (call('automod_mention_limit', {'limit': limit}) as Map).cast<String, dynamic>();

  /// The limit slid to [n], kept in range.
  static int automodMentionClamp(int n) => call('automod_mention_clamp', {'n': n}) as int;

  /// The story composer's choices and words (guild_core::story_compose):
  /// {styles: [{style, label}], colors, text_bgs: [{mode, label}],
  /// max_text, text_hint, caption_hint, too_long, video_note}.
  static Map<String, dynamic> get storyComposeWords => _once('story_compose_words');

  /// A picked story video's length ("0:12") and whether it's too long.
  static ({String length, bool tooLong}) storyVideo(Duration d) {
    final r = call('story_video', {'ms': d.inMilliseconds}) as Map;
    return (length: r['length'] as String, tooLong: r['too_long'] as bool);
  }

  /// The story text's count as it nears the end ("650 / 700"), or null.
  static String? storyTextCount(int chars) => call('story_text_count', {'chars': chars}) as String?;

  /// What the story composer calls the picked file, on every app
  /// (guild_core::story_compose::file_label): "Video · 0:04", "Video"
  /// before its [length] is read, "Photo"; never its name, which
  /// Android's photo picker keeps from us.
  static String storyFileLabel({required bool video, Duration? length}) =>
      call('story_file_label', {'video': video, 'ms': length?.inMilliseconds}) as String;

  /// What Jump to present says, or null when it isn't shown
  /// (guild_core::present): [fromNewest] logical pixels from the newest
  /// message, in a view [view] high, with [unseen] from others below.
  static String? presentLabel(double fromNewest, double view, int unseen) =>
      call('present_label', {'from_newest': fromNewest, 'view': view, 'unseen': unseen}) as String?;

  /// Messages to read so the one [depth] back shows with read ones above
  /// it, given [limit] read now.
  static int jumpLimit(int depth, int limit) => call('jump_limit', {'depth': depth, 'limit': limit}) as int;

  /// Which of [count] messages, oldest first, a list keeps (from, to) as
  /// the one at [read] is read (`guild_core::present::held`).
  static (int, int) held(int count, int read) {
    final r = call('held', {'count': count, 'read': read}) as List;
    return (r[0] as int, r[1] as int);
  }

  /// Logical pixels from the newest message that count as there.
  static double get presentAtNewest => _atNewest ??= (call('present_at_newest') as num).toDouble();
  static double? _atNewest;

  /// Where a notice floating over the chat's bottom goes
  /// (guild_core::present::notice_bottom): its bottom edge [rest] up from
  /// the bottom at the lowest, just above the composer ([composerTop]: how
  /// far up it reaches, measured the same way), and just above Jump to
  /// present's bar while it shows ([barTop]).
  static double noticeBottom(double rest, double? composerTop, double? barTop) =>
      (call('notice_bottom', {'rest': rest, 'composer_top': composerTop, 'bar_top': barTop}) as num).toDouble();

  /// Whether the app says itself that something was copied
  /// (guild_core::copied::app_confirms): not on Android 13 and later
  /// ([api] 33 up), whose system shows its own. [os]: android, ios, mac,
  /// linux or windows.
  static bool appConfirmsCopy(String os, {int api = 0}) => call('app_confirms_copy', {'os': os, 'api': api}) as bool;

  /// How a copy of [what] goes onto the clipboard (guild_core::copied::handling):
  /// {secret, clear_after_secs}. [what]: recovery_key, webhook_url, link or text.
  static Map<String, dynamic> copyHandling(String what) => (call('copy_handling', {'what': what}) as Map).cast<String, dynamic>();

  /// The friend map's editor for what we share with one friend
  /// (guild_core::friend_map::share_editor): {modes: [{mode, label,
  /// chosen, enabled}], explain, how_long: [{label, until, chosen}],
  /// place_names: {label, enabled}, weather: {label, enabled}}.
  static Map<String, dynamic> mapShareEditor(String mode, int? until, {required bool located, String? name, DateTime? now}) {
    final n = (now ?? DateTime.now()).millisecondsSinceEpoch;
    return (call('map_share_editor', {'mode': mode, 'until': until, 'now': _at(n), 'located': located, 'probes': _midnightProbes(n), if (name != null) 'name': name}) as Map)
        .cast<String, dynamic>();
  }

  /// The words around putting a sticker on the friend map, at a spot or by
  /// [pin]'s pin (guild_core::friend_map::stickers): {title, note, action,
  /// nobody, search, none}.
  static Map<String, dynamic> mapStickerEditor(String? pin) => (call('map_sticker_editor', {'pin': pin}) as Map).cast<String, dynamic>();

  /// Core's moments around tonight's midnight, each with this phone's
  /// offset there, so "Until tomorrow" and "Today" end at the real
  /// midnight on a night the clocks change (guild_core::when::next_midnight).
  static List<Map<String, int>> _midnightProbes(int now) => [for (final ms in call('midnight_probes', {'now': _at(now)}) as List) _at(ms as int)];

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

  // An invite link's words (guild_core::invite_words).

  /// {looking_up, lookup_failed, unnamed, joining, asked, link_off, link_coming}.
  static Map<String, dynamic> get inviteWords => _once('invite_words');

  /// A link's preview line: "3 members · Signal group · …".
  static String inviteFacts(int members, {required bool server, required bool approval}) =>
      call('invite_facts', {'member_count': members, 'server': server, 'approval': approval}) as String;

  /// While Join asks [name]'s account for its link.
  static String inviteResolving(String name) => call('invite_resolving', {'name': name}) as String;

  /// In, and where it shows ([server]: the server list, else the chats).
  static String inviteJoined(bool server) => call('invite_joined', {'server': server}) as String;

  /// What to do about a spent link, after its status.
  static String inviteSpentAdvice(bool canSet) => call('invite_spent_advice', {'can_set': canSet}) as String;

  // A server event's form and words (guild_core::event_rules).

  /// Discord's caps: {name, description, location}.
  static Map<String, dynamic> get eventLimits => _once('event_limits');

  /// Why the event form can't be saved, or null. [channel]: the one
  /// picked, if it's in one; [location]: the place typed, if not.
  static String? eventProblem(
          {required String name, String description = '', required int start, int? end, String? channel, String location = ''}) =>
      call('event_problem', {'name': name, 'description': description, 'start': start, 'end': end, 'channel': channel, 'location': location})
          as String?;

  /// When a new event starts: the next whole hour here.
  static int eventDefaultStart({DateTime? now}) => call('event_default_start', {'now': _at((now ?? DateTime.now()).millisecondsSinceEpoch)}) as int;

  /// An event's line on its card ([status] its view's).
  static String eventStatusLine(String status, int start, {int? end, DateTime? now}) => call('event_status_line', {
        'status': status,
        'start': _at(start),
        'end': end == null ? null : _at(end),
        'now': _at((now ?? DateTime.now()).millisecondsSinceEpoch),
        'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
      }) as String;

  /// The events row's {upcoming, live, label}, from the events' statuses.
  static Map<String, dynamic> eventsSummary(List<String> statuses) =>
      (call('events_summary', {'statuses': statuses}) as Map).cast<String, dynamic>();

  /// Which of [channels] (channel views) an event may be in.
  static List<Map<String, dynamic>> eventChannels(List<Map<String, dynamic>> channels) =>
      _channelPicks('event_channels', channels);

  /// Which of [channels] (channel views) a webhook may post into.
  static List<Map<String, dynamic>> webhookChannels(List<Map<String, dynamic>> channels) =>
      _channelPicks('webhook_channels', channels);

  static List<Map<String, dynamic>> _channelPicks(String method, List<Map<String, dynamic>> channels) => [
        for (final c in call(method, {
          'channels': [
            for (final c in channels) {'id': c['id'], 'name': c['name'] ?? '', 'kind': c['kind'] ?? '', 'locked': c['locked'] == true}
          ]
        }) as List)
          (c as Map).cast<String, dynamic>()
      ];

  // The channel editor (guild_core::channel_editor).

  /// Discord's channel kinds: {key, label, help}; [current] kept if newer.
  static List<Map<String, dynamic>> channelKindChoices(String current) =>
      [for (final k in call('channel_kind_choices', {'current': current}) as List) (k as Map).cast<String, dynamic>()];

  /// A channel's kind among those, from its settings.
  static String channelKindKey(String kind, {bool forum = false, bool media = false}) =>
      call('channel_kind_key', {'kind': kind, 'forum': forum, 'media': media}) as String;

  /// What a picked kind saves: {kind, forum, media}.
  static Map<String, dynamic> channelKindParts(String key) => (call('channel_kind_parts', {'key': key}) as Map).cast<String, dynamic>();

  /// Whether a channel of kind [key] may be a directory.
  static bool directoryOk(String key) => call('directory_ok', {'key': key}) as bool;

  /// What a channel's Permissions page changes: {key, label, help}.
  static List<Map<String, dynamic>> overrideChoices() => [for (final o in call('override_choices') as List) (o as Map).cast<String, dynamic>()];

  /// Where a webhook's or bridged author's post came from.
  static String webhookOrigin(String host, String? bridgedFrom) =>
      call('webhook_origin', {'host': host, 'bridged_from': bridgedFrom}) as String;

  // The pickers' lengths (guild_core::choices): each {secs, label}; a
  // [current] set elsewhere stays one.

  /// Time Out's lengths on a member.
  static List<Map<String, dynamic>> timeoutChoices() => _choices('timeout_choices');

  /// AutoMod's time-out lengths; secs null first: Off.
  static List<Map<String, dynamic>> automodTimeoutChoices(int? current) => _choices('automod_timeout_choices', {'current': current});

  /// Mute's lengths; secs null last: until turned back on.
  static List<Map<String, dynamic>> muteChoices() => _choices('mute_choices');

  /// Slowmode's lengths; secs 0 first: Off.
  static List<Map<String, dynamic>> slowmodeChoices(int current) => _choices('slowmode_choices', {'current': current});

  /// A 1:1 chat's disappearing timers; secs null first: Off.
  static List<Map<String, dynamic>> disappearingChoices(int? current) => _choices('disappearing_choices', {'current': current});

  static List<Map<String, dynamic>> _choices(String method, [Map<String, dynamic> args = const {}]) =>
      [for (final c in call(method, args) as List) (c as Map).cast<String, dynamic>()];

  /// The audit log's filter groups: {key, label}.
  static List<Map<String, dynamic>> auditGroups() => [for (final g in call('audit_groups') as List) (g as Map).cast<String, dynamic>()];

  /// update.json read: {enabled, link, publishers, developer, error}.
  static Map<String, dynamic> updateConfig(String text) => (call('update_config', {'text': text}) as Map).cast<String, dynamic>();

  /// What to show for core's [batch] of notifications (guild_core::notify_fold):
  /// {gone, shown, wake_at, state}: take down gone's tags, then show; pass
  /// the last fold's state back each time.
  /// [open]: the chat in front of the user, if the app is. [locked]: App
  /// lock has sigcord locked, and they say who, not what.
  static Map<String, dynamic> notifyFold(List<Map<String, dynamic>> batch, Map<String, dynamic> state,
          {String? open, DateTime? now, bool locked = false}) =>
      (call('notify_fold', {
        'batch': batch,
        'state': state,
        'open': open,
        'now': (now ?? DateTime.now()).millisecondsSinceEpoch,
        if (locked) 'locked': true,
      }) as Map)
          .cast<String, dynamic>();

  // App lock (guild-ffi/src/app_lock.rs, app_lock.dart): one for the
  // process, which the native code asks too.

  /// Opens it, reading its settings from [dir]; opened already, only how it
  /// stands. [fresh]: as a new start of the app (tests).
  static Map<String, dynamic> appLockStart(String? dir, {required String os, int sdk = 0, bool missed = false, bool fresh = false}) =>
      _ask('app_lock_start', {'dir': dir, 'os': os, 'sdk': sdk, if (missed) 'missed': true, if (fresh) 'fresh': true});

  /// [what] happened, or is wanted: {do: ...}. How it stands then. [now]:
  /// ms since the phone started, core's own clock without it.
  static Map<String, dynamic> appLock(Map<String, dynamic> what, {int? now}) => _ask('app_lock', {...what, if (now != null) 'now': now});

  /// Settings' rows, in core's words: {title, about, lock?, no_lock?, hide?, incognito?}.
  static Map<String, dynamic> appLockPage() => _ask('app_lock_page');

  /// What others won't see of a shared screen, with sigcord hidden.
  static String? appLockSharing() => call('app_lock_sharing') as String?;

  /// What's said outside the app while it's locked, or App lock is on:
  /// {message, map_title, map_body, widget_title, widget_body}.
  static Map<String, dynamic> get lockedWords => _once('app_lock_words');

  /// The notification for a notification's Reply that didn't go: {tag,
  /// title, body, group, server} (notify_fold::reply_failed).
  static Map<String, dynamic> replyFailed(String group, String? server, String why) =>
      (call('reply_failed', {'group': group, 'server': server, 'why': why}) as Map).cast<String, dynamic>();

  /// While the account's files can't be opened: the notification for a
  /// notification's Reply, with what was typed ([text]), a widget's Buzz's
  /// line, and the notification that nothing comes in
  /// (notify_fold::reply_unopened, unopened).
  static ({Map<String, dynamic> reply, String buzz, Map<String, dynamic> away}) unopened([String group = '', String? text]) {
    final r = call('unopened', {'group': group, 'text': text}) as Map;
    return (reply: (r['reply'] as Map).cast<String, dynamic>(), buzz: r['buzz'] as String, away: (r['away'] as Map).cast<String, dynamic>());
  }

  /// Core's limits for boxes, counters and buttons (guild_core::limits):
  /// {profile_name, profile_about, report_note, gif_page, listing_chars,
  /// listing_tags, form_value, webhook_name, poll_min_options,
  /// poll_max_options, forum_tags, onboarding_questions,
  /// onboarding_options, rules, rule_chars, nickname, custom_status, message_page,
  /// history_wait_secs, ring_members, quick_reactions}. Asked
  /// once: they don't change.
  static Map<String, dynamic> get limits => _once('limits');

  // Rules the apps each decided (guild-ffi's held.rs).

  /// What shows instead of the composer while we're timed out in [server]
  /// until [untilMs]: {title, body}.
  static Map<String, dynamic> timeoutGate(int untilMs, String server, {DateTime? now}) {
    final t = _times(untilMs, now);
    return (call('timeout_gate', {'until': t['at'], 'now': t['now'], 'clock24': t['clock24'], 'server': server}) as Map).cast<String, dynamic>();
  }

  /// Slowmode's note beside the composer ({text, tip, waiting, hint}), or
  /// null when it's off: [slowmode] seconds between messages, [left] till
  /// we may send, [exempt] when it doesn't hold us.
  static Map<String, dynamic>? slowmodeNote(int slowmode, int left, bool exempt) =>
      (call('slowmode_note', {'slowmode': slowmode, 'left': left < 0 ? 0 : left, 'exempt': exempt}) as Map?)?.cast<String, dynamic>();

  /// A menu's mute and notification rows for [place] ({kind, name?,
  /// note_to_self?, in_category?}; kind "server", "category", "dm",
  /// "group" or a channel's), from its setting ([level], [muted] and
  /// [untilMs], null: until turned back on): [{kind, label, note, lengths,
  /// levels, footnote}], kind "mute" (its page: lengths), "unmute" or
  /// "levels" (its page: levels).
  static List<Map<String, dynamic>> notifyMenu(Map<String, dynamic> place, {required String level, required bool muted, int? untilMs, DateTime? now}) {
    final n = (now ?? DateTime.now()).millisecondsSinceEpoch;
    return [
      for (final e in call('notify_menu', {
        'place': place,
        'level': level,
        'muted': muted,
        'until': untilMs == null ? null : _at(untilMs),
        'now': _at(n),
        'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
      }) as List)
        (e as Map).cast<String, dynamic>()
    ];
  }

  /// A category's key for its notification settings.
  static String categoryTarget(String server, String category) => call('category_target', {'server': server, 'category': category}) as String;

  /// The type a file named [name] is sent as ("video/mp4").
  static String typeOfName(String name) => call('type_of_name', {'name': name}) as String;

  /// The extension a file of type [mime] is named with, or null.
  static String? extOfType(String mime) => call('ext_of_type', {'mime': mime}) as String?;

  /// What a file of type [mime] that came without a name goes by, as photos
  /// and videos do: "photo.jpg".
  static String plainName(String mime) => call('plain_name', {'mime': mime}) as String;

  /// The extension a picked file goes up as a media post with, or null:
  /// it's neither a picture nor a video.
  static String? mediaPostExt(String path, String mime) => call('media_post_ext', {'path': path, 'mime': mime}) as String?;

  /// What to say when view-once media couldn't be opened ([code]: the
  /// refusal's, as NativeError has it).
  static String viewOnceFailed(String? code, String why) => call('view_once_failed', {'code': code, 'why': why}) as String;

  /// Whether starting a group chat's call with [members] (us included)
  /// rings them.
  static bool ringsMembers(int members) => call('rings_members', {'members': members}) as bool;

  /// Verify's words (guild_core::challenge): {text, not_asking, title,
  /// continue, not_now, demo}. Asked once.
  static String verify(String key) => _once('verify_words')[key] as String;

  /// What a check Signal took says, [sent] messages having gone again.
  static String verifyAnswered(int sent) => call('verify_answered', {'sent': sent}) as String;

  /// A check that didn't go through, and [why].
  static String verifyFailed(String why) => call('verify_failed', {'why': why}) as String;
  static String verifyNotShown(String why) => call('verify_not_shown', {'why': why}) as String;

  /// A custom status as one line ("🦉 on owl watch"), or null.
  static String? statusLine(String? text, String? emoji) => call('status_line', {'text': text, 'emoji': emoji}) as String?;

  /// When a new custom status clears: [choice] indexes my_presence's
  /// clear_after; null never.
  static int? statusClearAt(int choice, {DateTime? now}) {
    final n = (now ?? DateTime.now()).millisecondsSinceEpoch;
    return call('status_clear_at', {'choice': choice, 'now': _at(n), 'probes': _midnightProbes(n)}) as int?;
  }

  /// Message search's heading: "1 Result", "50+ Results".
  static String searchCount(int hits) => call('search_count', {'hits': hits}) as String;

  /// Whether an account's files are here, [db] its database: one whose move
  /// to encrypted files was cut short may have it under another name.
  static bool accountHere(String db) => call('account_here', {'db': db}) as bool;

  /// What an empty quick switcher says for [query].
  static String switchEmpty(String query) => call('switch_empty', {'query': query}) as String;

  /// The extension a picked file goes view-once with (its path's, its
  /// name's, or its type's), or null: only photos and videos go view-once.
  static String? viewOnceExt(String path, String name, String mime) =>
      call('view_once_ext', {'path': path, 'name': name, 'mime': mime}) as String?;

  /// A picture pasted into an edit of a message in [chat] (its channel
  /// view), or in [thread] (its thread view) when the edit is in a thread:
  /// an edit carries text only, so whether it waits in that composer to go
  /// as a new message ([stage]), and what to tell the person.
  /// With [files], that many files (picked or shared) rather than a picture.
  static ({bool stage, String notice}) editPaste(Map<String, dynamic>? chat, {Map<String, dynamic>? thread, int? files}) {
    final r = call('edit_paste', {
      'pasted': files == null ? 'picture' : {'files': files},
      'chat': chat,
      if (thread != null) 'thread': thread,
    }) as Map;
    return (stage: r['stage'] as bool, notice: r['notice'] as String);
  }

  /// Which of the files [adding] wait above a composer after [waiting]
  /// (each {path, name, size, mime}): their places in [adding], in order;
  /// why the rest don't (one already waiting, one over Signal's limit, more
  /// than ten); and how many more may wait after ([room]). Both apps stage
  /// by it (guild_core::staging).
  static ({List<int> take, String? notice, int room}) stageFiles(List<Map<String, dynamic>> waiting, List<Map<String, dynamic>> adding) {
    final r = call('stage_files', {'waiting': waiting, 'adding': adding}) as Map;
    return (take: [for (final i in r['take'] as List) (i as num).toInt()], notice: r['notice'] as String?, room: (r['room'] as num).toInt());
  }

  /// Whether what waits may go view-once: one photo or video, above a
  /// chat's composer ([thread]: a thread's, which sends none).
  static bool viewOnceOk(List<Map<String, dynamic>> waiting, {bool thread = false}) =>
      call('view_once_ok', {'waiting': waiting, 'thread': thread}) as bool;

  /// What to say of [failed] files a share or a picker couldn't bring in,
  /// or null for none.
  static String? filesUnread(int failed) => call('files_unread', {'failed': failed}) as String?;

  /// Why a picked or pasted file can't wait above the composer of [chat]
  /// (its channel view), or of [thread] (its thread view) when given; null
  /// if it can. Slowmode isn't a reason: it holds the send, not the files.
  static String? uploadRefusal(Map<String, dynamic>? chat, {Map<String, dynamic>? thread}) =>
      call('upload_refusal', {'chat': chat, if (thread != null) 'thread': thread}) as String?;

  /// Why a voice message can't be recorded there now; null if it can.
  /// Slowmode isn't a reason here either.
  static String? voiceRefusal(Map<String, dynamic>? chat, {Map<String, dynamic>? thread}) =>
      call('voice_refusal', {'chat': chat, if (thread != null) 'thread': thread}) as String?;

  /// Why a paste into the composer of [chat] (or of [thread], when given;
  /// into an edit over it, with [editing]) can't wait there, in the words
  /// a refused paste gets; null if it can. It never depends on what was
  /// pasted, so it's asked before the clipboard's picture is read: Android
  /// says "pasted from your clipboard" on every read.
  static String? pasteRefusal(Map<String, dynamic>? chat, {Map<String, dynamic>? thread, bool editing = false}) =>
      call('paste_refusal', {'chat': chat, if (thread != null) 'thread': thread, 'editing': editing}) as String?;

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

  /// The :query the composer's cursor is just after ([mentionQueryAt]'s
  /// offsets), with its suggestions' heading, or null.
  static ({int at, String query, String header})? emojiQueryAt(String text, int cursor, List<Map<String, dynamic>> picked) {
    if (cursor < 0) return null;
    final r = call('emoji_query_at', {'text': text, 'cursor': cursor, 'picked': picked}) as Map?;
    return r == null ? null : (at: r['at'] as int, query: r['query'] as String, header: r['header'] as String);
  }

  /// Whether [text] goes to run_command (a "/" command, +:emoji: or
  /// s/old/new) rather than out as a message: in a [reply], shortcuts don't.
  static bool typedRuns(String text, {required bool reply}) => call('typed_runs', {'text': text, 'reply': reply}) as bool;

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

  /// Delete Server's question for the server named [name]: title, body,
  /// label (above the box), expect (what's to be typed), wrong (under the
  /// box when it isn't), action, danger.
  static Map<String, dynamic> deleteServerConfirm(String name) => _ask('delete_server_confirm', {'name': name});

  /// Whether [typed] is what a type-to-confirm question [expect]s.
  static bool typedMatches(String expect, String typed) => call('typed_matches', {'expect': expect, 'typed': typed}) as bool;

  static Map<String, dynamic> endPollConfirm() => _ask('end_poll_confirm');

  static Map<String, dynamic> storiesOffConfirm() => _ask('stories_off_confirm');

  static Map<String, dynamic> hideStoryConfirm(String name) => _ask('hide_story_confirm', {'name': name});

  static Map<String, dynamic> deleteStoryConfirm() => _ask('delete_story_confirm');

  // Questions each app once asked alone, now both (guild_core::asks).
  static Map<String, dynamic> unbanConfirm(String name) => _ask('unban_confirm', {'name': name});

  static Map<String, dynamic> deleteThreadConfirm(String name) => _ask('delete_thread_confirm', {'name': name});

  static Map<String, dynamic> cancelEventConfirm(String name) => _ask('cancel_event_confirm', {'name': name});

  static Map<String, dynamic> deleteEventConfirm(String name) => _ask('delete_event_confirm', {'name': name});

  /// Call links' words that take nothing: {title, about, rename, delete, …}. Asked once.
  static Map<String, dynamic> get callLinkWords => _once('call_link_words');

  static Map<String, dynamic> deleteCallLinkConfirm(String name) => _ask('delete_call_link_confirm', {'name': name});

  /// Removing [name] from a call on our link: {title, body, remove, block}.
  static Map<String, dynamic> removeFromCallAsk(String name) => _ask('remove_from_call_ask', {'name': name});

  /// Those asking to join, in a line: "Ada would like to join".
  static String joinRequestsLine(List<String> names) => call('join_requests_line', {'names': names}) as String;

  static Map<String, dynamic> endStageConfirm() => _ask('end_stage_confirm');

  static Map<String, dynamic> resetInviteLinkConfirm() => _ask('reset_invite_link_confirm');

  static Map<String, dynamic> deleteInviteConfirm(String code) => _ask('delete_invite_confirm', {'code': code});

  static Map<String, dynamic> deleteWebhookConfirm(String name) => _ask('delete_webhook_confirm', {'name': name});

  /// A bot's ([name]'s) [commands] slash commands, removed from the server.
  static Map<String, dynamic> removeCommandsConfirm(String name, int commands) =>
      _ask('remove_commands_confirm', {'name': name, 'commands': commands});

  /// Stopping the follow of [source] into #[target].
  static Map<String, dynamic> stopFollowingConfirm(String source, String target) =>
      _ask('stop_following_confirm', {'source': source, 'target': target});

  /// Unfollowing the opt-in channel #[name].
  static Map<String, dynamic> unfollowChannelConfirm(String name) => _ask('unfollow_channel_confirm', {'name': name});

  /// Which of [targets] (share_targets') the share picker's search for
  /// [query] finds, in their order.
  static List<Map<String, dynamic>> shareMatching(List<Map<String, dynamic>> targets, String query) =>
      [for (final t in call('share_matching', {'targets': targets, 'query': query}) as List) (t as Map).cast<String, dynamic>()];

  /// A chat's photos, files and links: {title, end, loading, go_to,
  /// forward, tabs: [{id, name, empty}]}. Asked once.
  static Map<String, dynamic> get chatMediaWords => _once('chat_media_words');

  /// "12 KB · Ada · Today at 2:05 PM", a link's without the size.
  static String chatMediaLine(int? size, String author, int sentAt) =>
      call('chat_media_line', {'size': size, 'author': author, ..._times(sentAt, null)}) as String;

  /// "1280×720 · 1.3 MB · 2 of 5": under a picture that's open large
  /// ([bytes] 0: not known; [at] from 0).
  static String pictureLine((int, int)? size, int bytes, int at, int of) =>
      call('picture_line', {'size': size == null ? null : [size.$1, size.$2], 'bytes': bytes, 'at': at, 'of': of}) as String;

  /// "Used once · Expires Tomorrow at 9:00 AM": an invite's line and when
  /// it ends, if it does.
  static String inviteLine(String line, int? expiresAt) {
    final t = _times(expiresAt ?? 0, null);
    return call('invite_line', {'line': line, 'expires': expiresAt == null ? null : t['at'], 'now': t['now'], 'clock24': t['clock24']}) as String;
  }

  /// Under the Forward picker's list: how many chats are picked.
  static String forwardPicked(int n) => call('forward_picked', {'n': n}) as String;

  // Settings, Data and storage (guild_core::data_settings).

  /// {title, storage: {title, kinds, chats, nothing, no_files, loading,
  /// delete, delete_all, note}}. Asked once.
  static Map<String, dynamic> get dataWords => _once('data_words');

  /// On the button of a file that waits for a tap: "Download · 2.5 MB".
  static String downloadLabel(int size) => call('download_label', {'size': size < 0 ? 0 : size}) as String;

  /// How big the photos among [files] (as stageFiles') go, [picked]
  /// ("standard" or "high") marked: {title, note, value, choices: [{id,
  /// label, note, on}]}, or null with none among them.
  static Map<String, dynamic>? qualityChoice(List<Map<String, dynamic>> files, String picked) =>
      (call('quality_choice', {'files': files, 'picked': picked}) as Map?)?.cast<String, dynamic>();

  // A contact card being made (guild_core::share_contact).

  /// {menu, menu_note, pick, search, nobody, type_in, type_in_note, device,
  /// device_note, title, note, name, choose, number, email, preview, send,
  /// name_max, number_max, email_max}. Asked once.
  static Map<String, dynamic> get shareContactWords => _once('share_contact_words');

  /// The form for [draft]: {rows: [{kind, title, note, on}], preview,
  /// photo, refused}.
  static Map<String, dynamic> shareContactView(Map<String, dynamic> draft) => (call('share_contact_view', {'draft': draft}) as Map).cast<String, dynamic>();

  /// A draft of what the phone's own picker gave: {name, organization,
  /// numbers, emails, addresses}, each of the last three [{value, label}].
  static Map<String, dynamic> shareContactPicked(Map<String, dynamic> card) => (call('share_contact_picked', {'card': card}) as Map).cast<String, dynamic>();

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

  /// The call over the lock screen, from the call [state] (callState's),
  /// with the [people] (by ACI) and [places] (by group: {place, server})
  /// the app knows them by: {key, title, status, bad, ringing, buttons:
  /// [{id, label, on}], tick}, or null when there's no call to show.
  static Map<String, dynamic>? callScreen(Map<String, dynamic>? state,
          {Map<String, String> people = const {}, Map<String, Map<String, dynamic>> places = const {}, bool speaker = false, DateTime? now}) =>
      (call('call_screen', {
        'state': state,
        'names': {'people': people, 'places': places},
        'speaker': speaker,
        'now': (now ?? DateTime.now()).millisecondsSinceEpoch,
      }) as Map?)
          ?.cast<String, dynamic>();

  // Words both apps draw (guild_core::app_words).

  /// The composer's placeholder: "Message #general", "Message @Ada", a
  /// thread's or a voice channel's name alone. [kind]: a channel view's,
  /// or 'thread'.
  static String composerPlaceholder(String? kind, String? name, {bool noteToSelf = false}) =>
      call('composer_placeholder', {'kind': kind ?? '', 'name': name ?? '', 'note_to_self': noteToSelf}) as String;

  /// What to draw at step [at] of the way in (guild_core::entry), for what
  /// the phone knows.
  static Map<String, dynamic> entryScreen(String at, Map<String, dynamic> facts) =>
      (call('entry_screen', {'at': at, 'facts': facts}) as Map).cast<String, dynamic>();

  /// The step a linking `error`'s trouble leads to.
  static String entryAfter(String trouble) => call('entry_after', {'trouble': trouble}) as String;

  /// A picture that moves, from its phase [from] on.
  static Map<String, dynamic> entryScene(String scene, int from) => (call('entry_scene', {'scene': scene, 'from': from}) as Map).cast<String, dynamic>();

  /// Its colours, icons and step pictures.
  static Map<String, dynamic> get entryLook => (call('entry_look') as Map).cast<String, dynamic>();

  /// How long a code still works: {line, part, over, aloud}.
  static Map<String, dynamic> entryLeft(int until, int now) => (call('entry_left', {'until': until, 'now': now}) as Map).cast<String, dynamic>();

  /// {opens, getting_code, code, code_coming}: opens takes Signal to its
  /// linked devices. Asked once.
  static Map<String, dynamic> get entryWords => _once('entry_words');

  /// A code to send to Note to Self, saying until when it works.
  static String linkStamped(String url, int until) => call('link_stamped', {'url': url, 'until': until}) as String;

  /// {mark_read, mark_unread}, Discord's casing. Asked once.
  static Map<String, dynamic> get appWords => _once('app_words');

  /// A word of a chat's own screens (guild_core::chat_pages), by its page
  /// and its name there: `chat('gifs', 'load_more')`. A page is asked for
  /// once.
  static String chat(String page, String word) =>
      (_memo['chat_page $page'] ??= (call('chat_page', {'page': page}) as Map).cast<String, dynamic>())[word] as String;

  /// One of their lines with a name or a number in it, by core's name for
  /// it ("nth"). Kept: a row asks for its line each time it's drawn.
  static String chatLine(String line, [Map<String, Object?> parts = const {}]) =>
      _rows[['chat_line', line, ...parts.values].join('\u0000')] ??= call('chat_line', {...parts, 'line': line}) as String;

  /// "Replying to Ada", as spans: [{text, bold}].
  static List<Map<String, dynamic>> replying(String name) => _spans({'line': 'replying', 'name': name});

  /// The option of a bot's command being filled in: "city text — Where", its
  /// name bold.
  static List<Map<String, dynamic>> commandOption(String name, String kind, String about) =>
      _spans({'line': 'option', 'name': name, 'kind': kind, 'about': about});

  static List<Map<String, dynamic>> _spans(Map<String, Object?> line) => (call('chat_line', line) as List).cast<Map<String, dynamic>>();

  /// The words of a server's own screens (guild_core::server_words): a
  /// page's, by its key ("invites" → {copy_link, let_in, …}). Asked once.
  static Map<String, dynamic> serverWords(String page) =>
      _memo['server_words $page'] ??= (call('server_words', {'page': page}) as Map).cast<String, dynamic>();

  /// One of their lines with a name or a number in it, by core's name for
  /// it ("let_in"). Kept: a row asks for its line each time it's drawn.
  static String serverLine(String line, [Map<String, Object?> parts = const {}]) =>
      _rows[['server_line', line, ...parts.values].join('\u0000')] ??= call('server_line', {...parts, 'line': line}) as String;

  /// A form's or a question's button, where it says no more than this:
  /// cancel, close, save, save_changes, back or done (guild_core::button_words).
  static String button(String key) => _once('button_words')[key] as String;

  /// {short, full, licence, source, link_copied}: sigcord isn't Signal's,
  /// for the first screen, and what About says (guild_core::independence).
  /// Asked once.
  static Map<String, dynamic> get independence => _once('independence');

  /// {open, copy, copied}: what's offered of a link whose words aren't its
  /// address (guild_core::discord::link_words). Asked once.
  static Map<String, dynamic> get linkWords => _once('link_words');

  // What a screen reader says (guild_core::spoken).

  /// "Ada, 8:55 PM, are you coming?, 2 reactions, 👍 2": a message as the
  /// one thing it is, from its view's `spoken`. [shown]: with its spoilers.
  static String spokenMessage(Map<String, dynamic> msg, {bool shown = false, DateTime? now}) {
    final s = msg['spoken'] is Map ? msg['spoken'] as Map : const {};
    return call('spoken_message', {
      ..._times(msg['sent_at'] as int? ?? 0, now),
      'who': s['who'] ?? '',
      'said': (shown ? s['shown'] : null) ?? s['said'] ?? '',
    }) as String;
  }

  /// "👍, 2 reactions, yours".
  static String spokenReaction(Map<String, dynamic> r) => call('spoken_reaction', {
        'label': r['label'] ?? '',
        'count': r['count'] ?? 0,
        'mine': r['me'] == true || r['me_burst'] == true,
      }) as String;

  /// "Mentions, 3 unread": a name with a count drawn beside it, or the name
  /// alone at none.
  static String spokenUnread(String name, int n) => call('spoken_unread', {'name': name, 'n': n}) as String;

  /// "dark teal", for a swatch. [rgb]: any alpha is left out.
  static String spokenColor(int rgb) => call('spoken_color', {'rgb': rgb & 0xFFFFFF}) as String;

  /// "Ada, talking, camera on, muted".
  static String spokenInCall(String name,
          {bool talking = false, bool hand = false, bool presenting = false, bool video = false, bool muted = false, bool deafened = false}) =>
      call('spoken_in_call', {
        'person': {'name': name, 'talking': talking, 'hand': hand, 'presenting': presenting, 'video': video, 'muted': muted, 'deafened': deafened},
      }) as String;

  /// Which of the open chat's messages ([now], newest first) are said by
  /// themselves, as they come. [was]: its newest a moment ago.
  static List<String> spokenNews(String was, List<({String key, bool ours})> now) =>
      (call('spoken_news', {'was': was, 'now': [for (final m in now) {'key': m.key, 'ours': m.ours}]}) as List).cast<String>();

  /// "party parrot emoji".
  static String spokenEmoji(String name) => call('spoken_emoji', {'name': name}) as String;

  /// Names for what shows only a picture (guild_core::spoken::Words).
  static String spoken(String key) => _once('spoken_words')[key] as String;

  /// "React with 👍", "Profile of Ada": what a button or a reader's action
  /// does ([what]: guild_core::spoken::Does) to one thing.
  static String spokenDoes(String what, String to) => _does['$what $to'] ??= call('spoken_does', {'what': what, 'to': to}) as String;
  static final _does = _Memo<String>();

  // A 1:1 chat's, New Message's and a plain group's words
  // (guild_core::dm_words, new_message, plain_group).

  /// {block, unblock, delete_chat, view_safety_number, safety_number}.
  /// Asked once.
  static Map<String, dynamic> get dmWords => _once('dm_words');

  /// What stands in for the composer in a message request from [name],
  /// or a chat with [name] [blocked]: {title, body, buttons: [{id, label}]}.
  static Map<String, dynamic> chatGate(String name, {required bool blocked}) =>
      (call(blocked ? 'blocked_gate' : 'request_gate', {'name': name}) as Map).cast<String, dynamic>();

  /// Under the safety number with [name]: how to check it.
  static String safetyCompare(String name) => call('safety_compare', {'name': name}) as String;

  /// Over a chat whose safety number with [name] changed.
  static String safetyChanged(String name) => call('safety_changed', {'name': name}) as String;

  /// New Message's words: {open, title, intro, search, empty,
  /// not_in_contacts, username, hint, find, finding}. Asked once.
  static Map<String, dynamic> get newMessageWords => _once('new_message_words');

  /// A plain group's rows: {invite_people, copy_group_link, group_settings}.
  /// Asked once.
  static Map<String, dynamic> get plainGroupWords => _once('plain_group_words');

  /// New Group's and Introduce's words: {new_group, intro, search, empty,
  /// name, photo, change_photo, remove_photo, create, creating,
  /// open_existing, introduce_to, message, introduce, introducing, back}.
  /// Asked once.
  static Map<String, dynamic> get newGroupWords => _once('new_group_words');

  /// Introduce's title while whom to introduce [name] to is picked.
  static String introduceTitle(String name) => call('introduce_title', {'name': name}) as String;

  /// Core's icon for a chat of [kind] (a channel view's, or 'thread'),
  /// [locked] for a text channel only some may see: "text", "locked",
  /// "announcement", "forum", "media", "voice", "stage", "group", "dm",
  /// "thread" (lib/core_icons.dart draws it).
  static String channelIcon(String? kind, {bool locked = false}) =>
      _icons['$kind|$locked'] ??= call('channel_icon', {'kind': kind ?? '', 'locked': locked}) as String;
  static final _icons = <String, String>{};

  // A chat's words (guild_core::chat_words, gif_words, search).

  /// {add_reaction, reply, …, gifs: {save, remove, …}}: words that take
  /// nothing. Asked once.
  static Map<String, dynamic> get chatWords => _once('chat_words');

  /// The GIF favourites' words, from [chatWords].
  static Map<String, dynamic> get pickerWords => chatWords['picker'] as Map<String, dynamic>;

  /// What the catalog's category [key] is called.
  static String emojiCategory(String key) => _once('emoji_categories')[key] as String? ?? '';

  /// What went wrong, with a capital first, or with a full stop unless it
  /// has one: both as the language writes them.
  static String begun(String text) => call('begun', {'text': text}) as String;
  static String ended(String text) => call('ended', {'text': text}) as String;

  /// A heading of core's in capitals, where the language has any that read
  /// well so (never Dart's own toUpperCase).
  static String capitals(String text) => _rows['capitals\u0000$text'] ??= call('capitals', {'text': text}) as String;
  static Map<String, dynamic> get gifWords => (chatWords['gifs'] as Map).cast<String, dynamic>();

  /// "MEMBERS AND ROLES", or "MATCHING @AD" for what's typed after "@".
  static String mentionHeader(String query) => call('mention_header', {'query': query}) as String;

  /// The top of a chat: {title, body}.
  static Map<String, dynamic> chatWelcome(String? kind, String? name, {bool noteToSelf = false, bool locked = false}) =>
      (call('chat_welcome', {'kind': kind ?? '', 'name': name ?? '', 'note_to_self': noteToSelf, 'locked': locked}) as Map).cast<String, dynamic>();

  /// A reaction chip's tooltip, from the reaction's view: who, the super
  /// ones apart, and what official Signal shows for a custom emoji.
  static String reactionTip(Map<String, dynamic> r) => call('reaction_tip', {
        'users': r['users'] ?? const [],
        'burst_users': r['burst_users'] ?? const [],
        'label': r['label'] ?? '',
        'fallback': r['custom'] != null ? r['fallback'] : null,
      }) as String;

  /// Who reacted ({reactions}), voted ({poll}) or played it ({viewed}):
  /// {title, tabs: [{label, reaction?, count, spoken, rows}]}
  /// (people_sheet.dart).
  static Map<String, dynamic> peopleList(Map<String, dynamic> of) => (call('people_list', {'of': of}) as Map).cast<String, dynamic>();

  /// The composer's placeholder while files wait above it for a new message.
  static String waitingPlaceholder(bool viewOnce) => call('waiting_placeholder', {'view_once': viewOnce}) as String;

  /// A waiting picture's thumbnail, said aloud: "Open owl.png".
  static String openWaiting(String name) => call('open_waiting', {'name': name}) as String;

  /// The line under waiting files ([sizes] in bytes, 0 if unknown); [caption]:
  /// the box is for a new message, not an edit.
  static String waitingLine(List<int> sizes, {bool viewOnce = false, bool caption = true}) =>
      call('waiting_line', {'sizes': sizes, 'view_once': viewOnce, 'caption': caption}) as String;

  /// "Search Night Owls", or "Search Signal" with no [server].
  static String searchPlaceholder(String? server) => call('search_placeholder', {'server': server}) as String;

  /// "Searches Night Owls.", where a search looks.
  static String searchScopeNote(String? server) => call('search_scope_note', {'server': server}) as String;

  /// A message's Save row for its [n]th GIF (from 1) of [of].
  static String gifSaveLabel(int n, int of) => call('gif_save_label', {'n': n, 'of': of}) as String;

  /// How to fill an empty favourites tab, on a phone.
  static String gifsNoneYetNote() => call('gifs_none_yet_note', {'touch': true}) as String;

  // Threads', forums', events', the rules gate's and a stage's words, a
  // chat's call button and AutoMod's notice (thread_words, forum_words,
  // event_rules, rules_words, stage_words, automod_notice).

  /// The thread menus' words and the empty threads list's. Asked once.
  static Map<String, dynamic> get threadWords => _once('thread_words');

  /// Over a thread's replies: "No replies yet. Start the conversation.", "3 messages".
  static String threadPanelLine(int count) => call('thread_panel_line', {'count': count}) as String;

  /// The threads list's parts: [{title, rows}], rows the places in [archived]'s list.
  static List<Map<String, dynamic>> threadSections(List<bool> archived) =>
      [for (final s in call('thread_sections', {'archived': archived}) as List) (s as Map).cast<String, dynamic>()];

  /// What closes a thread's composer: {text, action?: {id, label}}, or
  /// null. [sending]: a post of ours not yet a thread, whether it has gone.
  static Map<String, dynamic>? threadGate({bool archived = false, bool? sending, bool mustAgree = false, bool canManage = false}) =>
      (call('thread_gate', {'archived': archived, 'sending': sending, 'must_agree': mustAgree, 'can_manage': canManage}) as Map?)
          ?.cast<String, dynamic>();

  /// {new_post, archived, not_media}. Asked once.
  static Map<String, dynamic> get forumWords => _once('forum_words');

  /// A post's {replies, line}: "3 replies", "Ada · Today at 2:05 PM".
  static Map<String, dynamic> forumPostWords(int count, String by, int? lastAt, {DateTime? now}) => (call('forum_post_words', {
        'count': count,
        'by': by,
        'at': lastAt == null || lastAt <= 0 ? null : _at(lastAt),
        'now': _at((now ?? DateTime.now()).millisecondsSinceEpoch),
        'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
      }) as Map)
          .cast<String, dynamic>();

  /// The places in [posts] (each post's tags) a filter on [picked] shows.
  static List<int> forumShown(List<List<String>> posts, List<String> forumTags, Iterable<String> picked) =>
      (call('forum_shown', {'posts': posts, 'forum_tags': forumTags, 'picked': picked.toList()}) as List).cast<int>();

  /// An empty forum's {title, body}: [any], a filter hid its posts.
  static Map<String, dynamic> forumEmpty({required bool any, bool media = false}) =>
      (call('forum_empty', {'any': any, 'media': media}) as Map).cast<String, dynamic>();

  /// New Post's form in [channel].
  static Map<String, dynamic> forumPostForm(String channel, {bool media = false}) =>
      (call('forum_post_form', {'channel': channel, 'media': media}) as Map).cast<String, dynamic>();

  /// Why New Post can't go, or null.
  static String? forumPostProblem(String title, {bool media = false, bool hasFile = false}) =>
      call('forum_post_problem', {'title': title, 'media': media, 'has_file': hasFile}) as String?;

  /// A media post's title from its file's [name].
  static String forumTitleFromFile(String name) => call('forum_title_from_file', {'name': name}) as String;

  /// The rules gate's words for [server]: {read_rules, bar_title, bar_text,
  /// sheet_title, must, agreed, empty, agree, not_now, close}.
  static Map<String, dynamic> rulesWords(String server) => (call('rules_words', {'server': server}) as Map).cast<String, dynamic>();

  /// {end_stage, raise_hand, lower_hand, audience_note, leave, options}. Asked once.
  static Map<String, dynamic> get stageWords => _once('stage_words');

  /// A stage's {speakers, audience, empty}.
  static Map<String, dynamic> stageLines(int speakers, int audience, {int hands = 0, bool moderator = false}) =>
      (call('stage_lines', {'speakers': speakers, 'audience': audience, 'hands': hands, 'moderator': moderator}) as Map).cast<String, dynamic>();

  /// Someone on a stage: {line, move}.
  static Map<String, dynamic> stagePerson({required bool speaking, bool hand = false, bool me = false}) =>
      (call('stage_person', {'speaking': speaking, 'hand': hand, 'me': me}) as Map).cast<String, dynamic>();

  /// A chat's call button: {label, tip, green, action} (start, join, open, none).
  static Map<String, dynamic> callButton(String kind, String name, {bool here = false, int people = 0, bool busy = false}) =>
      (call('call_button', {'kind': kind, 'name': name, 'here': here, 'people': people, 'busy': busy}) as Map).cast<String, dynamic>();

  /// AutoMod's notice once saved: "AutoMod blocks 3 words."
  static String automodSaved({int lists = 0, int words = 0, bool spam = false, int? mentionLimit}) =>
      call('automod_saved', {'lists': lists, 'words': words, 'spam': spam, 'mention_limit': mentionLimit}) as String;

  /// The events list's, cards' and form's words. Asked once.
  static Map<String, dynamic> get eventWords => _once('event_words');

  /// The events list's {line, empty}.
  static Map<String, dynamic> eventListLines(int upcoming, {bool canCreate = false}) =>
      (call('event_list_lines', {'upcoming': upcoming, 'can_create': canCreate}) as Map).cast<String, dynamic>();

  /// An event card's {interested (or null), created_by, place}.
  static Map<String, dynamic> eventCardLines(
          {int interested = 0, required String creator, String place = '', int? end, bool over = false, DateTime? now}) =>
      (call('event_card_lines', {
        'interested': interested,
        'creator': creator,
        'place': place,
        'end': end == null ? null : _at(end),
        'over': over,
        'now': _at((now ?? DateTime.now()).millisecondsSinceEpoch),
        'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
      }) as Map)
          .cast<String, dynamic>();

  // The menus', the report form's and the settings pages' words
  // (guild-ffi's admin_words.rs).

  /// A channel's, category's and member's menus and the member list's
  /// crown: {edit_channel, delete_channel, edit_category, create_channel,
  /// server_owner, …}, Discord's casing. Asked once.
  static Map<String, dynamic> get menuWords => _once('menu_words');

  /// "Timed out until Today at 2:05 PM", or null once [untilMs] is past.
  static String? timedOutLine(int untilMs, {DateTime? now}) {
    final t = _times(untilMs, now);
    return call('timed_out_line', {'until': t['at'], 'now': t['now'], 'clock24': t['clock24']}) as String?;
  }

  /// "Until Today at 2:05 PM": under a time out in the audit log.
  static String auditUntil(int untilMs) {
    final t = _times(untilMs, null);
    return call('audit_until', {'until': t['at'], 'now': t['now'], 'clock24': t['clock24']}) as String;
  }

  /// Whether a member's menu lists the bots' user commands.
  static bool memberApps({required bool inServer, required bool canSend}) =>
      call('member_apps', {'in_server': inServer, 'can_send': canSend}) as bool;

  /// The report form's words: {report_message, report, why, note_label,
  /// note_hint, send}. Asked once.
  static Map<String, dynamic> get reportWords => _once('report_words');

  /// Over a server's reports: who sees them.
  static String reportsAbout({required bool moderator, required String server}) =>
      call('reports_about', {'moderator': moderator, 'server': server}) as String;

  /// A server settings page's name by its key ("rules": "Rules Screening").
  static String page(String key) => (_memo['server_pages'] ??= {
        for (final p in call('server_pages') as List) (p as Map)['key'] as String: p['label'] as String,
      })[key] as String? ??
      '';

  /// The audit log's {title, all, empty, empty_filtered}. Asked once.
  static Map<String, dynamic> get auditLogWords => _once('audit_log_words');

  // Servers and folders on the rail (guild_core::server_folders).

  /// The rows that arrange [item] ({server: id} or {folder: id}), for its
  /// menu: [{kind: "op" | "mark_read" | "settings" | "into", label, op?,
  /// rows?, danger?}], [rail] as `rail` gives it.
  static List<Map<String, dynamic>> railMenu(List<Map<String, dynamic>> rail, Map<String, dynamic> item) =>
      (call('rail_menu', {'rail': rail, 'item': item}) as List).cast<Map<String, dynamic>>();

  /// What dropping [item] on [target] does, [y] of the way down it (0 to
  /// 1): "before", "after", "on", or null where it can't go.
  static String? dropSide(List<Map<String, dynamic>> rail, Map<String, dynamic> item, Map<String, dynamic> target, double y) =>
      call('drop_side', {'rail': rail, 'item': item, 'target': target, 'y': y}) as String?;

  // Chat colours and wallpapers (guild_core::chat_style).

  /// {title, note, menu}: what leads to a chat's color and wallpaper.
  static Map<String, dynamic> get chatStyleWords => _once('chat_style_words');

  /// The editor of a colour of one's own, for [draft] as it is
  /// (guild_core::chat_style::custom).
  static Map<String, dynamic> colorEditor(Map<String, dynamic> draft) => (call('color_editor', {'draft': draft}) as Map).cast<String, dynamic>();

  /// [ink] as it can be read on a wallpaper whose hardest spot is [ground].
  static int readableInk(int ink, Map<String, dynamic> ground) => call('readable_ink', {'ink': ink, 'ground': ground}) as int;

  /// A service's own colour as its mark stands out in it, on a wallpaper
  /// ([ground], as above) or the theme's own pane (chat_style.dart's [theme]).
  static int markInk(int ink, {Map<String, dynamic>? ground, Map<String, dynamic>? theme}) =>
      call('mark_ink', {'ink': ink, if (ground != null) 'ground': ground else 'theme': theme}) as int;

  // Messages to go later (guild_core::scheduled).

  /// {schedule, pick, title, see_all, schedule_send, editing, reschedule,
  /// save, none, delete (a Confirm), note}; [runs]:
  /// "phone" while we stay connected closed, else "open", or "unreminded"
  /// with our notifications off (laterRuns).
  static Map<String, dynamic> scheduleWords(String runs) => (call('schedule_words', {'runs': runs}) as Map).cast<String, dynamic>();

  /// The times on offer, soonest first: [{at, label, night}].
  static List<Map<String, dynamic>> scheduleOffers({DateTime? now}) {
    final n = _at((now ?? DateTime.now()).millisecondsSinceEpoch);
    return (call('schedule_offers', {
      'now': n,
      'probes': [for (final ms in call('schedule_probes', {'now': n}) as List) _at(ms as int)],
      'clock24': PlatformDispatcher.instance.alwaysUse24HourFormat,
    }) as List)
        .cast<Map<String, dynamic>>();
  }

  /// "Tonight at 9:00 PM", "Mon, Dec 28 at 8:00 AM": when one goes.
  static String scheduleLabel(int ms, {DateTime? now}) => call('schedule_label', _times(ms, now)) as String;

  /// Where the date and time picker opens (ms).
  static int scheduleFirstPick({DateTime? now}) => call('schedule_first_pick', {'now': (now ?? DateTime.now()).millisecondsSinceEpoch}) as int;

  /// Why it can't be scheduled for [due] (ms), or null: it can.
  static String? scheduleRefusal(int due, {DateTime? now}) =>
      call('schedule_refusal', {'now': (now ?? DateTime.now()).millisecondsSinceEpoch, 'due': due}) as String?;
}

/// Answers kept for a list's rebuilds (an avatar's colour and letters
/// never change for a seed), up to a bound.
class _Memo<T> {
  final _m = <String, T>{};
  T? operator [](String k) => _m[k];
  void clear() => _m.clear();
  void operator []=(String k, T v) {
    if (_m.length >= 4096) _m.clear();
    _m[k] = v;
  }
}
