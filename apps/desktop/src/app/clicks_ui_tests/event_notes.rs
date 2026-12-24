//! An event's reminder carries core's tag, `event:{id}` (the phone's id
//! too): a click finds the event's server and opens its Events, from
//! wherever we are. Its tag was the server's, so two reminders from one
//! server replaced each other.

use super::*;
use guild_core::client::EventSpec;

#[gpui_kit::test]
fn an_events_reminder_opens_its_servers_events(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let sid = s.demo.server.clone();
    let spec = EventSpec { name: "Movie night".into(), description: String::new(), start: notify::now_ms() + 3_600_000, end: None, channel: None, location: Some("The roof".into()) };
    let id = s.runtime.block_on(s.demo.you.create_event(&sid, spec)).unwrap();
    s.update(|a, _, cx| a.select_server(HOME.into(), cx));
    s.until("home", |a| a.selected_server == HOME);
    s.update(|a, _, cx| a.open_notified(&format!("event:{id}"), cx));
    s.until("its server's Events", |a| a.selected_server == sid.0 && !a.events_pending);
}
