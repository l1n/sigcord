//! The demo's Ada runs a little bot: `/vote <question>` gets Yes and No
//! buttons, and each press is counted in a reply; `/report` opens a form,
//! and she thanks whoever sends it; `/lunch` has a select menu. From the
//! Apps menus: "Save as a quote" on a message, "High-five" on a member.

use guild_core::control::{Button, SelectOption};
use guild_core::manifest::{CommandKind, SlashCommand};
use guild_core::modal::ModalField;
use guild_core::{Aci, Client};
use std::collections::HashMap;
use tokio::sync::broadcast::error::RecvError;

/// What /vote is, for registering it.
pub fn vote_command() -> (String, String, String) {
    ("vote".into(), "Ask the channel a yes/no question".into(), "<question>".into())
}

/// What /report is.
pub fn report_command() -> (String, String, String) {
    ("report".into(), "Tell the mods about a problem".into(), String::new())
}

/// All of Ada's commands, with their kinds.
pub fn demo_commands(bot: &Aci) -> Vec<SlashCommand> {
    let c = |(name, description, usage): (String, String, String), kind| SlashCommand { name, description, usage, bot: bot.clone(), kind, ..Default::default() };
    vec![
        c(vote_command(), CommandKind::Chat),
        c(report_command(), CommandKind::Chat),
        c(("lunch".into(), "Pick where to get lunch".into(), String::new()), CommandKind::Chat),
        c(("moon".into(), "Tonight's moon, just for you".into(), String::new()), CommandKind::Chat),
        c(("quote".into(), "Save as a quote".into(), String::new()), CommandKind::Message),
        c(("highfive".into(), "High-five".into(), String::new()), CommandKind::User),
    ]
}

/// The /lunch menu (pick one or two) and a button.
fn lunch_menu() -> Vec<Button> {
    let o = |v: &str, l: &str, d: &str| SelectOption { value: v.into(), label: l.into(), description: d.into() };
    vec![
        Button {
            id: "where".into(),
            label: "Where to?".into(),
            options: vec![o("tacos", "🌮 Tacos", "Two blocks away"), o("ramen", "🍜 Ramen", "Opens at noon"), o("salad", "🥗 Salad bar", ""), o("pizza", "🍕 Pizza", "By the slice")],
            min: 1,
            max: 2,
            ..Default::default()
        },
        Button { id: "skip".into(), label: "Not today".into(), ..Default::default() },
    ]
}

/// "ramen", "ramen and tacos".
fn and_list(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The /report form's boxes.
fn report_fields() -> Vec<ModalField> {
    vec![
        ModalField { id: "what".into(), label: "What happened?".into(), long: true, required: true, placeholder: "Tell the mods what you saw".into(), max: 1000 },
        ModalField { id: "where".into(), label: "Where".into(), placeholder: "#channel, or a link to the message".into(), ..Default::default() },
    ]
}

/// The tally line after a press.
fn tally(votes: &HashMap<String, bool>, name: &str, yes: bool) -> String {
    let y = votes.values().filter(|v| **v).count();
    format!("{name} voted {} · Yes {y} · No {}", if yes { "yes" } else { "no" }, votes.len() - y)
}

/// Answer /vote and its buttons from `bot`'s app, until it stops.
pub fn spawn_vote_bot(rt: &tokio::runtime::Handle, bot: Client) {
    // Ada works anywhere: people may install her for themselves.
    let chat: Vec<SlashCommand> = demo_commands(&bot.me()).into_iter().filter(|c| c.kind == CommandKind::Chat).collect();
    if let Err(e) = bot.set_dm_commands(chat) {
        tracing::warn!("demo app: {e}");
    }
    // And an activity for calls (example.com is reserved: nothing real there).
    let sketch = guild_core::activity::ActivityDef { name: "Sketch Together".into(), url: "https://example.com/sketch".into() };
    if let Err(e) = bot.set_activities(vec![sketch]) {
        tracing::warn!("demo app: {e}");
    }
    // Join the servers we're added to from Discover → Apps (what
    // guild-admind --accept-apps does).
    let mut invites = bot.app_invites();
    let joiner = bot.clone();
    rt.spawn(async move {
        loop {
            match invites.recv().await {
                Ok(i) => {
                    if let Err(e) = joiner.join_by_link(&i.url).await {
                        tracing::warn!("demo app: {e}");
                    }
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    });
    let mut asked = bot.interactions();
    rt.spawn(async move {
        // Votes per question (the bot's message), by voter.
        let mut votes: HashMap<u64, HashMap<String, bool>> = HashMap::new();
        loop {
            let i = match asked.recv().await {
                Ok(i) => i,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            let r = if !i.modal.is_empty() {
                // A /report form came back: thank them (it quotes nothing).
                bot.reply_to(&i, &format!("Thanks, {}: the mods will look.", i.author_name)).await.map(|_| ())
            } else if i.command == "report" {
                bot.open_modal(&i, "Report a problem", report_fields()).await.map(|_| ())
            } else if i.command == "vote" {
                let q = if i.args.is_empty() { "Yes or no?".to_string() } else { i.args.clone() };
                let b = |id: &str, label: &str, style: &str| (id.to_string(), label.to_string(), style.to_string());
                bot.reply_with_buttons(&i, &format!("📊 {q}"), vec![b("yes", "Yes", "success"), b("no", "No", "danger")]).await.map(|_| ())
            } else if i.command == "lunch" {
                bot.reply_with_components(&i, "🍽️ Lunch? Pick one or two (or reply /lunch tacos)", lunch_menu()).await.map(|_| ())
            } else if i.command.is_empty() && i.button == "where" {
                bot.reply_to(&i, &format!("{} picked {}", i.author_name, and_list(&i.selected))).await.map(|_| ())
            } else if i.command.is_empty() && i.button == "skip" {
                bot.reply_to(&i, &format!("{} skipped lunch", i.author_name)).await.map(|_| ())
            } else if i.command == "moon" {
                bot.reply_privately(&i, "🌔 Waxing gibbous, 87% lit. Moonrise 3:12 PM, so it'll wash out the faint meteors until it sets.").await.map(|_| ())
            } else if i.command == "quote" && !i.target_text.is_empty() {
                bot.reply_to(&i, &format!("📌 Saved: “{}” · {}", i.target_text, i.target_author_name)).await.map(|_| ())
            } else if i.command == "highfive" && !i.target_user_name.is_empty() {
                bot.reply_to(&i, &format!("🙌 High five from {} to {}", i.author_name, i.target_user_name)).await.map(|_| ())
            } else if i.command.is_empty() && (i.button == "yes" || i.button == "no") {
                let yes = i.button == "yes";
                let v = votes.entry(i.sent_at).or_default();
                v.insert(i.author.clone(), yes);
                bot.reply_to(&i, &tally(v, &i.author_name, yes)).await.map(|_| ())
            } else {
                Ok(())
            };
            if let Err(e) = r {
                tracing::warn!("demo vote bot: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn counts_the_latest_vote_each() {
        let mut v = HashMap::new();
        v.insert("a".to_string(), true);
        v.insert("b".to_string(), false);
        v.insert("a".to_string(), false);
        assert_eq!(tally(&v, "Ada", false), "Ada voted no · Yes 0 · No 2");
    }

    #[test]
    fn lunch() {
        assert!(guild_core::control::valid_buttons(&lunch_menu()));
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(and_list(&s(&["ramen", "tacos"])), "ramen and tacos");
        assert_eq!(and_list(&s(&["a", "b", "c"])), "a, b and c");
        assert_eq!(demo_commands(&Aci::new("x")).iter().filter(|c| c.kind != CommandKind::Chat).count(), 2);
    }
}
