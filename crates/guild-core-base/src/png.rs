//! A tiny RGBA PNG encoder plus procedurally drawn emoji, so demo mode and
//! tests have real images without shipping binary assets.

use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for b in data {
        crc = table[((crc ^ *b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut c = kind.to_vec();
    c.extend_from_slice(data);
    out.extend_from_slice(&c);
    out.extend_from_slice(&crc32(&c).to_be_bytes());
}

/// Encode RGBA8 pixels (row-major) as PNG.
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(rgba.len(), (width * height * 4) as usize);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks((width * 4) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(&raw).expect("in-memory");
    chunk(&mut out, b"IDAT", &z.finish().expect("in-memory"));
    chunk(&mut out, b"IEND", &[]);
    out
}

#[derive(Clone, Copy)]
pub enum Face {
    Smile,
    Eyes,
    Heart,
    Star,
    Rocket,
}

/// Draw a simple round emoji: a coloured disc with a face or glyph.
pub fn draw_emoji(size: u32, color: u32, face: Face) -> Vec<u8> {
    encode_rgba(size, size, &draw_emoji_rgba(size, color, face))
}

/// [`draw_emoji`]'s pixels, RGBA8, before encoding.
pub fn draw_emoji_rgba(size: u32, color: u32, face: Face) -> Vec<u8> {
    let (r0, g0, b0) = (((color >> 16) & 0xFF) as f32, ((color >> 8) & 0xFF) as f32, (color & 0xFF) as f32);
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let dark = [30u8, 22, 40];
    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5) / s * 2.0 - 1.0;
            let fy = (y as f32 + 0.5) / s * 2.0 - 1.0;
            let d = (fx * fx + fy * fy).sqrt();
            let i = ((y * size + x) * 4) as usize;
            let edge = ((0.96 - d) * s * 0.5).clamp(0.0, 1.0);
            if edge <= 0.0 {
                continue;
            }
            // soft top-left highlight
            let shade = 1.0 + 0.25 * (-(fx + fy) * 0.5).max(-0.6);
            let mut c = [(r0 * shade).min(255.0) as u8, (g0 * shade).min(255.0) as u8, (b0 * shade).min(255.0) as u8];
            let ink = match face {
                Face::Smile => {
                    let eye = ((fx.abs() - 0.32).powi(2) + (fy + 0.25).powi(2)).sqrt() < 0.11;
                    let mouth_r = (fx * fx + (fy - 0.0).powi(2)).sqrt();
                    let mouth = fy > 0.12 && (mouth_r - 0.5).abs() < 0.07;
                    eye || mouth
                }
                Face::Eyes => {
                    let ring = ((fx.abs() - 0.36).powi(2) + (fy + 0.05).powi(2)).sqrt();
                    if ring < 0.3 && ring > 0.12 {
                        c = [250, 245, 230];
                        false
                    } else {
                        ring <= 0.12 || (fy > 0.3 && fy < 0.55 && fx.abs() < 0.12 - (fy - 0.3) * 0.4)
                    }
                }
                Face::Heart => {
                    let (hx, hy) = (fx * 1.25, -fy * 1.25 + 0.25);
                    let v = (hx * hx + hy * hy - 0.35).powi(3) - hx * hx * hy.powi(3);
                    if v < 0.0 {
                        c = [250, 250, 255];
                    }
                    false
                }
                Face::Star => {
                    let a = fy.atan2(fx);
                    let rr = 0.38 + 0.2 * (5.0 * a + std::f32::consts::FRAC_PI_2).cos();
                    if d < rr {
                        c = [255, 236, 120];
                    }
                    false
                }
                Face::Rocket => {
                    let body = (fx.abs() < 0.16 && fy > -0.45 && fy < 0.35) || (fy <= -0.45 && fy > -0.62 && fx.abs() < 0.16 * (fy + 0.62) / 0.17);
                    let fin = fy > 0.15 && fy < 0.45 && fx.abs() < 0.32 && fx.abs() > 0.14 && (fy - 0.15) > (fx.abs() - 0.14) * 0.6;
                    let flame = fy >= 0.35 && fy < 0.62 && fx.abs() < 0.1 * (0.62 - fy) / 0.27;
                    if flame {
                        c = [255, 170, 60];
                    } else if body || fin {
                        c = [240, 240, 250];
                    }
                    false
                }
            };
            if ink {
                c = dark;
            }
            px[i] = c[0];
            px[i + 1] = c[1];
            px[i + 2] = c[2];
            px[i + 3] = (edge * 255.0) as u8;
        }
    }
    px
}

/// Encode RGBA8 frames of one size as an APNG that loops forever, each
/// shown for `delay_ms`: Signal's animated sticker format, so the demo
/// has animated stickers without shipping any.
pub fn encode_apng(width: u32, height: u32, frames: &[Vec<u8>], delay_ms: u16) -> Vec<u8> {
    let timed: Vec<(&[u8], u16)> = frames.iter().map(|f| (f.as_slice(), delay_ms)).collect();
    apng(width, height, &timed, Compression::fast())
}

/// [`encode_apng`] with each frame's own delay, packed as small as flate2
/// goes: a Discord emoji made a sticker has to fit Signal's 300 KB.
pub fn encode_apng_timed(width: u32, height: u32, frames: &[(&[u8], u16)]) -> Vec<u8> {
    apng(width, height, frames, Compression::best())
}

fn apng(width: u32, height: u32, frames: &[(&[u8], u16)], level: Compression) -> Vec<u8> {
    assert!(!frames.is_empty());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    let mut actl = (frames.len() as u32).to_be_bytes().to_vec();
    actl.extend_from_slice(&0u32.to_be_bytes());
    chunk(&mut out, b"acTL", &actl);
    let mut seq = 0u32;
    for (i, (rgba, delay_ms)) in frames.iter().enumerate() {
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        let mut fctl = seq.to_be_bytes().to_vec();
        seq += 1;
        for v in [width, height, 0, 0] {
            fctl.extend_from_slice(&v.to_be_bytes());
        }
        fctl.extend_from_slice(&delay_ms.to_be_bytes());
        fctl.extend_from_slice(&1000u16.to_be_bytes());
        fctl.extend_from_slice(&[0, 0]);
        chunk(&mut out, b"fcTL", &fctl);
        let mut raw = Vec::with_capacity(rgba.len() + height as usize);
        for row in rgba.chunks((width * 4) as usize) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut z = ZlibEncoder::new(Vec::new(), level);
        z.write_all(&raw).expect("in-memory");
        let data = z.finish().expect("in-memory");
        if i == 0 {
            chunk(&mut out, b"IDAT", &data);
        } else {
            let mut fdat = seq.to_be_bytes().to_vec();
            seq += 1;
            fdat.extend_from_slice(&data);
            chunk(&mut out, b"fdAT", &fdat);
        }
    }
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A [`draw_emoji`] that bounces: `frames` frames, the disc (a little
/// smaller, so it stays inside) moving up and down, as an APNG.
pub fn bouncing_emoji(size: u32, color: u32, face: Face, frames: usize) -> Vec<u8> {
    let inner = size * 5 / 6;
    let disc = draw_emoji_rgba(inner, color, face);
    let margin = ((size - inner) / 2) as i64;
    let shots: Vec<Vec<u8>> = (0..frames)
        .map(|k| {
            let dy = ((k as f32 / frames as f32 * std::f32::consts::TAU).sin() * margin as f32).round() as i64;
            let mut px = vec![0u8; (size * size * 4) as usize];
            for y in 0..inner as i64 {
                let to = y + margin + dy;
                if (0..size as i64).contains(&to) {
                    let (from, at) = ((y as usize) * inner as usize * 4, (to as usize * size as usize + margin as usize) * 4);
                    px[at..at + inner as usize * 4].copy_from_slice(&disc[from..from + inner as usize * 4]);
                }
            }
            px
        })
        .collect();
    encode_apng(size, size, &shots, 80)
}
