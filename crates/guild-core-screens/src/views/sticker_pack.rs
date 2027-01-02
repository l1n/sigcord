//! A sticker pack as both apps show it, Signal's sticker pack preview (see
//! DESIGN.md, Stickers, The pack view). A tap or click on a sticker in a
//! message opens its pack with that sticker marked, and a pack link opens
//! one too. What it shows and what it offers are decided here, so the
//! desktop and the phone draw the same view and the same buttons.

use crate::admin_view::Can;
use crate::backend::{BackendError, Sticker, StickerPackInfo};
use crate::client_error::ClientError;
use crate::ids::{Aci, PackRef};
use crate::lang::{self, Word};
use crate::manifest::{Manifest, StickerPackEntry};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// A pack that nobody gave a name.
const UNTITLED: Word = word!("Sticker pack", in "in place of the title of a sticker pack that has none");
const ADD: Word = word!("Add to my stickers", in "a button: the sticker pack shown");
const REMOVE: Word = word!("Remove from my stickers", in "a button: the sticker pack shown");

/// What the view lets us do with the pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackAction {
    /// Into our Signal's stickers, on all our devices.
    Install,
    /// Out of them.
    Remove,
    /// Into the open server's sticker picker, for everyone there.
    AddToServer,
}

/// A button on the view: what it does and what it says. The first is the
/// one to stress (Add, as Signal's Install).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackButton {
    pub action: PackAction,
    pub label: String,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPackView {
    pub pack: PackRef,
    /// The pack's own title; else the name it has here (a server's picker,
    /// our installed list); else "Sticker pack".
    pub title: String,
    /// The title is ours: nobody gave it one. What a server keeps of it is
    /// then [`StickerPackView::title_to_share`].
    #[serde(skip)]
    untitled: bool,
    /// Who made it, if the pack says.
    #[serde(default)]
    pub author: String,
    /// "12 stickers · by Grace"; empty when the pack couldn't be read.
    #[serde(default)]
    pub summary: String,
    pub stickers: Vec<Sticker>,
    /// Where the sticker it was opened from is in `stickers`: the apps
    /// mark it and scroll to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marked: Option<usize>,
    /// The sticker its head shows: the marked one, else the pack's cover,
    /// else its first.
    pub cover: u32,
    /// In our Signal's stickers.
    pub installed: bool,
    /// Already in the open server's sticker picker.
    #[serde(default)]
    pub in_server: bool,
    /// What we may do, in order, with the words for each.
    pub actions: Vec<PackButton>,
    /// The pack's signal.art link, to copy or share.
    pub link: String,
    /// Why it couldn't be read, for the person; the apps offer Try again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl StickerPackView {
    pub fn can(&self, action: PackAction) -> bool {
        self.actions.iter().any(|a| a.action == action)
    }

    /// The title for others to see (a server's picker): its own, and the
    /// English one of a pack that has none, not our language's.
    pub fn title_to_share(&self) -> &str {
        if self.untitled {
            UNTITLED.english()
        } else {
            &self.title
        }
    }

    /// The marked sticker, if there is one.
    pub fn marked_sticker(&self) -> Option<&Sticker> {
        self.stickers.get(self.marked?)
    }
}

/// The open server, as the view needs it: its manifest and who we are.
pub struct Here<'a> {
    pub manifest: &'a Manifest,
    pub me: &'a Aci,
}

/// The view of `pack`: what reading it gave (`info`), the sticker it was
/// opened from (`marked`), our installed packs (`mine`) and the open
/// server, if any (not Home).
pub fn build(pack: &PackRef, info: Result<&StickerPackInfo, &ClientError>, marked: Option<u32>, mine: &[StickerPackEntry], here: Option<Here>) -> StickerPackView {
    let installed = mine.iter().any(|p| p.pack.pack_id == pack.pack_id);
    let in_server = here.as_ref().is_some_and(|h| holds(h.manifest, pack));
    let known = here
        .as_ref()
        .and_then(|h| h.manifest.sticker_packs.iter().find(|p| p.pack.pack_id == pack.pack_id))
        .or_else(|| mine.iter().find(|p| p.pack.pack_id == pack.pack_id))
        .map(|p| p.title.trim().to_string())
        .filter(|t| !t.is_empty());
    let own = info.ok().map(|i| i.title.trim().to_string()).filter(|t| !t.is_empty());
    let named = own.or(known);
    let mut view = StickerPackView {
        pack: pack.clone(),
        untitled: named.is_none(),
        title: named.unwrap_or_else(|| UNTITLED.text().into()),
        author: String::new(),
        summary: String::new(),
        stickers: vec![],
        marked: None,
        cover: marked.unwrap_or(0),
        installed,
        in_server,
        actions: vec![],
        link: pack.signal_art_url(),
        error: None,
    };
    let info = match info {
        Ok(i) => i,
        Err(e) => {
            view.error = Some(unreadable(e));
            // A pack that can't be read can still come out of ours.
            if installed {
                view.actions.push(button(PackAction::Remove, REMOVE.text().into(), false));
            }
            return view;
        }
    };
    view.author = info.author.trim().to_string();
    view.stickers = info.stickers.iter().map(|s| Sticker { pack: pack.clone(), sticker_id: s.id, emoji: s.emoji.clone() }).collect();
    view.marked = marked.and_then(|id| view.stickers.iter().position(|s| s.sticker_id == id));
    view.cover = match view.marked {
        Some(i) => view.stickers[i].sticker_id,
        None => info.cover.filter(|c| info.stickers.iter().any(|s| s.id == *c)).or(info.stickers.first().map(|s| s.id)).unwrap_or(0),
    };
    view.summary = summary(view.stickers.len(), &view.author);
    view.actions.push(if installed {
        button(PackAction::Remove, REMOVE.text().into(), false)
    } else {
        button(PackAction::Install, ADD.text().into(), true)
    });
    if let Some(h) = here.filter(|h| !in_server && Can::of(h.manifest, h.me).manage_emoji) {
        view.actions.push(button(PackAction::AddToServer, add_to(&h.manifest.name), false));
    }
    view
}

/// "Add to Night Owls": a pack, to a server's stickers (the sticker maker's
/// button too).
pub(crate) fn add_to(server: &str) -> String {
    tr!("Add to {server}", in "a button: a sticker pack, to a server's stickers")
}

/// Does the server's picker already have it: its emoji's pack, or one
/// added.
fn holds(m: &Manifest, pack: &PackRef) -> bool {
    m.sticker_packs.iter().any(|p| p.pack.pack_id == pack.pack_id) || m.emoji.iter().any(|e| e.pack.pack_id == pack.pack_id)
}

fn button(action: PackAction, label: String, primary: bool) -> PackButton {
    PackButton { action, label, primary }
}

/// "12 stickers · by Grace", "1 sticker", "No stickers".
pub fn summary(count: usize, author: &str) -> String {
    let n = match count {
        0 => tr!("No stickers", in "a sticker pack has none").to_string(),
        n => tr_n!(n, "1 sticker", "{n} stickers"),
    };
    let by = if author.is_empty() { String::new() } else { tr!("by {author}", in "who made a sticker pack") };
    lang::facts([n, by])
}

/// Why a pack couldn't be read, in words for the person who opened it.
pub fn unreadable(e: &ClientError) -> String {
    match e {
        ClientError::Backend(BackendError::NotFound(_) | BackendError::Forbidden(_)) => {
            tr!("This sticker pack isn't available. Its link may be wrong, or its maker may have deleted it.").into()
        }
        _ => tr!("Couldn't load this sticker pack. Check your connection and try again.").into(),
    }
}

/// What to tell the person once `action` is done on the pack `title`
/// (`server` names the open server, for Add to server).
pub fn done(action: PackAction, title: &str, server: &str) -> String {
    match action {
        PackAction::Install => tr!("Added {pack} to your stickers.", pack = title),
        PackAction::Remove => tr!("Removed {pack} from your stickers.", pack = title),
        PackAction::AddToServer => tr!("Added {pack} to {server}.", in "a sticker pack, to a server's stickers", pack = title),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::PackSticker;
    use crate::ids::{GroupId, GroupRef, RoleId};
    use crate::manifest::{CustomEmoji, Member, Permissions, Role};

    fn pack(n: u8) -> PackRef {
        PackRef { pack_id: format!("{n:02x}").repeat(16), pack_key: "ab".repeat(32) }
    }

    fn info(title: &str, author: &str, n: u32, cover: Option<u32>) -> StickerPackInfo {
        StickerPackInfo { title: title.into(), author: author.into(), stickers: (0..n).map(|id| PackSticker { id, emoji: "🦉".into() }).collect(), cover }
    }

    /// Night Owls, owned by `owner`; `helper` holds a role that manages
    /// emoji, `member` nothing. Pack 9 holds its emoji; pack 8 was added
    /// as "Shared Birds".
    fn server() -> (Manifest, Aci, Aci, Aci) {
        let (owner, helper, member) = (Aci::new("owner"), Aci::new("helper"), Aci::new("member"));
        let mut m = Manifest::new("Night Owls", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        let role = Role { id: RoleId("r".into()), name: "Helper".into(), color: 0, emoji: None, position: 1, permissions: Permissions::MANAGE_EMOJI, hoist: false, mentionable: false };
        m.roles.push(role.clone());
        m.members.insert(helper.clone(), Member { roles: [role.id].into(), ..Default::default() });
        m.members.insert(member.clone(), Member::default());
        m.emoji.push(CustomEmoji { name: "owl".into(), pack: pack(9), sticker_id: 0, fallback: "🦉".into(), animated: false });
        m.sticker_packs.push(StickerPackEntry { pack: pack(8), title: "Shared Birds".into() });
        (m, owner, helper, member)
    }

    fn actions(v: &StickerPackView) -> Vec<(PackAction, &str, bool)> {
        v.actions.iter().map(|a| (a.action, a.label.as_str(), a.primary)).collect()
    }

    #[test]
    fn a_pack_from_a_sticker_shows_its_stickers_with_that_one_marked() {
        let p = pack(1);
        let i = info("Night Birds", "Grace", 3, Some(0));
        let v = build(&p, Ok(&i), Some(2), &[], None);
        assert_eq!((v.title.as_str(), v.author.as_str(), v.summary.as_str()), ("Night Birds", "Grace", "3 stickers · by Grace"));
        assert_eq!(v.stickers.iter().map(|s| (s.sticker_id, s.pack.clone())).collect::<Vec<_>>(), [(0, p.clone()), (1, p.clone()), (2, p.clone())]);
        assert_eq!((v.marked, v.cover), (Some(2), 2), "the sticker tapped, marked and shown in the head");
        assert_eq!(v.marked_sticker().map(|s| s.sticker_id), Some(2));
        assert_eq!(v.link, p.signal_art_url());
        assert!(!v.installed && v.error.is_none());
        // Outside a server (Home, a 1:1 chat): Add, and nothing for a server.
        assert_eq!(actions(&v), [(PackAction::Install, "Add to my stickers", true)]);
        // Opened from a link, nothing marked: the pack's cover heads it.
        let v = build(&p, Ok(&info("Night Birds", "", 3, Some(1))), None, &[], None);
        assert_eq!((v.marked, v.cover, v.summary.as_str()), (None, 1, "3 stickers"));
        // A sticker the pack doesn't have marks nothing; a cover it doesn't
        // have gives way to its first.
        let v = build(&p, Ok(&info("Night Birds", "", 3, Some(7))), Some(5), &[], None);
        assert_eq!((v.marked, v.cover), (None, 0));
    }

    #[test]
    fn installed_it_offers_remove_and_admins_add_it_to_the_server() {
        let (m, owner, helper, member) = server();
        let p = pack(1);
        let i = info("Night Birds", "Grace", 1, None);
        let mine = [StickerPackEntry { pack: p.clone(), title: "Night Birds".into() }];
        let here = |me| Some(Here { manifest: &m, me });
        let v = build(&p, Ok(&i), None, &mine, here(&owner));
        assert!(v.installed && !v.in_server);
        assert_eq!(actions(&v), [(PackAction::Remove, "Remove from my stickers", false), (PackAction::AddToServer, "Add to Night Owls", false)]);
        assert!(v.can(PackAction::Remove) && v.can(PackAction::AddToServer) && !v.can(PackAction::Install));
        assert_eq!(v.summary, "1 sticker · by Grace");
        // A role with Manage Emoji is enough; without it, no server button.
        assert!(build(&p, Ok(&i), None, &[], here(&helper)).can(PackAction::AddToServer));
        assert_eq!(actions(&build(&p, Ok(&i), None, &[], here(&member))), [(PackAction::Install, "Add to my stickers", true)]);
        // Already the server's (added, or its emoji's pack): nothing to add.
        for there in [pack(8), pack(9)] {
            let v = build(&there, Ok(&i), None, &[], here(&owner));
            assert!(v.in_server && !v.can(PackAction::AddToServer), "{there:?}");
        }
    }

    #[test]
    fn a_title_comes_from_the_pack_else_the_name_it_has_here() {
        let (m, owner, ..) = server();
        let here = Some(Here { manifest: &m, me: &owner });
        // Its own title first.
        assert_eq!(build(&pack(8), Ok(&info("Birds", "", 1, None)), None, &[], None).title, "Birds");
        // Untitled: the server's name for it, then ours, then words.
        assert_eq!(build(&pack(8), Ok(&info(" ", "", 1, None)), None, &[], here).title, "Shared Birds");
        let mine = [StickerPackEntry { pack: pack(3), title: "Mine".into() }];
        assert_eq!(build(&pack(3), Ok(&info("", "", 1, None)), None, &mine, None).title, "Mine");
        assert_eq!(build(&pack(4), Ok(&info("", "", 1, None)), None, &[], None).title, "Sticker pack");
        assert_eq!(build(&pack(4), Ok(&info("", "", 0, None)), None, &[], None).summary, "No stickers");
    }

    #[test]
    fn a_pack_that_cant_be_read_says_why_and_can_still_be_removed() {
        let (m, owner, ..) = server();
        let p = pack(1);
        let offline = ClientError::Backend(BackendError::Unreachable);
        let v = build(&p, Err(&offline), Some(2), &[], Some(Here { manifest: &m, me: &owner }));
        assert_eq!(v.error.as_deref(), Some("Couldn't load this sticker pack. Check your connection and try again."));
        assert!(v.stickers.is_empty() && v.summary.is_empty() && v.actions.is_empty(), "nothing to add while it can't be read");
        assert_eq!((v.title.as_str(), v.cover, v.link.clone()), ("Sticker pack", 2, p.signal_art_url()));
        let gone = ClientError::Backend(BackendError::NotFound("pack".into()));
        let mine = [StickerPackEntry { pack: p.clone(), title: "Night Birds".into() }];
        let v = build(&p, Err(&gone), None, &mine, None);
        assert!(v.error.as_deref().is_some_and(|e| e.starts_with("This sticker pack isn't available")));
        assert_eq!(v.title, "Night Birds", "the name we know it by");
        assert_eq!(actions(&v), [(PackAction::Remove, "Remove from my stickers", false)]);
        assert_eq!(unreadable(&ClientError::Backend(BackendError::Forbidden("wrong pack key".into()))), unreadable(&gone));
    }

    #[test]
    fn words_once_done() {
        assert_eq!(done(PackAction::Install, "Night Birds", "Night Owls"), "Added Night Birds to your stickers.");
        assert_eq!(done(PackAction::Remove, "Night Birds", ""), "Removed Night Birds from your stickers.");
        assert_eq!(done(PackAction::AddToServer, "Night Birds", "Night Owls"), "Added Night Birds to Night Owls.");
        // Sent to the phone as snake_case.
        assert_eq!(serde_json::to_value(PackAction::AddToServer).unwrap(), "add_to_server");
    }
}
