//! First run on real Signal: link this computer as a secondary device. Shows
//! the QR code your phone scans (Signal → Settings → Linked devices → +),
//! then hands the new client to the main window.

use crate::says::Words as _;
use crate::theme as t;
use gpui_kit::*;
use guild_core::Client;

pub enum LinkState {
    Waiting,
    Url { size: usize, modules: Vec<bool> },
    Finishing,
    /// Linked to a fresh install: offer an encrypted backup first.
    Restore(Entity<crate::backup::RestoreForm>),
    Failed(String),
}

pub struct LinkView {
    pub state: LinkState,
    title: &'static str,
}

impl LinkView {
    pub fn new(title: &'static str) -> Self {
        LinkView { state: LinkState::Waiting, title }
    }

    pub fn show_url(&mut self, url: String, cx: &mut Context<Self>) {
        // Also print it, so a terminal user can paste it into `qrencode -t ansiutf8`.
        eprintln!("link URL (scan the QR in the window): {url}");
        self.state = match qr_modules(&url) {
            Ok((size, modules)) => LinkState::Url { size, modules },
            Err(e) => LinkState::Failed(format!("could not draw the QR code: {e}")),
        };
        cx.notify();
    }
}

impl Render for LinkView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::says::afresh();
        if let LinkState::Restore(form) = &self.state {
            return div().size_full().bg(t::chat()).text_color(t::text()).flex().items_center().justify_center().child(form.clone()).into_any_element();
        }
        let body: AnyElement = match &self.state {
            LinkState::Waiting => div().text_color(t::muted()).words("Asking Signal for a link code…").into_any_element(),
            LinkState::Finishing => div().text_color(t::muted()).words(guild_core::linking::SETTING_UP).into_any_element(),
            LinkState::Restore(_) => unreachable!(),
            LinkState::Failed(e) => div().text_color(t::danger()).max_w(px(420.)).words(e.clone()).into_any_element(),
            LinkState::Url { size, modules, .. } => qr_grid(*size, modules, 6.0).into_any_element(),
        };
        let scanning = !matches!(self.state, LinkState::Finishing);
        div()
            .size_full()
            .bg(t::chat())
            .text_color(t::text())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(self.title))
            // Once the phone said yes there's nothing left to scan.
            .children(scanning.then(|| div().text_color(t::muted()).max_w(px(460.)).text_center().words(guild_core::linking::SCAN)))
            .child(body)
            .children(scanning.then(|| div().text_xs().text_color(t::faint()).max_w(px(460.)).text_center().child(
                "This computer becomes a linked device, like Signal Desktop. When your phone asks, choose Transfer to bring your message history here too; otherwise it sees new messages from now on.",
            )))
            .into_any_element()
    }
}

/// What the link window waits on: a URL to show, then a ready client.
pub enum LinkProgress {
    Url(String),
    Linked,
    /// A fresh data dir: ask about a backup, then answer `reply`.
    #[cfg_attr(not(feature = "presage"), allow(dead_code))]
    OfferRestore { me: guild_core::Aci, dir: std::path::PathBuf, vault: guild_core::at_rest::Vault, reply: tokio::sync::oneshot::Sender<()> },
    Ready(Client),
    Failed(String),
}

/// A QR code's modules, row by row (true is dark).
pub fn qr_modules(text: &str) -> Result<(usize, Vec<bool>), qrcode::types::QrError> {
    let code = qrcode::QrCode::new(text.as_bytes())?;
    Ok((code.width(), code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// Draw a QR code as a grid of squares with a 4-module quiet zone.
pub fn qr_grid(size: usize, modules: &[bool], cell: f32) -> Div {
    let quiet = 4;
    let side = (size + 2 * quiet) as f32 * cell;
    let mut grid = div().relative().flex_none().size(px(side)).bg(rgb(0xffffff)).rounded(px(8.));
    for y in 0..size {
        for x in 0..size {
            if modules[y * size + x] {
                grid = grid.child(
                    div()
                        .absolute()
                        .left(px((x + quiet) as f32 * cell))
                        .top(px((y + quiet) as f32 * cell))
                        .size(px(cell))
                        .bg(rgb(0x000000)),
                );
            }
        }
    }
    grid
}
