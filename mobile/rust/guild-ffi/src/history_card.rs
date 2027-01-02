//! The card about older messages coming in, or that Signal unlinked us
//! (guild_core::history_progress), for the phone. `{"type":"history_card"}`
//! says to ask again.
//!
//! ```text
//! history_card → {title, detail, fraction?, busy, percent?, spoken, failed,
//!                 buttons: [{do, label}]} or null
//! history_card_dismiss → null
//! link_again_ask → {title, body, action, danger}
//! link_again → null      (unlinks; then stop, and start over to link)
//! demo_history_card {stage?, setting_up?, unlinked?} → null   (the demo's)
//! ```

use crate::Session;
use guild_core::history_progress::{Progress, Stage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum CardReq {
    HistoryCard,
    HistoryCardDismiss,
    LinkAgainAsk,
    LinkAgain,
    DemoHistoryCard {
        #[serde(default)]
        stage: Option<Stage>,
        #[serde(default)]
        setting_up: bool,
        #[serde(default)]
        unlinked: bool,
    },
}

/// One of these requests, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "history_card" | "history_card_dismiss" | "link_again_ask" | "link_again" | "demo_history_card") {
        return None;
    }
    Some(match serde_json::from_str(request).map_err(anyhow::Error::from).and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": format!("{e:#}")}).to_string(),
    })
}

fn handle(s: &Arc<Session>, req: CardReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match req {
        CardReq::HistoryCard => serde_json::to_value(c.history_card())?,
        CardReq::HistoryCardDismiss => {
            c.dismiss_history_card();
            Value::Null
        }
        CardReq::LinkAgainAsk => serde_json::to_value(c.scheduled_leaving(guild_core::scheduled::Leaving::Relink))?,
        CardReq::LinkAgain => {
            s.rt.block_on(c.link_again())?;
            Value::Null
        }
        CardReq::DemoHistoryCard { stage, setting_up, unlinked } => {
            // Not translated: the demo.
            anyhow::ensure!(matches!(s.config, crate::Config::Demo { .. }), "only the demo makes one up");
            c.debug_history_card(Progress::made_up(stage, setting_up, unlinked));
            Value::Null
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&crate::call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn the_card_comes_and_goes() {
        let h = crate::start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert_eq!(ok(h, json!({"method": "history_card"})), Value::Null);
        ok(h, json!({"method": "demo_history_card", "stage": {"stage": "downloading", "done": 50, "total": 200}}));
        let card = ok(h, json!({"method": "history_card"}));
        assert_eq!((&card["percent"], &card["fraction"], &card["buttons"]), (&json!("25%"), &json!(0.25), &json!([])));
        ok(h, json!({"method": "demo_history_card", "stage": {"stage": "failed", "title": "No", "detail": "why"}}));
        assert_eq!(ok(h, json!({"method": "history_card"}))["buttons"][0], json!({"do": "link_again", "label": "Link Again"}));
        assert_eq!(ok(h, json!({"method": "link_again_ask"}))["action"], "Link Again");
        ok(h, json!({"method": "history_card_dismiss"}));
        assert_eq!(ok(h, json!({"method": "history_card"})), Value::Null);
        crate::stop(h);
    }
}
