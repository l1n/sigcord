//! The card of a post on X that's shared through a site showing those in
//! full (`guild_core::card_video::posts`). That site is asked about the post
//! instead of for its page: the page doesn't say that X marks a post as
//! sensitive, and such a post's picture is not for a card, which has
//! nothing to cover it with.

use guild_core::card_video::{allowed, posts::Link, MAX_ANSWER};
use presage::model::previews::PreviewContent;

/// The post `link` is to, if its site may be asked about it.
pub(super) fn asked(link: &str) -> Option<Link> {
    Link::of(link).filter(|l| l.ask().is_some())
}

/// What goes in the card for `post`, its picture still to fetch. None if
/// the site says nothing of use. `client` follows no redirects: only the
/// places core allows are asked.
pub(super) async fn content(link: &str, post: &Link, client: &reqwest::Client, by: tokio::time::Instant) -> Option<PreviewContent> {
    let ask = post.ask().filter(|u| allowed(u))?;
    let answer = async {
        let mut r = client.get(ask).send().await.ok().filter(|r| r.status().is_success())?;
        let mut body = vec![];
        while let Some(chunk) = r.chunk().await.ok()? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_ANSWER {
                return None;
            }
        }
        Some(body)
    };
    let post = post.read(&tokio::time::timeout_at(by, answer).await.ok()??)?;
    Some(PreviewContent {
        url: Some(link.into()),
        title: Some(post.title()),
        description: (!post.text.is_empty()).then(|| post.text.clone()),
        image_url: post.picture().and_then(|u| reqwest::Url::parse(u).ok()),
        image: None,
        image_content_type: None,
        date: None,
    })
}
