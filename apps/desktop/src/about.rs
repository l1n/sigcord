//! About, at the end of Privacy & Safety: the version, that sigcord isn't
//! Signal's (guild_core::independence), the licence and the source. sigcord
//! is AGPL-3.0, so every copy we hand out has to offer its source; the
//! Source code button is that offer.

use crate::says::Words as _;
use crate::theme as t;
use gpui_kit::component::button::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Where sigcord's source is published. Empty:
/// About has no button then. `mobile/app/lib/source_code.dart`
/// holds the same URL; the test below checks the two match.
pub const SOURCE_URL: &str = "https://github.com/l1n/sigcord";

/// The licence line, as the phones' About shows it.
const LICENCE: &str = "Free software under the GNU Affero General Public License, version 3.";

pub fn settings_section() -> Div {
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words("ABOUT"))
        .child(
            div()
                .pt_1()
                .pb_4()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_color(t::text_strong()).words(format!("sigcord {}", crate::app::debug_log::app_version())))
                        .child(div().text_sm().text_color(t::muted()).words(guild_core::independence::full()))
                        .child(div().text_sm().text_color(t::muted()).child(LICENCE))
                        .when(!SOURCE_URL.is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).child(SOURCE_URL))),
                )
                .when(!SOURCE_URL.is_empty(), |d| {
                    d.child(div().flex_none().child(Button::new("about-source").label("Source code").on_click(|_, _, cx| cx.open_url(SOURCE_URL))))
                }),
        )
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's glob brings its own `test` attribute.
    use super::{LICENCE, SOURCE_URL};

    #[test]
    fn desktop_and_phones_offer_the_same_source() {
        let dart = include_str!("../../../mobile/app/lib/source_code.dart");
        assert!(
            dart.contains(&format!("const sourceCodeUrl = '{SOURCE_URL}';")),
            "mobile/app/lib/source_code.dart's sourceCodeUrl must be {SOURCE_URL:?}, as in about.rs"
        );
        assert!(dart.contains(&format!("const licenceNotice = '{LICENCE}';")), "the licence lines differ");
        assert!(SOURCE_URL.is_empty() || SOURCE_URL.starts_with("https://"), "an https URL, or empty");
    }
}
