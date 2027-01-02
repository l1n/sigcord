//! The refusals several of the client's calls give, each written once. As
//! all of them (`ClientError::Invalid`), a whole sentence: the apps mostly
//! show one by itself.

use crate::lang::Word;
use crate::word;

pub(crate) const NO_CHANNEL: Word = word!("There's no such channel.");
pub(crate) const NO_CATEGORY: Word = word!("There's no such category.");
pub(crate) const NO_THREAD: Word = word!("There's no such thread.");
pub(crate) const NO_ROLE: Word = word!("There's no such role.");
pub(crate) const NO_EVENT: Word = word!("There's no such event.");
pub(crate) const NO_INVITE: Word = word!("There's no such invite.");
pub(crate) const NO_GIF: Word = word!("There's no such GIF.");
pub(crate) const NO_ACCOUNT: Word = word!("That isn't a Signal account's id.");

/// A server's is the page's own (`server_words::overview`).
pub(crate) const CHANNEL_NAME: Word = word!("A channel needs a name.");
pub(crate) const POST_TITLE: Word = word!("A post needs a title.");

pub(crate) const NOT_IN: Word = word!("They aren't a member of this server.");
pub(crate) const WE_ARE_OUT: Word = word!("You're not in this server.");
pub(crate) const ALREADY_IN: Word = word!("They're already a member.", in "why somebody can't be invited to a server");
pub(crate) const BANNED: Word = word!("That person is banned.");
pub(crate) const BLOCKED: Word = crate::dm_words::BLOCKED_THEM;

pub(crate) const LINK_FIRST: Word = word!("Turn on the server's invite link first.");
pub(crate) const PASSED: Word = word!("That time has passed.", in "why an invite's end can't be set");
pub(crate) const ONE_USE: Word = word!("An invite is good for at least one use.", in "why an invite's limit can't be set: how often it can be used");

pub(crate) const NOT_DIRECTORY: Word = word!("That channel isn't a directory.");
pub(crate) const NOT_OUR_PACK: Word = word!("That pack isn't in this server's stickers.");
pub(crate) const GIF_BIG: Word = word!("That GIF is too big to save.");
pub(crate) const ONCE_KINDS: Word = word!("View-once is for photos and videos.");
