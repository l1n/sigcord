//! Logic in the phone's Dart, reviewed (see docs/design/shared-logic.md).
//! Logic lives once, in core; Dart draws. This reads mobile/app/lib and
//! fails on a Dart function shaped like logic (ranking, sorting, matching,
//! formatting, parsing, words, permission predicates), or a list sorted in
//! Dart, that isn't in the lists below with a reason. So a new copy of
//! core's logic can't land unnoticed: move it into core and call it
//! (lib/pure.dart for a pure helper, a field on a view for the rest), or
//! add it here saying why it stays. The reasons double as the backlog.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Dart functions shaped like logic, as "file name" (the file under lib/),
/// with why each is in Dart. The reasons:
/// - "draws": a widget's own drawing, layout or input, with no rule core has.
/// - "platform": the phone's OS, files or plugins.
/// - "phone-only": a phone feature with no core or desktop counterpart.
/// - "vectored": a copy of core's (or the desktop's) logic, checked by
///   crates/guild-core/tests/vectors (vectors_test.dart), until it moves.
/// - "B2".."B7": a copy of logic that differs, or will, and the batch in
///   docs/design/shared-logic.md that moves it into core.
const DART_LOGIC: &[(&str, &str)] = &[
    ("admin.dart _isGif", "phone-only: picks how to convert a picked emoji file; core checks what's uploaded"),
    ("admin.dart _isPng", "phone-only: picks how to convert a picked emoji file; core checks what's uploaded"),
    ("admin.dart _isWebp", "phone-only: picks how to convert a picked emoji file; core checks what's uploaded"),
    ("admin.dart _search", "draws: asks core (invite_candidates)"),
    ("admin.dart _sheetTitle", "draws: a sheet's title"),
    ("admin.dart roleLabel", "draws: a role's chip"),
    ("app_lock.dart _shutWords", "draws: core's words (Pure.start), and the same in English for a lock screen core can't be reached for"),
    ("attachments.dart isImage", "phone-only: a picked file's thumbnail before it's sent; a message's files draw by core's kind"),
    ("attachments.dart isImageType", "draws: which bytes Flutter decodes as they are (picked files, the viewer's saves); a message's files draw by core's kind"),
    ("attachments.dart isSendingFile", "draws: reads core's sending: id prefix"),
    ("attachments.dart shareText", "platform: the system share sheet"),
    ("call_links.dart change", "draws: core says what to ask (call_links start) and takes the answer in (done); the phone's RingRTC asks in between"),
    ("call_links.dart list", "draws: asks core (call_links list)"),
    ("call_links.dart read", "draws: the phone's RingRTC asks, core takes the answer in (call_links read)"),
    ("call_requests.dart askRemoveFromCall", "draws: core's question (Pure.removeFromCallAsk) in a dialog"),
    ("call_requests.dart askingLine", "draws: asks core (Pure.joinRequestsLine) for the call state's requests, with names"),
    ("call_ui.dart _canSend", "draws: core's can_send_video (the call state), once the call's connected"),
    ("calls.dart askLink", "platform: this phone's RingRTC asks Signal's call server; core makes the question and reads the answer"),
    ("calls.dart canRemove", "draws: the call state has requests only for the link's admin; core checks each removal (Session::can_remove)"),
    ("calls.dart canDeafen", "platform: whether this phone's call engine can deafen"),
    ("calls.dart canShareScreen", "platform: screen sharing on this OS"),
    ("calls.dart canVideoReact", "draws: asks core (Pure.videoReact)"),
    ("calls.dart endWords", "draws: asks core (Pure.callEndWords) for the call state's ended call, with a name"),
    ("calls.dart canSendVideo", "draws: reads the call state's can_send_video"),
    ("calls.dart isCallChannel", "draws: reads a channel view's kind"),
    ("calls.dart isSound", "draws: a soundboard entry core listed"),
    ("calls.dart groupStatus", "draws: reads the call state's status"),
    ("chat_style_shots.dart _toQuestion", "draws: scrolls the demo to one message for pictures of wallpapers, the one the desktop's are taken at; in no released app"),
    ("composer_lists.dart commandUnfinished", "draws: asks core (command_hint) and shows its words"),
    ("copied.dart appConfirmsCopy", "platform: this phone's OS and Android level, for core's rule (Pure.appConfirmsCopy)"),
    ("copied.dart copyText", "platform: the clipboard; whether to say so is core's (Pure.appConfirmsCopy)"),
    ("debug_log.dart parseDeveloper", "draws: asks core (Pure.updateConfig)"),
    ("downloads.dart changed", "draws: forgets core's answers (file_comes) when core says they changed, so each is asked again"),
    ("downloads.dart deleted", "platform: core deleted the files; this drops the pictures and the copies made of them for other apps"),
    ("emoji.dart insertText", "draws: what a picked emoji puts in the composer"),
    ("emoji.dart searchEmoji", "draws: asks core (emoji.search)"),
    ("expressions.dart _search", "draws: asks core (emoji.search, search_stickers)"),
    ("expressions.dart _searchBox", "draws: the panel's search box"),
    ("expressions.dart _searchFocus", "draws: tells the dock the search box has the keyboard"),
    ("expressions.dart search", "draws: opens and closes the search box"),
    ("friend_map.dart _buzzBeside", "draws: the button, where core says can_buzz"),
    ("friend_map.dart _pickWords", "draws: reads core's words for choosing whom to share with from the view"),
    ("friend_map.dart _stickerWords", "draws: reads core's sticker words from the view"),
    ("invites.dart inviteModeLine", "draws: core's mode label and InviteStatus line"),
    ("invites.dart inviteStatusLine", "draws: core's InviteStatus line and its when_label"),
    ("jump.dart _toLine", "draws: scrolls to the NEW line, as a chat opens at it"),
    ("jump.dart presentLabel", "draws: the scroll position's Jump to present words"),
    ("jump.dart toNewLine", "draws: scrolls to the NEW line"),
    ("location_disclosure.dart backgroundLocationSentence", "draws: core's words (Pure.chat), named since Play's declaration quotes them"),
    ("map_host.dart pickArt", "draws: opens the emoji and sticker panel, and hands what it gave to core as an Art"),
    ("map_stickers.dart showPutSticker", "draws: opens the sheet; core has the shelf, the words and the rules"),
    ("messages.dart _onText", "draws: redraws as the composer or its lists change"),
    ("move_in.dart notTakenWords", "phone-only: Android's move from the old package, whose words are all in Dart (lib/move*.dart); core has no part in it"),
    ("notify.dart _onLock", "draws: asks core again (its fold hushes what's up, Pure.notifyFold) and takes down what the phone put up itself"),
    ("onboarding.dart _valid", "draws: the form's Save button; core checks the questions"),
    ("player.dart timeLine", "draws: a position and a length, each in core's clock (Pure.clock)"),
    ("profiles.dart statusLine", "draws: asks core (Pure.statusLine) for a member's"),
    ("reply_bar.dart inALine", "draws: reads a message's `line`, or its `body` where that's what stands for it (core leaves `line` out)"),
    ("sending.dart of", "draws: the tile's callback for one of core's offers (send_offers), by its name"),
    ("sending.dart offersOf", "draws: reads core's offers for an unsent message (send_offers)"),
    ("special.dart specialSummary", "draws: reads core's summary"),
    ("store.dart canManage", "draws: reads the tree's can_manage"),
    ("store.dart eventsSummary", "draws: asks core (events_summary)"),
    ("store.dart hasOnboarding", "draws: reads the onboarding view"),
    ("store.dart isDm", "draws: reads a channel view's kind"),
    ("store.dart isHome", "draws: which server is open"),
    ("store.dart isOwner", "draws: reads the tree's is_owner"),
    ("store.dart isVoiceGroup", "draws: reads channel views' kinds"),
    ("store.dart search", "draws: asks core (search)"),
    ("theme.dart mentionText", "draws: a palette colour"),
    ("trays.dart _canStart", "draws: the drawers' drag"),
    ("trays.dart isDrawerOpen", "draws: the drawers' state"),
    ("trays.dart isEndDrawerOpen", "draws: the drawers' state"),
    ("updates.dart canInstall", "platform: Android's Install unknown apps"),
];

/// Files that sort a list in Dart, how many times, and why.
const DART_SORTS: &[(&str, usize, &str)] = &[
    ("backups.dart", 1, "platform: the backup files in the phone's own storage, newest first; the desktop saves where it's told and keeps none"),
    ("call_ui.dart", 1, "a voice channel's peeked people, speakers first (the call's own order is core's stage_order)"),
    ("jump.dart", 1, "rows by their distance from the top edge, to keep the scroll position"),
    ("map_cells.dart", 1, "draws: which squares of the map's ground are made into pictures first, the middle of the screen before its edges"),
    ("mention_field.dart", 3, "draws: the box's picked mention ranges and drawing cuts, by position in the text; who to offer and the encoding are core's (mention_candidates, mention_encode)"),
    ("player.dart", 1, "the playing video first, to keep it loaded"),
    ("sticker_perf.dart", 2, "frame times, for percentiles in a performance test"),
];

/// Names shaped like logic: a verb that ranks, matches or reads text, a
/// permission or state predicate, or a noun for words shown to people.
fn logic_shaped(name: &str) -> bool {
    let n = name.trim_start_matches('_');
    let word = |w: &str| n.strip_prefix(w).is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_uppercase()));
    const VERBS: &[&str] = &["search", "rank", "sort", "filter", "match", "matches", "format", "parse", "normalise", "normalize", "valid", "validate", "classify"];
    const PREDICATES: &[&str] = &["can", "is", "has", "should", "may"];
    const NOUNS: &[&str] = &["Label", "Labels", "Words", "Line", "Text", "Summary", "Reason", "Order", "Rule", "Clock", "Title"];
    VERBS.iter().any(|v| word(v))
        || PREDICATES.iter().any(|p| n.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_uppercase())))
        || NOUNS.iter().any(|s| n.ends_with(s) && n.len() > s.len())
}

/// A doc comment that says the function copies core's (or the desktop's).
fn says_copy(doc: &str) -> bool {
    let d = doc.to_lowercase();
    ["as the core", "core's", "guild-core's", "as guild-core", "as the desktop", "the desktop's"].iter().any(|k| d.contains(k))
}

const KEYWORDS: &[&str] = &[
    "return", "if", "else", "for", "while", "switch", "case", "final", "var", "const", "await", "throw", "new", "yield", "late", "assert", "do", "try", "catch", "on",
    "in", "is", "as", "import", "export", "part", "class", "enum", "extension", "mixin", "typedef", "with", "implements", "extends", "super", "this",
];

/// The type at the start of `s` ("Json", "List<Json>?", "(int, int?)"),
/// and the rest.
fn take_type(s: &str) -> Option<(&str, &str)> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut depth = 0i32;
    if b.first() == Some(&b'(') {
        // A record type.
        for (k, c) in s.char_indices() {
            match c {
                '(' | '<' => depth += 1,
                ')' | '>' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                i = k + 1;
                break;
            }
        }
        if depth != 0 {
            return None;
        }
    } else {
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') {
            i += 1;
        }
        if i == 0 {
            return None;
        }
        if b.get(i) == Some(&b'<') {
            for (k, c) in s[i..].char_indices() {
                match c {
                    '<' | '(' => depth += 1,
                    '>' | ')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    i += k + 1;
                    break;
                }
            }
            if depth != 0 {
                return None;
            }
        }
        // A function type's own parameters ("void Function(int)").
        if s[..i].ends_with("Function") && b.get(i) == Some(&b'(') {
            return None;
        }
    }
    if b.get(i) == Some(&b'?') {
        i += 1;
    }
    Some((&s[..i], &s[i..]))
}

/// The function or getter a line declares, if it does.
fn declared(line: &str) -> Option<String> {
    let mut t = line.trim_start();
    for m in ["static ", "external ", "@override "] {
        t = t.strip_prefix(m).unwrap_or(t);
    }
    let (ty, rest) = take_type(t)?;
    if KEYWORDS.contains(&ty.trim_end_matches('?')) || ty.contains('.') {
        return None;
    }
    let rest = rest.strip_prefix(' ')?;
    let (getter, rest) = match rest.strip_prefix("get ") {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if name.is_empty() || KEYWORDS.contains(&name.as_str()) || name == "operator" {
        return None;
    }
    let after = rest[name.len()..].trim_start();
    let ok = if getter { after.starts_with("=>") || after.starts_with('{') } else { after.starts_with('(') || after.starts_with('<') };
    ok.then_some(name)
}

fn dart_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            dart_files(&p, out);
        // The pure door: its functions are core's, called.
        } else if p.extension().is_some_and(|x| x == "dart") && !p.ends_with("pure.dart") {
            out.push(p);
        }
    }
}

/// Code with its comments' text cut (strings stay: a sort in a string is rare).
fn code_of(line: &str) -> &str {
    line.find("//").map_or(line, |i| &line[..i])
}

struct Scan {
    /// "file name" -> why it was picked up (its shape, or its doc comment).
    logic: BTreeMap<String, &'static str>,
    sorts: BTreeMap<String, usize>,
    names: BTreeSet<String>,
}

fn scan() -> Scan {
    let lib = PathBuf::from(format!("{}/../../app/lib", std::env::var("CARGO_MANIFEST_DIR").unwrap()));
    let mut files = vec![];
    dart_files(&lib, &mut files);
    files.sort();
    let mut s = Scan { logic: BTreeMap::new(), sorts: BTreeMap::new(), names: BTreeSet::new() };
    for f in files {
        let rel = f.strip_prefix(&lib).unwrap().to_string_lossy().replace('\\', "/");
        let src = std::fs::read_to_string(&f).unwrap();
        let mut doc = String::new();
        let mut sorts = 0;
        let mut overrides = false;
        // The blocks we're in: a class's (true) or code's. Only what a
        // file or a class declares counts, not a function's local helpers.
        let mut blocks: Vec<bool> = vec![];
        for line in src.lines() {
            let t = line.trim_start();
            if let Some(d) = t.strip_prefix("///") {
                doc.push_str(d);
                doc.push(' ');
                continue;
            }
            if t.starts_with("//") {
                continue;
            }
            if t.starts_with('@') {
                overrides |= t.starts_with("@override");
                continue;
            }
            let code = code_of(line);
            sorts += code.matches(".sort(").count();
            let class = ["class ", "abstract class ", "sealed class ", "final class ", "base class ", "mixin ", "enum ", "extension "].iter().find_map(|k| t.strip_prefix(k));
            if let Some(c) = class {
                s.names.insert(format!("{rel} {}", c.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap()));
            }
            if blocks.iter().all(|c| *c) && !overrides {
                if let Some(name) = declared(code) {
                    s.names.insert(format!("{rel} {name}"));
                    if logic_shaped(&name) {
                        s.logic.insert(format!("{rel} {name}"), "shaped like logic");
                    } else if says_copy(&doc) {
                        s.logic.insert(format!("{rel} {name}"), "its doc comment says it copies core or the desktop");
                    }
                }
            }
            for c in code.chars() {
                match c {
                    '{' => blocks.push(class.is_some()),
                    '}' => {
                        blocks.pop();
                    }
                    _ => {}
                }
            }
            doc.clear();
            overrides = false;
        }
        if sorts > 0 {
            s.sorts.insert(rel, sorts);
        }
    }
    s
}

#[test]
fn the_scan_reads_dart() {
    assert_eq!(declared("String formatSize(int bytes) {").as_deref(), Some("formatSize"));
    assert_eq!(declared("  static String sizeText(int bytes) => x;").as_deref(), Some("sizeText"));
    assert_eq!(declared("(int, int?) storyTextAndFill(TextBg mode, int color) => switch (mode) {").as_deref(), Some("storyTextAndFill"));
    assert_eq!(declared("  List<Map<String, dynamic>> get chats => x;").as_deref(), Some("chats"));
    assert_eq!(declared("  DateTime? get timedOutUntil {").as_deref(), Some("timedOutUntil"));
    assert_eq!(declared("Future<void> showEvents(BuildContext context, GuildStore store) =>").as_deref(), Some("showEvents"));
    assert_eq!(declared("    return formatSize(n);"), None);
    assert_eq!(declared("    final x = parse(y);"), None);
    assert_eq!(declared("    await store.parse(y);"), None);
    assert_eq!(declared("    if (isLink(x)) {"), None);
    assert_eq!(declared("  final void Function(int) onTap;"), None);
    assert_eq!(declared("    setState(() => x = 1);"), None);
    assert!(logic_shaped("formatSize") && logic_shaped("_rankMembers") && logic_shaped("canKick") && logic_shaped("sendingLabel"));
    assert!(logic_shaped("inCommonSummary") && logic_shaped("isUpdateGroup") && logic_shaped("selectRule"));
    assert!(!logic_shaped("build") && !logic_shaped("island") && !logic_shaped("Text") && !logic_shaped("canvas") && !logic_shaped("formation"));
    assert!(says_copy("The core's summary words (engine/in_common.rs).") && !says_copy("A stable colour."));
    let s = scan();
    assert!(s.logic.contains_key("emoji.dart searchEmoji") && s.logic.contains_key("updates.dart canInstall"), "{:?}", s.logic.keys().take(5).collect::<Vec<_>>());
}

#[test]
fn dart_logic_is_reviewed() {
    let s = scan();
    let listed: BTreeMap<&str, &str> = DART_LOGIC.iter().copied().collect();
    assert_eq!(listed.len(), DART_LOGIC.len(), "a function listed twice");
    let new: Vec<String> = s.logic.iter().filter(|(k, _)| !listed.contains_key(k.as_str())).map(|(k, why)| format!("{k} ({why})")).collect();
    assert!(
        new.is_empty(),
        "logic in Dart that isn't reviewed: move it into core and call it (lib/pure.dart, or a field on a view), or add it to DART_LOGIC in {} saying why it stays (docs/design/shared-logic.md):\n  {}",
        file!(),
        new.join("\n  ")
    );
    let stale: Vec<&&str> = listed.keys().filter(|k| !s.names.contains(**k)).collect();
    assert!(stale.is_empty(), "no such Dart function any more: take it out of DART_LOGIC: {stale:?}");
    for (k, why) in DART_LOGIC {
        assert!(why.len() >= 5, "{k}: say why");
    }

    let mut sorts_listed = BTreeMap::new();
    for (f, n, why) in DART_SORTS {
        assert!(why.len() >= 5, "{f}: say why");
        sorts_listed.insert(f.to_string(), *n);
    }
    let changed: Vec<String> = s
        .sorts
        .iter()
        .filter(|(f, n)| sorts_listed.get(*f) != Some(n))
        .map(|(f, n)| format!("{f}: {n} (listed: {})", sorts_listed.get(f).map_or("none".into(), |n| n.to_string())))
        .chain(sorts_listed.keys().filter(|f| !s.sorts.contains_key(*f)).map(|f| format!("{f}: 0 (listed)")))
        .collect();
    assert!(
        changed.is_empty(),
        "lists sorted in Dart changed: core's views come in their order, so a sort here is usually a second opinion. Use core's, or update DART_SORTS saying why:\n  {}",
        changed.join("\n  ")
    );
}

/// Each Dart copy a vector file names still exists, so the vectors keep
/// checking what the app runs.
#[test]
fn vectored_copies_exist() {
    let s = scan();
    let dir = format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    for f in std::fs::read_dir(dir).unwrap() {
        let p = f.unwrap().path();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let Some(dart) = v["dart"].as_str() else { continue };
        // "attachments.dart formatSize", or "sending.dart a, b, c", or two files.
        for part in dart.split(", ").collect::<Vec<_>>().chunk_by(|_, b| !b.contains(".dart ")) {
            let (file, first) = part[0].split_once(' ').unwrap();
            for name in std::iter::once(first).chain(part[1..].iter().copied()) {
                let name = name.split_whitespace().last().unwrap();
                assert!(s.names.contains(&format!("{file} {name}")), "{}: no {file} {name} in mobile/app/lib", p.display());
            }
        }
    }
}
