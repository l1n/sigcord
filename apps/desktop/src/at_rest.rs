//! Opening an account's encrypted files (docs/design/encryption-at-rest.md).
//! Core decides, moves and words it; here it runs off the UI thread, and a
//! small window stands in for the app while that takes long or can't be
//! done.

use crate::theme as t;
use crate::Start;
use crate::says::Words as _;
use gpui_kit::component::button::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::at_rest::words::{self, Do, Os, Screen};
use guild_core::at_rest::State;
use std::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// How the open account's files are kept, for Privacy & Safety.
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the window shows.
#[derive(Clone, Debug)]
#[cfg_attr(not(any(feature = "presage", feature = "screenshot")), allow(dead_code))]
pub enum Show {
    /// Under way, in core's words.
    Busy(String),
    Stopped(Screen),
}

/// From the thread that opens the files.
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
pub enum Said {
    Show(Show),
    /// The files are open; the account is next.
    Unlocked,
    Started(Box<Start>),
}

/// A start whose files need a window first.
pub struct Opening {
    pub first: Show,
    pub said: UnboundedReceiver<Said>,
    /// What the person chose.
    pub act: UnboundedSender<Do>,
}

/// Open the files in `dir`, then the account on them (`next`). As quick as
/// it was where nothing is encrypted or moved: no window, no waiting.
#[cfg(feature = "presage")]
pub fn start(dir: &std::path::Path, next: impl FnOnce(guild_core::at_rest::Vault) -> Start + Send + 'static) -> Start {
    use guild_core::at_rest::{self as core, Place, Ran, Stopped};
    use std::time::Duration;
    let place = Place { db: dir.join("store.db"), data: dir.into() };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (act, mut acts) = tokio::sync::mpsc::unbounded_channel();
    let build = crate::installed::Installed::running().map_or_else(|| "dev".to_string(), |i| i.info.build.to_string());
    let back = crate::updates::guard::would_go_back();
    std::thread::spawn(move || {
        let dir = place.db.parent().expect("in a folder").to_path_buf();
        let keys = guild_keystore::system(&dir);
        let opened = loop {
            let start = core::Start { place: &place, keys: &*keys, db: &guild_presage::at_rest::Sqlite, back: back.clone(), free: guild_keystore::free_space(&dir) };
            let last = std::cell::Cell::new(u64::MAX);
            let said = |done: u64, total: u64| {
                // A line per percent.
                let pct = done.saturating_mul(100) / total.max(1);
                if last.replace(pct) != pct {
                    let _ = tx.send(Said::Show(Show::Busy(words::moving(done, total, Os::here()))));
                }
            };
            let stopped = match core::open(&start, &said) {
                Ok(o) => break o,
                Err(s) => s,
            };
            tracing::warn!("the account's files can't be opened: {:?}", stopped.trouble);
            let _ = tx.send(Said::Show(Show::Stopped(words::stopped(&stopped, Os::here()))));
            let done = match acts.blocking_recv() {
                Some(Do::StartOver) => core::start_over(&place).map(|aside| tracing::warn!("starting over; the locked files are in {}", aside.display())),
                Some(Do::StayPlain) => core::stay_plain(&place),
                Some(Do::Retry) => Ok(()),
                Some(Do::Quit) | None => return,
            };
            if let Err(e) = done {
                tracing::warn!("{e}");
                let s = Stopped { trouble: e.into(), ..stopped };
                let _ = tx.send(Said::Show(Show::Stopped(words::stopped(&s, Os::here()))));
            }
        };
        tracing::info!("the account's files: {:?}", opened.state);
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(opened.state);
        let _ = tx.send(Said::Unlocked);
        let _ = tx.send(Said::Started(Box::new(next(opened.vault))));
        // The build works, and so does the key (core::after). With nothing
        // for that to do, as while encrypting is off, this ends.
        for (secs, ran) in [(60, Ran::Minute), (24 * 3600 - 60, Ran::Day)] {
            if !core::more_after(&place, &build) {
                return;
            }
            std::thread::sleep(Duration::from_secs(secs));
            core::after(ran, &place, &*keys, &build);
        }
    });
    // A moment for what's quick; then a window says what's going on.
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().expect("tokio runtime");
    let first = rt.block_on(async { tokio::time::timeout(Duration::from_millis(500), rx.recv()).await });
    let first = match first {
        Ok(Some(Said::Show(s))) => s,
        Ok(Some(Said::Started(s))) => return *s,
        Ok(Some(Said::Unlocked)) => match rx.blocking_recv() {
            Some(Said::Started(s)) => return *s,
            _ => std::process::exit(1),
        },
        // It panicked: the log has it.
        Ok(None) => std::process::exit(1),
        Err(_) => Show::Busy(guild_core::start_words::OPENING.text().into()),
    };
    Start::Opening(Opening { first, said: rx, act })
}

pub struct OpeningView {
    show: Show,
    act: UnboundedSender<Do>,
    /// Asked whether to start over.
    asking: bool,
}

impl OpeningView {
    pub fn new(show: Show, act: UnboundedSender<Do>) -> Self {
        OpeningView { show, act, asking: false }
    }

    pub fn show(&mut self, s: Show, cx: &mut Context<Self>) {
        (self.show, self.asking) = (s, false);
        cx.notify();
    }

    fn press(&mut self, what: Do, cx: &mut Context<Self>) {
        match what {
            Do::Quit => return cx.quit(),
            Do::StartOver if !self.asking => self.asking = true,
            what => {
                let _ = self.act.send(what);
                (self.show, self.asking) = (Show::Busy(guild_core::start_words::OPENING.text().into()), false);
            }
        }
        cx.notify();
    }
}

impl Render for OpeningView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::says::afresh();
        let (title, text, buttons) = match &self.show {
            Show::Busy(text) => ("sigcord".to_string(), text.clone(), vec![]),
            Show::Stopped(s) if self.asking => {
                let over = s.buttons.iter().filter(|b| b.what == Do::StartOver).cloned();
                (guild_core::tr!("Link again?", in "the heading of a question: this device, to your Signal").into(), s.over_ask.clone(), std::iter::once(words::Button { what: Do::Retry, label: guild_core::button_words::CANCEL.text().into() }).chain(over).collect())
            }
            Show::Stopped(s) => (s.title.clone(), s.text.clone(), s.buttons.clone()),
        };
        let row = buttons.into_iter().enumerate().map(|(i, b)| {
            let what = b.what;
            Button::new(("at-rest", i)).label(b.label).on_click(cx.listener(move |v, _, _, cx| v.press(what, cx)))
        });
        div()
            .size_full()
            .bg(t::chat())
            .text_color(t::text())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(title))
            .child(div().max_w(px(440.)).text_center().text_color(t::muted()).words(text))
            .child(div().flex().flex_wrap().justify_center().gap_2().children(row))
            .children(crate::zoom::note(window, cx))
    }
}

/// For shots, whose demo keeps nothing: as if an account's files were kept so.
#[allow(dead_code)]
pub fn debug_state(state: Option<State>) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = state;
}

/// Privacy & Safety's line; nothing while it's off.
pub fn status_line() -> Option<Div> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let line = words::status(&state, Os::here())?;
    Some(
        div()
            .flex()
            .flex_col()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::lang::capitals(guild_core::tr!("Encryption on this computer", in "a heading in Settings"))))
            .child(div().pt_1().pb_4().text_sm().text_color(t::muted()).words(line)),
    )
}

#[cfg(all(test, feature = "presage"))]
mod by_hand;
#[cfg(test)]
mod ui_tests;
