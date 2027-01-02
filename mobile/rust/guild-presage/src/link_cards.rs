//! The card under a link we send: title, text and picture (see DESIGN.md,
//! Link cards). Signal's apps show what the sender's app made and fetch
//! nothing themselves, so a card we leave out is missing for everyone,
//! and nothing can add it later. So a card goes with what came in time:
//! a late picture costs the picture, not the card.
//!
//! presage made one itself for a message without, inside the send: on a
//! slow page or a refused one that was a second try, with no limit of
//! ours, holding every other send up (session_lock.rs), and a card it did
//! get wasn't on our own copy. Ours is the only one now.
//!
//! Why a card was left out is logged, never the link, the site or the text.

use crate::{cdn, contacts, mapping, Mgr};
use guild_core::backend::{LinkPreview, OutgoingMessage};
use presage::libsignal_service::sender::AttachmentSpec;
use presage::model::previews::{self, Error, PreviewContent};
use presage::proto::{AttachmentPointer, Preview};
use std::future::Future;
use std::time::{Duration, Instant};

mod post;

/// The card for `msg`, if it has a link Signal's apps take one for and the
/// account has link previews on (the phone's setting).
pub(crate) async fn card(m: &Mgr, msg: &OutgoingMessage) -> Option<Preview> {
    // A client of its own each time: a kept one's idle connections die with
    // a network change or a sleep, and the next page then waits on them.
    let client = |b: reqwest::ClientBuilder| b.build();
    let upload = |spec, bytes| async move { crate::upload::put(m, spec, bytes).await.ok() };
    make(m.settings().link_previews, msg, client, cdn::PREVIEW, upload).await
}

async fn make<F: Future<Output = Option<AttachmentPointer>>>(
    on: bool,
    msg: &OutgoingMessage,
    client: impl FnOnce(reqwest::ClientBuilder) -> reqwest::Result<reqwest::Client>,
    limit: Duration,
    upload: impl FnOnce(AttachmentSpec, Vec<u8>) -> F,
) -> Option<Preview> {
    // View-once media goes without its text.
    if msg.body.is_empty() || msg.view_once {
        return None;
    }
    // The first link only, as Signal's apps do.
    let Some(link) = previews::extract_urls_from_text_block(&msg.body).into_iter().next() else {
        if has_link(&msg.body) {
            tracing::info!("no link card: not a link Signal's apps take one for (https and a public name)");
        }
        return None;
    };
    // An edit that keeps the link keeps its card. A forwarded one's picture
    // goes up as a new file (guild-core's forward.rs).
    if let Some(p) = msg.previews.iter().find(|p| p.url == link) {
        let Some(picture) = p.image.as_ref().and_then(|a| msg.picture(a)) else { return Some(kept(p)) };
        let image = tokio::time::timeout(limit, upload(contacts::spec(picture), picture.bytes.clone())).await.ok().flatten();
        if image.is_none() {
            tracing::info!("a forwarded link card without its picture: its upload failed or took too long");
        }
        return Some(Preview { image, ..kept(p) });
    }
    if !on {
        tracing::info!("no link card: link previews are off in Signal's settings");
        return None;
    }
    let started = Instant::now();
    let by = tokio::time::Instant::now() + limit;
    let ms = || started.elapsed().as_millis() as u64;
    let post = post::asked(&link);
    let builder = match post {
        // No redirects: see post.rs.
        Some(_) => previews::client_builder().redirect(reqwest::redirect::Policy::none()),
        None => previews::client_builder(),
    };
    let client = match client(builder) {
        Ok(c) => c,
        Err(_) => {
            tracing::info!("no link card: couldn't set up HTTPS");
            return None;
        }
    };
    let said = match &post {
        // Its page is still to be asked for, should this come to nothing.
        Some(p) => post::content(&link, p, &client, by - limit / 2).await,
        None => None,
    };
    let mut page = match said {
        Some(p) => p,
        None => match previews::fetch_page(link.as_str(), &client, by).await {
            // Not known to be one for everyone: without its picture.
            Ok(p) if post.is_some() => PreviewContent { image: None, image_url: None, ..p },
            Ok(p) => p,
            Err(e) => {
                tracing::info!(ms = ms(), "no link card: {}", why(&e));
                return None;
            }
        },
    };
    let picture = async {
        if let Some(url) = page.image_url.take() {
            let (bytes, kind) = previews::fetch_image_from_url(url, &client).await.map_err(|e| why(&e))?;
            (page.image, page.image_content_type) = (Some(bytes), Some(kind));
        }
        let Some((spec, bytes)) = previews::build_preview_image(&page) else { return Ok(None) };
        // Not translated: for the log.
        upload(spec, bytes).await.map(Some).ok_or_else(|| "its upload failed".to_string())
    };
    // Not translated: for the log.
    let got = tokio::time::timeout_at(by, picture).await.unwrap_or_else(|_| Err("it took too long".into()));
    let image = match got {
        Ok(image) => image,
        Err(e) => {
            tracing::info!(ms = ms(), "a link card without its picture: {e}");
            None
        }
    };
    Some(Preview { url: page.url, title: page.title, description: page.description, image, date: page.date })
}

/// Whether there's a link at all, for the log.
fn has_link(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|s| body.contains(s))
}

/// A card a message already has, as it goes out again.
fn kept(p: &LinkPreview) -> Preview {
    let some = |s: &String| (!s.is_empty()).then(|| s.clone());
    Preview {
        url: Some(p.url.clone()),
        title: some(&p.title),
        description: some(&p.description),
        // An id is the whole pointer.
        image: p.image.as_ref().and_then(|a| mapping::pointer_from_id(&a.id).ok()),
        date: None,
    }
}

/// An error for the log. In our words: reqwest's quote the link.
// Not translated: for the log.
fn why(e: &Error) -> String {
    match e {
        Error::ReqwestError(e) => match e.status() {
            Some(s) => format!("the site answered {}", s.as_u16()),
            None if e.is_timeout() => "it took too long".into(),
            None if e.is_connect() => "couldn't connect to the site".into(),
            None if e.is_redirect() => "too many redirects".into(),
            None => "the connection dropped".into(),
        },
        Error::TimeoutError => "it took too long".into(),
        Error::MissingTitleError => "the page has no title".into(),
        Error::HtmlTooLargeError => "the page is too big".into(),
        Error::ImageTooLargeError => "the picture is too big".into(),
        Error::NonImageBytesError => "not a picture Signal's apps draw".into(),
        Error::RedirectError => "it redirects somewhere a card can't come from".into(),
        Error::NotPreviewableError => "not a link a card can come from".into(),
        Error::MissingContentTypeHeadersError | Error::UnsupportedMimeTypeError(_) | Error::ToStrError(_) | Error::FromStrError(_) => "not a web page or a picture".into(),
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests;
