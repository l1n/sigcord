//! Slash commands answered by programs: `--command weather=/usr/local/bin/weather`.
//! The program gets the interaction as JSON on stdin (never on its command
//! line or through a shell) and whatever it prints is the answer. It runs
//! with no arguments, for at most 10 seconds, four at a time.
//!
//! To put buttons under the answer, print JSON instead:
//! `{"text": "Pizza?", "buttons": [{"id": "yes", "label": "Yes"}]}`. A
//! press runs the same program again, with `button` set in its input. An
//! entry with `options` is a select menu instead:
//! `{"id": "where", "placeholder": "Where?", "options": [{"value": "tacos", "label": "Tacos"}], "min": 1, "max": 2}`;
//! a pick runs the program with `button` and `selected` (the values) set.
//! `"ephemeral": true` answers so that only the person who asked sees it
//! (sent to them 1:1; our apps show it in the channel). It has no buttons.
//!
//! `--kind NAME=message` makes `/NAME` a message command (in a message's
//! Apps menu, sent as a reply to it): the input then has `target_text`,
//! `target_author` and `target_author_name`. `--kind NAME=user` makes it a
//! user command (in a member's Apps menu, sent as `/NAME @them`): the input
//! has `target_user` and `target_user_name`.
//!
//! `--option NAME.OPT=TYPE` gives `/NAME` a typed option (Discord's
//! options), in the order given: TYPE is string, integer, number, boolean,
//! user, channel or role. Add `!` if it's needed, and `:a|b|c` for fixed
//! choices (`--option weather.units=string:metric|imperial`). Describe it
//! with `--describe NAME.OPT=TEXT`. `--suggest NAME.OPT=FILE` offers the
//! lines of FILE (up to 200) as it's typed, though other values are fine
//! too. Our apps filter them, so the bot never sees each keystroke. The file
//! is read again on every --interval, and a change is registered. People type `/weather city: Paris`, or
//! the values in order. The input then has `options` (members, channels
//! and roles as ids) and `option_labels` (their names). A use that doesn't
//! fit gets a private answer saying what to type, and the program isn't run.
//!
//! To ask the person for more, print a form instead:
//! `{"modal": {"title": "Report", "fields": [{"id": "what", "label": "What happened?", "long": true, "required": true}]}}`.
//! Their answers run the same program again, with `modal` and `values` set.

use guild_core::client::Client;
use guild_core::control::{Button, SelectOption};
use guild_core::manifest::{CommandKind, SlashCommand};
use guild_core::views::Interaction;
use guild_core::ServerId;
use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Debug, Default)]
pub struct Bot {
    /// Command name → what runs it and how it's listed.
    pub commands: BTreeMap<String, Cmd>,
    /// `--anywhere`: also answer the chat commands in 1:1 chats, so people
    /// can install the bot for themselves and use it in any chat.
    pub anywhere: bool,
    /// `--activity NAME=URL`: web pages people start in a call (Discord's
    /// activities), named in our listing.
    pub activities: Vec<guild_core::activity::ActivityDef>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cmd {
    pub program: String,
    pub description: String,
    pub usage: String,
    pub kind: CommandKind,
    pub options: Vec<guild_core::options::CommandOption>,
    /// Option name → a file of suggestions, one per line.
    pub suggest: BTreeMap<String, std::path::PathBuf>,
}

/// Suggestions from a file: one per line, trimmed, each once, at most 200
/// of up to 100 characters.
pub fn read_suggestions(path: &std::path::Path) -> std::io::Result<Vec<String>> {
    let text = std::fs::read_to_string(path)?;
    let mut out: Vec<String> = vec![];
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && l.chars().count() <= 100) {
        if !out.iter().any(|o| o == l) {
            out.push(l.to_string());
        }
        if out.len() == guild_core::options::MAX_SUGGESTIONS {
            break;
        }
    }
    Ok(out)
}

impl Bot {
    /// From `--command NAME=PROGRAM`, `--describe NAME=TEXT`,
    /// `--usage NAME=TEXT` and `--kind NAME=chat|message|user` arguments.
    pub fn from_args(args: &[String]) -> anyhow::Result<Bot> {
        let mut bot = Bot { anywhere: args.iter().any(|a| a == "--anywhere"), ..Default::default() };
        let pairs = |flag: &str| -> anyhow::Result<Vec<(String, String)>> {
            let mut out = vec![];
            let mut it = args.iter();
            while let Some(a) = it.next() {
                if a == flag {
                    let v = it.next().ok_or_else(|| anyhow::anyhow!("{flag} needs NAME=VALUE"))?;
                    let (n, x) = v.split_once('=').ok_or_else(|| anyhow::anyhow!("{flag} needs NAME=VALUE"))?;
                    out.push((n.trim().trim_start_matches('/').to_lowercase(), x.to_string()));
                }
            }
            Ok(out)
        };
        for (n, program) in pairs("--command")? {
            anyhow::ensure!(guild_core::manifest::valid_command_name(&n), "/{n} isn't a command name (a-z, 0-9, - and _)");
            bot.commands.insert(n, Cmd { program, ..Default::default() });
        }
        for (n, spec) in pairs("--option")? {
            use guild_core::options::{CommandOption, OptionKind};
            let (cmd, opt) = n.split_once('.').ok_or_else(|| anyhow::anyhow!("--option {n}: NAME.OPTION=TYPE"))?;
            let (kind, choices) = spec.split_once(':').unwrap_or((spec.as_str(), ""));
            let (kind, required) = match kind.trim().strip_suffix('!') {
                Some(k) => (k, true),
                None => (kind.trim(), false),
            };
            let kind = OptionKind::parse(kind).ok_or_else(|| anyhow::anyhow!("--option {n}: string, integer, number, boolean, user, channel or role"))?;
            let choices = choices.split('|').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
            let c = bot.commands.get_mut(cmd).ok_or_else(|| anyhow::anyhow!("--option {n}: no such --command"))?;
            c.options.push(CommandOption { name: opt.to_string(), kind, required, choices, ..Default::default() });
        }
        for (n, path) in pairs("--suggest")? {
            let (cmd, opt) = n.split_once('.').ok_or_else(|| anyhow::anyhow!("--suggest {n}: NAME.OPTION=FILE"))?;
            let c = bot.commands.get_mut(cmd).ok_or_else(|| anyhow::anyhow!("--suggest {n}: no such --command"))?;
            let o = c.options.iter().find(|o| o.name == opt).ok_or_else(|| anyhow::anyhow!("--suggest {n}: no such --option"))?;
            anyhow::ensure!(o.choices.is_empty(), "--suggest {n}: it has fixed choices already");
            read_suggestions(std::path::Path::new(&path)).map_err(|e| anyhow::anyhow!("--suggest {n}: {path}: {e}"))?;
            c.suggest.insert(opt.to_string(), path.into());
        }
        for (n, d) in pairs("--describe")? {
            if let Some((cmd, opt)) = n.split_once('.') {
                let c = bot.commands.get_mut(cmd).ok_or_else(|| anyhow::anyhow!("--describe {n}: no such --command"))?;
                c.options.iter_mut().find(|o| o.name == opt).ok_or_else(|| anyhow::anyhow!("--describe {n}: no such --option"))?.description = d;
                continue;
            }
            bot.commands.get_mut(&n).ok_or_else(|| anyhow::anyhow!("--describe {n}: no such --command"))?.description = d;
        }
        for (n, u) in pairs("--usage")? {
            bot.commands.get_mut(&n).ok_or_else(|| anyhow::anyhow!("--usage {n}: no such --command"))?.usage = u;
        }
        for (n, k) in pairs("--kind")? {
            let kind = CommandKind::parse(k.trim()).ok_or_else(|| anyhow::anyhow!("--kind {n}: chat, message or user"))?;
            bot.commands.get_mut(&n).ok_or_else(|| anyhow::anyhow!("--kind {n}: no such --command"))?.kind = kind;
        }
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if a == "--activity" {
                let v = it.next().ok_or_else(|| anyhow::anyhow!("--activity needs NAME=URL"))?;
                let (name, url) = v.split_once('=').ok_or_else(|| anyhow::anyhow!("--activity needs NAME=URL"))?;
                let def = guild_core::activity::ActivityDef { name: name.trim().to_string(), url: url.trim().to_string() };
                anyhow::ensure!(
                    guild_core::activity::valid(&def),
                    "--activity {v}: a name of up to 40 characters (no brackets) and an https address (no login or #)"
                );
                bot.activities.push(def);
            }
        }
        anyhow::ensure!(bot.activities.len() <= guild_core::activity::MAX_ACTIVITIES, "at most {} activities", guild_core::activity::MAX_ACTIVITIES);
        for (n, c) in &bot.commands {
            anyhow::ensure!(
                guild_core::options::valid_options(&c.options),
                "/{n}'s options: names a-z, 0-9, - and _, each once; needed ones first; choices only for string, integer or number"
            );
        }
        Ok(bot)
    }

    /// Register our commands in every server where we may (once each, or
    /// again if they changed).
    pub async fn register(&self, client: &Client) {
        if let Err(e) = client.set_activities(self.activities.clone()) {
            tracing::warn!("activities: {e}");
        }
        let me = client.me();
        let want: Vec<SlashCommand> = self
            .commands
            .iter()
            .map(|(n, c)| SlashCommand {
                name: n.clone(),
                description: c.description.clone(),
                usage: c.usage.clone(),
                bot: me.clone(),
                kind: c.kind,
                options: c
                    .options
                    .iter()
                    .map(|o| {
                        let mut o = o.clone();
                        if let Some(path) = c.suggest.get(&o.name) {
                            match read_suggestions(path) {
                                Ok(v) => o.suggestions = v,
                                Err(e) => tracing::warn!("/{n} {}: {}: {e}", o.name, path.display()),
                            }
                        }
                        o
                    })
                    .collect(),
                ..Default::default()
            })
            .collect();
        if self.anywhere {
            let chat: Vec<SlashCommand> = want.iter().filter(|c| c.kind == guild_core::manifest::CommandKind::Chat).cloned().collect();
            if let Err(e) = client.set_dm_commands(chat) {
                tracing::warn!("answering in 1:1 chats: {e}");
            }
        }
        for s in client.servers().into_iter().filter(|s| s.id != guild_core::HOME) {
            let sid = ServerId(s.id.clone());
            let Some(m) = client.manifest(&sid) else { continue };
            if !m.permissions_of(&me).contains(guild_core::Permissions::MANAGE_WEBHOOKS) {
                continue;
            }
            let have: Vec<SlashCommand> = m.commands.iter().filter(|c| c.bot == me).cloned().collect();
            if have != want {
                match client.register_command_list(&sid, &me, want.clone()).await {
                    Ok(()) => tracing::info!("{}: registered {} commands", s.name, want.len()),
                    Err(e) => tracing::warn!("{}: couldn't register commands: {e}", s.name),
                }
            }
        }
    }

    /// Keep our app listing (`--listing`) in every directory channel we can
    /// see: posted where it's missing or out of date.
    pub async fn list(&self, client: &Client, description: &str) {
        let commands: Vec<String> = self.commands.keys().cloned().collect();
        let me = client.me();
        for d in client.directories() {
            let Ok(g) = guild_core::GroupId::from_base64(&d.group) else { continue };
            let want = client.app_listing(description, &commands);
            if client.messages(&g, 200, None).iter().any(|m| m.author == me.0 && !m.deleted && m.body == want) {
                continue;
            }
            match client.post_app_listing(&g, description, &commands).await {
                Ok(_) => tracing::info!("listed in {} #{}", d.server, d.channel),
                Err(e) => tracing::warn!("couldn't list in {} #{}: {e}", d.server, d.channel),
            }
        }
    }

    /// Answer interactions until the client stops.
    pub async fn run(self, client: Client) {
        let mut rx = client.interactions();
        let slots = Arc::new(tokio::sync::Semaphore::new(4));
        // Which command made each answer with buttons, for their presses.
        let origin: Arc<std::sync::Mutex<BTreeMap<(String, u64), String>>> = Default::default();
        loop {
            let i = match rx.recv().await {
                Ok(i) => i,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("dropped {n} commands (too many at once)");
                    continue;
                }
                Err(_) => return,
            };
            let command = if !i.modal.is_empty() {
                origin.lock().unwrap().get(&(format!("modal:{}", i.modal), 0)).cloned()
            } else if !i.button.is_empty() {
                origin.lock().unwrap().get(&(i.group.clone(), i.sent_at)).cloned()
            } else {
                Some(i.command.clone())
            };
            let Some(command) = command else { continue };
            let Some(program) = self.commands.get(&command).map(|c| c.program.clone()) else { continue };
            // Typed in Signal's app, perhaps: say what it takes.
            if !i.invalid.is_empty() && i.button.is_empty() && i.modal.is_empty() {
                let usage = self.commands.get(&command).map(|c| if c.usage.is_empty() { guild_core::options::usage(&c.options) } else { c.usage.clone() }).unwrap_or_default();
                let _ = client.reply_privately(&i, &format!("⚠️ {}. Try: /{command} {usage}", i.invalid)).await;
                continue;
            }
            let origin = origin.clone();
            let Ok(permit) = slots.clone().try_acquire_owned() else {
                let _ = client.reply_to(&i, "Busy just now: try again in a moment.").await;
                continue;
            };
            let c = client.clone();
            tokio::spawn(async move {
                let out = match answer(&program, &i).await {
                    Ok(t) if t.trim().is_empty() => return,
                    Ok(t) => Ok(t),
                    Err(e) => Err(e),
                };
                if let Some(Ok((title, fields))) = out.as_ref().ok().and_then(|t| parse_modal(t)) {
                    match c.open_modal(&i, &title, fields).await {
                        Ok(id) => {
                            let mut o = origin.lock().unwrap();
                            if o.len() >= 10_000 {
                                o.clear();
                            }
                            o.insert((format!("modal:{id}"), 0), command);
                        }
                        Err(e) => tracing::warn!("/{command}: couldn't open a form: {e}"),
                    }
                    drop(permit);
                    return;
                }
                let (text, buttons, private) = match out {
                    Ok(t) => parse_answer(&t),
                    Err(e) => {
                        tracing::warn!("/{command}: {e}");
                        ("Sorry, that didn't work.".to_string(), vec![], true)
                    }
                };
                let sent = if private {
                    c.reply_privately(&i, &text).await
                } else if buttons.is_empty() {
                    c.reply_to(&i, &text).await
                } else {
                    c.reply_with_components(&i, &text, buttons).await
                };
                match sent {
                    Ok(at) => {
                        let mut o = origin.lock().unwrap();
                        if o.len() >= 10_000 {
                            o.clear();
                        }
                        o.insert((i.group.clone(), at), command);
                    }
                    Err(e) => tracing::warn!("/{command}: couldn't answer: {e}"),
                }
                drop(permit);
            });
        }
    }
}

/// A program's output: plain text, or `{"text", "buttons", "ephemeral"}`
/// JSON (an entry with `options` is a select menu). Returns the text, the
/// buttons and whether only the asker should see it.
pub fn parse_answer(out: &str) -> (String, Vec<Button>, bool) {
    let t = out.trim();
    let v: Option<serde_json::Value> = t.starts_with('{').then(|| serde_json::from_str(t).ok()).flatten();
    let Some(text) = v.as_ref().and_then(|v| v.get("text")).and_then(|x| x.as_str()) else { return (out.to_string(), vec![], false) };
    if v.as_ref().and_then(|v| v.get("ephemeral")).and_then(|x| x.as_bool()) == Some(true) {
        return (text.to_string(), vec![], true);
    }
    let s = |b: &serde_json::Value, k: &str| b.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let n = |b: &serde_json::Value, k: &str| b.get(k).and_then(|x| x.as_u64()).map(|x| x.min(255) as u8).unwrap_or(0);
    let button = |b: &serde_json::Value| {
        let options: Vec<SelectOption> = b
            .get("options")
            .and_then(|o| o.as_array())
            .map(|a| a.iter().map(|o| SelectOption { value: s(o, "value"), label: s(o, "label"), description: s(o, "description") }).collect())
            .unwrap_or_default();
        let label = if options.is_empty() { s(b, "label") } else { Some(s(b, "placeholder")).filter(|p| !p.is_empty()).unwrap_or_else(|| s(b, "label")) };
        Button { id: s(b, "id"), label, style: s(b, "style"), options, min: n(b, "min"), max: n(b, "max") }
    };
    let buttons = v.as_ref().and_then(|v| v.get("buttons")).and_then(|b| b.as_array()).map(|a| a.iter().map(button).collect()).unwrap_or_default();
    (text.to_string(), buttons, false)
}

/// A program's form, if its output is `{"modal": {"title", "fields"}}`.
pub fn parse_modal(out: &str) -> Option<Result<(String, Vec<guild_core::modal::ModalField>), String>> {
    let t = out.trim();
    let v: serde_json::Value = serde_json::from_str(t).ok().filter(|_| t.starts_with('{'))?;
    let m = v.get("modal")?;
    let title = m.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let fields = serde_json::from_value(m.get("fields").cloned().unwrap_or_default()).map_err(|e| e.to_string());
    Some(fields.map(|f| (title, f)))
}

/// Run `program` on one interaction: JSON in, its output back.
pub async fn answer(program: &str, i: &Interaction) -> anyhow::Result<String> {
    let mut child = tokio::process::Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let input = serde_json::to_vec(i)?;
    let mut stdin = child.stdin.take().expect("piped");
    let mut stdout = child.stdout.take().expect("piped");
    let run = async {
        stdin.write_all(&input).await?;
        drop(stdin);
        let mut out = Vec::new();
        (&mut stdout).take(64 * 1024).read_to_end(&mut out).await?;
        let status = child.wait().await?;
        anyhow::ensure!(status.success(), "exited with {status}");
        Ok::<_, anyhow::Error>(String::from_utf8_lossy(&out).into_owned())
    };
    tokio::time::timeout(Duration::from_secs(10), run).await.map_err(|_| anyhow::anyhow!("took over 10 s"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_with_forms() {
        let (t, f) = parse_modal(r#"{"modal": {"title": "Report", "fields": [{"id": "what", "label": "What?", "long": true, "required": true}]}}"#).unwrap().unwrap();
        assert_eq!((t.as_str(), f.len(), f[0].long, f[0].required), ("Report", 1, true, true));
        assert!(parse_modal("plain text").is_none());
        assert!(parse_modal(r#"{"text": "hi"}"#).is_none());
    }

    #[test]
    fn answers_with_buttons() {
        assert_eq!(parse_answer("just text\n"), ("just text\n".to_string(), vec![], false));
        assert_eq!(parse_answer(r#"{"text": "psst", "ephemeral": true, "buttons": [{"id": "y", "label": "Y"}]}"#), ("psst".to_string(), vec![], true));
        let (t, b, _) = parse_answer(r#"{"text": "Pizza?", "buttons": [{"id": "y", "label": "Yes", "style": "success"}]}"#);
        assert_eq!((t.as_str(), b), ("Pizza?", vec![Button { id: "y".into(), label: "Yes".into(), style: "success".into(), ..Default::default() }]));
        assert_eq!(parse_answer("{not json").1, vec![]);
        let (_, b, _) = parse_answer(
            r#"{"text": "Lunch?", "buttons": [{"id": "where", "placeholder": "Where?", "min": 1, "max": 2, "options": [{"value": "tacos", "label": "Tacos", "description": "Tuesday"}, {"value": "ramen", "label": "Ramen"}]}]}"#,
        );
        assert_eq!((b[0].label.as_str(), b[0].min, b[0].max, b[0].options.len()), ("Where?", 1, 2, 2));
        assert_eq!((b[0].options[0].value.as_str(), b[0].options[0].description.as_str()), ("tacos", "Tuesday"));
        assert!(guild_core::control::valid_buttons(&b));
    }

    #[test]
    fn arguments() {
        let a = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let b = Bot::from_args(&a("--command /Weather=/bin/w --describe weather=Forecast --usage weather=<city> --command translate=/bin/t --kind translate=message")).unwrap();
        assert_eq!(b.commands["weather"], Cmd { program: "/bin/w".into(), description: "Forecast".into(), usage: "<city>".into(), kind: CommandKind::Chat, ..Default::default() });
        assert_eq!(b.commands["translate"].kind, CommandKind::Message);
        assert!(Bot::from_args(&a("--command bad!=x")).is_err());
        assert!(Bot::from_args(&a("--describe nope=x")).is_err());
        assert!(Bot::from_args(&a("--command t=/bin/t --kind t=sideways")).is_err());
        let b = Bot::from_args(&["--activity".into(), "Sketch Together=https://sketch.example/play".into()]).unwrap();
        assert_eq!(b.activities, [guild_core::activity::ActivityDef { name: "Sketch Together".into(), url: "https://sketch.example/play".into() }]);
        assert!(Bot::from_args(&a("--activity x=http://plain.example")).is_err());
        assert!(Bot::from_args(&a("--activity x=https://bank.example@evil.example")).is_err());

        use guild_core::options::OptionKind;
        let b = Bot::from_args(&a("--command w=/bin/w --option w.city=string! --option w.units=string:metric|imperial --option w.days=integer --describe w.city=Which_city")).unwrap();
        let o = &b.commands["w"].options;
        assert_eq!(o.iter().map(|o| (o.name.as_str(), o.kind, o.required)).collect::<Vec<_>>(), [("city", OptionKind::String, true), ("units", OptionKind::String, false), ("days", OptionKind::Integer, false)]);
        assert_eq!((o[0].description.as_str(), o[1].choices.clone()), ("Which_city", vec!["metric".to_string(), "imperial".into()]));
        assert!(Bot::from_args(&a("--command w=/bin/w --option w.city=place")).is_err(), "no such type");
        assert!(Bot::from_args(&a("--command w=/bin/w --option w.a=string --option w.b=user!")).is_err(), "needed ones first");
        assert!(Bot::from_args(&a("--command w=/bin/w --option w.who=user:x|y")).is_err(), "choices only for text and numbers");
        assert!(Bot::from_args(&a("--option nope.a=string")).is_err());

        let dir = std::env::temp_dir().join(format!("sg-suggest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("cities.txt");
        std::fs::write(&f, "Paris\n\n  Oslo \nParis\n").unwrap();
        assert_eq!(read_suggestions(&f).unwrap(), ["Paris", "Oslo"]);
        let ok = Bot::from_args(&a(&format!("--command w=/bin/w --option w.city=string --suggest w.city={}", f.display()))).unwrap();
        assert_eq!(ok.commands["w"].suggest["city"], f);
        assert!(Bot::from_args(&a("--command w=/bin/w --option w.city=string --suggest w.city=/no/such/file")).is_err());
        assert!(Bot::from_args(&a(&format!("--command w=/bin/w --option w.u=string:a|b --suggest w.u={}", f.display()))).is_err(), "not with fixed choices");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn runs_programs_with_json_on_stdin() {
        let dir = std::env::temp_dir().join(format!("sg-bot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("echo.sh");
        std::fs::write(&script, "#!/bin/sh\nprintf 'got: '\ncat\n").unwrap();
        let slow = dir.join("slow.sh");
        std::fs::write(&slow, "#!/bin/sh\nexec sleep 30\n").unwrap();
        let fail = dir.join("fail.sh");
        std::fs::write(&fail, "#!/bin/sh\nexit 3\n").unwrap();
        for f in [&script, &slow, &fail] {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let i = Interaction { command: "echo".into(), args: "$(rm -rf /) hi".into(), ..Default::default() };
        let out = answer(script.to_str().unwrap(), &i).await.unwrap();
        assert!(out.starts_with("got: {") && out.contains("\"args\":\"$(rm -rf /) hi\""), "{out}");
        assert!(answer(fail.to_str().unwrap(), &i).await.is_err());
        let t = std::time::Instant::now();
        assert!(answer(slow.to_str().unwrap(), &i).await.is_err());
        // Cut off at 10 s, not left to finish its 30 (with room for a busy
        // machine).
        assert!(t.elapsed() < Duration::from_secs(25));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Join the servers people add us to (`--accept-apps`): at most one every
/// 30 seconds, and not past 200 servers.
pub async fn accept_apps(client: Client) {
    let mut rx = client.app_invites();
    let mut last: Option<std::time::Instant> = None;
    loop {
        let inv = match rx.recv().await {
            Ok(i) => i,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => return,
        };
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30)) || client.servers().len() > 200 {
            tracing::info!("not joining {} for {} just now", inv.server_name, inv.from_name);
            continue;
        }
        last = Some(std::time::Instant::now());
        match client.join_by_link(&inv.url).await {
            Ok(_) => tracing::info!("{} added us to {}", inv.from_name, inv.server_name),
            Err(e) => tracing::warn!("joining {} failed: {e}", inv.server_name),
        }
    }
}

