//! Files that Signal has deleted (docs/design/files-again.md), for the
//! pictures of what a chat shows in their place.

use crate::backend::Attachment;
use crate::ids::{now_ms, Aci, GroupId};
use crate::mock::MockNetwork;

/// `from` posted these in `group`, and nobody here has downloaded them: a
/// wide picture, a voice message, a file and a photo, the newest. In that
/// order.
pub fn post(net: &MockNetwork, from: &Aci, group: &GroupId) -> Vec<Attachment> {
    let file = |kind: &str, name: &str, size: u64| Attachment { file_name: Some(name.into()), size, ..net.put_attachment(vec![0; 64], kind) };
    let all = vec![
        ("The whole street, from the roof", Attachment { width: 2400, height: 400, ..file("image/jpeg", "street.jpg", 1_400_000) }),
        ("", Attachment { voice: true, ..file("audio/aac", "voice.m4a", 88_000) }),
        ("The list of who brings what", file("application/pdf", "picnic.pdf", 240_000)),
        ("And this was the view that night", Attachment { width: 1600, height: 1200, ..file("image/jpeg", "view.jpg", 2_300_000) }),
    ];
    let now = now_ms();
    for (i, (text, a)) in all.iter().enumerate() {
        net.post_deleted(from, group, now + i as u64, text, a.clone());
    }
    all.into_iter().map(|(_, a)| a).collect()
}
