//! Photos to load an app with, to measure what its pictures cost
//! (docs/design/picture-memory.md, Measuring it): a camera's size, each its
//! own file, and quick to make by the hundred.

use crate::client::Client;
use crate::ids::GroupId;
use crate::mock::MockNetwork;
use std::path::Path;
use std::time::Duration;

/// A 12-megapixel camera's, on its side.
pub const SIZE: (u32, u32) = (4000, 3000);

/// `n` JPEGs of [`SIZE`]: a few soft pictures, encoded once, and each
/// file's own by a value of its quantisation table that nobody sees.
pub fn jpegs(n: usize) -> Vec<Vec<u8>> {
    jpegs_of(n, SIZE)
}

/// The same at another size.
pub fn jpegs_of(n: usize, size: (u32, u32)) -> Vec<Vec<u8>> {
    let kinds: Vec<Vec<u8>> = (0..n.min(6)).map(|k| soft(k, size)).collect();
    (0..n)
        .map(|i| {
            let mut jpeg = kinds[i % kinds.len()].clone();
            let table = jpeg.windows(2).position(|w| w == [0xFF, 0xDB]).expect("a JPEG has a quantisation table") + 5;
            // From the finest detail back: these pictures have none.
            jpeg[table + 63 - i % 32] = 40 + (i / 32) as u8;
            jpeg
        })
        .collect()
}

/// `from` posts `n` of them in `group`, "photo 0" first, by way of `dir`,
/// without the seconds the phones' demo takes to upload each.
pub async fn post(net: &MockNetwork, from: &Client, group: &GroupId, n: usize, dir: &Path) -> anyhow::Result<()> {
    let slow = net.set_upload_delay(Duration::ZERO);
    let done = post_all(from, group, n, dir).await;
    net.set_upload_delay(slow);
    done
}

async fn post_all(from: &Client, group: &GroupId, n: usize, dir: &Path) -> anyhow::Result<()> {
    let made = tokio::task::spawn_blocking(move || jpegs(n)).await?;
    for (i, jpeg) in made.iter().enumerate() {
        let file = dir.join(format!("photo-{i}.jpg"));
        std::fs::write(&file, jpeg)?;
        let sent = from.send_attachment(group, &file.to_string_lossy(), &format!("photo {i}")).await;
        let _ = std::fs::remove_file(&file);
        sent?;
    }
    Ok(())
}

fn soft(kind: usize, size: (u32, u32)) -> Vec<u8> {
    let small = image::RgbImage::from_fn(8, 6, |x, y| {
        let v = |k: usize| ((x as usize * 53 + y as usize * 97 + kind * 71 + k * 131) * 37 % 256) as u8;
        image::Rgb([v(0), v(1), v(2)])
    });
    let big = image::DynamicImage::ImageRgb8(small).resize_exact(size.0, size.1, image::imageops::FilterType::Triangle);
    let mut out = std::io::Cursor::new(Vec::new());
    big.write_to(&mut out, image::ImageFormat::Jpeg).expect("a JPEG");
    out.into_inner()
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_is_a_whole_photo_of_its_own() {
        let made = super::jpegs(40);
        let different: std::collections::HashSet<&Vec<u8>> = made.iter().collect();
        assert_eq!(different.len(), 40);
        for i in [0, 39] {
            let p = image::load_from_memory(&made[i]).unwrap();
            assert_eq!((p.width(), p.height()), super::SIZE);
        }
    }
}
