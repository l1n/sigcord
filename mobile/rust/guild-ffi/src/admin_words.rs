//! The menus', the report form's and the server settings' words, from
//! core, for the phone (`guild_core::menu_words`, `report_words`,
//! `server_pages`). A member's own rows come on `member_actions`
//! (`labels`, `nickname_form`), their app on the member list
//! (`client_line`), a report form's title on its audience (`title`).
//!
//! ```text
//! menu_words                         → {edit_channel, permissions, delete_channel, edit_category,
//!                                       create_channel, create_category, delete_category, …}
//! audit_until {until, now, clock24} → "Until Today at 2:05 PM" (under a time out in the audit log)
//! timed_out_line {until, now, clock24} → "Timed out until Today at 2:05 PM", or null once over
//! member_apps {in_server, can_send}  → whether a member's menu lists the bots' user commands
//! report_words                       → {report_message, report, why, note_label, note_hint, send}
//! reports_about {moderator, server}  → who sees a server's reports, over their list
//! server_pages                       → [{key, label}] (the settings pages, Discord's names)
//! audit_log_words                    → {title, all, empty, empty_filtered}
//! ```

use guild_core::when::Local;
use guild_core::{menu_words, report_words, server_pages};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    MenuWords,
    TimedOutLine { until: Local, now: Local, clock24: bool },
    AuditUntil { until: Local, now: Local, clock24: bool },
    MemberApps { in_server: bool, can_send: bool },
    ReportWords,
    ReportsAbout { moderator: bool, server: String },
    ServerPages,
    AuditLogWords,
}

pub(crate) const METHODS: [&str; 8] = ["menu_words", "timed_out_line", "audit_until", "member_apps", "report_words", "reports_about", "server_pages", "audit_log_words"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::MenuWords => json!(menu_words::words()),
        Req::TimedOutLine { until, now, clock24 } => json!(menu_words::timed_out_line(until, now, clock24)),
        Req::AuditUntil { until, now, clock24 } => json!(guild_core::admin_view::audit_until(until, now, clock24)),
        Req::MemberApps { in_server, can_send } => json!(menu_words::apps_shown(in_server, can_send)),
        Req::ReportWords => json!(report_words::words()),
        Req::ReportsAbout { moderator, server } => json!(report_words::about(moderator, &server)),
        Req::ServerPages => json!(server_pages::pages()),
        Req::AuditLogWords => json!(server_pages::audit_words()),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "menu_words"}))["ok"]["edit_channel"], "Edit Channel");
        assert_eq!(ask(json!({"method": "report_words"}))["ok"]["send"], "Send Report");
        assert_eq!(ask(json!({"method": "reports_about", "moderator": false, "server": "Night Owls"}))["ok"], "Only Night Owls’ moderators see its reports.");
        assert_eq!(ask(json!({"method": "audit_log_words"}))["ok"]["all"], "All Actions");
        assert!(ask(json!({"method": "server_pages"}))["ok"].as_array().unwrap().iter().any(|p| p["key"] == "rules" && p["label"] == "Rules Screening"));
        assert_eq!(ask(json!({"method": "member_apps", "in_server": true, "can_send": true}))["ok"], true);
        let now = json!({"ms": 1_765_000_000_000u64, "offset": 0});
        assert_eq!(ask(json!({"method": "timed_out_line", "until": now, "now": now, "clock24": false}))["ok"], Value::Null);
        assert!(ask(json!({"method": "timed_out_line", "until": 5}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
