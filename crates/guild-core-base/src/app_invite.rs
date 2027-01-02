//! What sigcord's apps (bots) and invites look like as plain messages: a
//! request to join a server, an installed app's answer, and a Signal group
//! invite link in a text.

/// The first Signal group invite link in `text`.
pub fn find_invite_url(text: &str) -> Option<String> {
    let i = text.find("https://signal.group/")?;
    let url: String = text[i..].chars().take_while(|c| !c.is_whitespace() && !matches!(c, '>' | ')' | '"')).collect();
    Some(url.trim_end_matches(['.', ',', ';']).to_string())
}

/// An installed app's answer, posted under our name where we used it:
/// "🤖 Ada · /weather Paris", then the answer.
pub fn app_answer_text(app: &str, used: &str, answer: &str) -> String {
    let t = format!("🤖 {app} · {used}\n{}", answer.trim());
    t.chars().take(4000).collect()
}

/// What asks an app's account to join: "🤖 Add to Server: link".
// Not translated: [`parse_app_invite`] reads it back, on the app's side.
pub fn app_invite_text(server_name: &str, url: &str) -> String {
    format!("🤖 Add to {server_name}: {url}")
}

/// (server name, invite link) of a request to join.
pub fn parse_app_invite(body: &str) -> Option<(String, String)> {
    let rest = body.strip_prefix("🤖 Add to ")?;
    let (name, link) = rest.rsplit_once(": ")?;
    let url = find_invite_url(link)?;
    (url == link.trim() && !name.trim().is_empty()).then(|| (name.trim().to_string(), url))
}
