//! A chat's words are core's (guild_core::chat_words, search, the phone's
//! too): the composer's placeholder and the line under files waiting for a
//! new message, and the search box's placeholder. The computer's box kept
//! "Message #general" with a file waiting and said nothing of captions.

use super::*;

/// A file waits above the channel's composer: the box asks for a caption
/// and core's line sits under it; a view-once takes none, and a new chat
/// gives the placeholder back.
#[gpui_kit::test]
fn waiting_files_say_cores_caption_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let dir = std::env::temp_dir().join(format!("sg-chat-words-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("owl.jpg");
    std::fs::write(&path, [0u8; 2100]).unwrap();
    let said = |s: &Sweep| {
        let app = s.app();
        let input = s.cx.read(|cx| app.read(cx).composer.clone());
        s.vcx().update(|_, cx| input.read(cx).presentation().placeholder().to_string())
    };
    s.draw();
    assert_eq!(said(&s), "Message #general");

    s.update(|a, _, cx| {
        a.pending_files.push(PendingFile { path: path.clone(), size: 2100, photos: None });
        cx.notify();
    });
    s.draw();
    // Drawn once more: the placeholder follows what the last frame staged.
    s.draw();
    assert_eq!(said(&s), guild_core::chat_words::waiting_placeholder(false));
    assert_eq!(said(&s), "Add a caption");
    assert!(s.vcx().debug_bounds("waiting-line").is_some(), "core's line under the file");

    // One photo may go view-once: then no caption.
    s.update(|a, _, cx| {
        a.view_once = true;
        cx.notify();
    });
    s.draw();
    s.draw();
    assert_eq!(said(&s), "View-once media has no caption");

    s.update(|a, _, cx| {
        a.pending_files.clear();
        a.view_once = false;
        cx.notify();
    });
    s.draw();
    s.draw();
    assert_eq!(said(&s), "Message #general");
    assert!(s.vcx().debug_bounds("waiting-line").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search box names the open server, in core's words ("Search Night
/// Owls"), and Signal from Home.
#[gpui_kit::test]
fn the_search_box_says_cores_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.draw();
    let app = s.app();
    let said = |s: &Sweep| {
        let input = s.cx.read(|cx| app.read(cx).search_input.clone());
        s.vcx().update(|_, cx| input.read(cx).presentation().placeholder().to_string())
    };
    let server = s.cx.read(|cx| app.read(cx).server_name());
    assert_eq!(said(&s), guild_core::search::placeholder(Some(&server)));
    assert_eq!(said(&s), format!("Search {server}"));
    s.update(|a, _, cx| a.select_server(HOME.into(), cx));
    s.draw();
    assert_eq!(said(&s), "Search Signal");
}
