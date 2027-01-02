//! Draw lists: a styled tile, ready to paint, and the compact binary form
//! the apps read (GPUI paths on the desktop, a Flutter CustomPainter on
//! phones).
//!
//! ```text
//! "SGMT" | version u8 = 2 | z u8 | x u32 | y u32
//! items u16, each:
//!   kind u8 (0 fill, 1 line) | colour u32 (0xRRGGBBAA) | width f32 | growth f32 | from f32
//!   paths u32, each: points u32, then (x i16, y i16) per point
//! labels u16, each:
//!   x i16 | y i16 | size u8 | colour u32 | rank u8 | text length u16 | UTF-8
//! ```
//!
//! Everything is little-endian. Coordinates are in tile units, 0..4096
//! across the tile (a little past the edges where features spill over).
//! A line's width is in pixels for a 256-pixel tile at the tile's zoom;
//! drawn at another zoom, it's `width * growth^(zoom - z)`. Fills are
//! nonzero-wound: holes run the other way round from their outer ring,
//! and follow it. An item isn't drawn at a zoom under its `from`.

pub const MAGIC: &[u8; 4] = b"SGMT";
pub const VERSION: u8 = 2;
/// Tile units across a tile.
pub const EXTENT: i32 = 4096;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub fill: bool,
    /// 0xRRGGBBAA.
    pub color: u32,
    pub width: f32,
    pub growth: f32,
    /// Not drawn further out than this.
    pub from: f32,
    pub paths: Vec<Vec<(i16, i16)>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub x: i16,
    pub y: i16,
    /// Text size in pixels.
    pub size: u8,
    pub color: u32,
    /// Lower is more important (drawn first, so it wins a collision).
    pub rank: u8,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawList {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub items: Vec<Item>,
    pub labels: Vec<Label>,
}

impl DrawList {
    pub fn encode(&self) -> Vec<u8> {
        let points: usize = self.items.iter().map(|i| i.paths.iter().map(|p| p.len() * 4 + 4).sum::<usize>() + 21).sum();
        let mut out = Vec::with_capacity(16 + points + self.labels.len() * 32);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.push(self.z);
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.y.to_le_bytes());
        out.extend_from_slice(&(self.items.len().min(u16::MAX as usize) as u16).to_le_bytes());
        for it in self.items.iter().take(u16::MAX as usize) {
            out.push(if it.fill { 0 } else { 1 });
            out.extend_from_slice(&it.color.to_le_bytes());
            out.extend_from_slice(&it.width.to_le_bytes());
            out.extend_from_slice(&it.growth.to_le_bytes());
            out.extend_from_slice(&it.from.to_le_bytes());
            out.extend_from_slice(&(it.paths.len() as u32).to_le_bytes());
            for p in &it.paths {
                out.extend_from_slice(&(p.len() as u32).to_le_bytes());
                for (x, y) in p {
                    out.extend_from_slice(&x.to_le_bytes());
                    out.extend_from_slice(&y.to_le_bytes());
                }
            }
        }
        out.extend_from_slice(&(self.labels.len().min(u16::MAX as usize) as u16).to_le_bytes());
        for l in self.labels.iter().take(u16::MAX as usize) {
            out.extend_from_slice(&l.x.to_le_bytes());
            out.extend_from_slice(&l.y.to_le_bytes());
            out.push(l.size);
            out.extend_from_slice(&l.color.to_le_bytes());
            out.push(l.rank);
            let text: String = l.text.chars().take(64).collect();
            out.extend_from_slice(&(text.len() as u16).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        out
    }

    // Not translated: for the log.
    pub fn decode(b: &[u8]) -> Result<DrawList, String> {
        let mut r = Reader { b, i: 0 };
        if r.take(4)? != MAGIC {
            return Err("not a draw list".into());
        }
        if r.u8()? != VERSION {
            return Err("unknown draw list version".into());
        }
        let (z, x, y) = (r.u8()?, r.u32()?, r.u32()?);
        let mut items = vec![];
        for _ in 0..r.u16()? {
            let fill = r.u8()? == 0;
            let (color, width, growth, from) = (r.u32()?, f32::from_bits(r.u32()?), f32::from_bits(r.u32()?), f32::from_bits(r.u32()?));
            let n = r.u32()? as usize;
            let mut paths = Vec::with_capacity(n.min(1 << 16));
            for _ in 0..n {
                let m = r.u32()? as usize;
                if m > r.left() / 4 {
                    return Err("truncated".into());
                }
                let mut p = Vec::with_capacity(m);
                for _ in 0..m {
                    p.push((r.u16()? as i16, r.u16()? as i16));
                }
                paths.push(p);
            }
            items.push(Item { fill, color, width, growth, from, paths });
        }
        let mut labels = vec![];
        for _ in 0..r.u16()? {
            let (lx, ly, size, color, rank) = (r.u16()? as i16, r.u16()? as i16, r.u8()?, r.u32()?, r.u8()?);
            let n = r.u16()? as usize;
            let text = String::from_utf8(r.take(n)?.to_vec()).map_err(|e| e.to_string())?;
            labels.push(Label { x: lx, y: ly, size, color, rank, text });
        }
        Ok(DrawList { z, x, y, items, labels })
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn left(&self) -> usize {
        self.b.len() - self.i
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.i..self.i + n).ok_or("truncated")?;
        self.i += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_refuses_junk() {
        let d = DrawList {
            z: 14,
            x: 2618,
            y: 6330,
            items: vec![
                Item { fill: true, color: 0x9DD0EEFF, width: 0.0, growth: 1.0, from: 15.5, paths: vec![vec![(0, 0), (4096, 0), (4096, 4096), (0, 0)]] },
                Item { fill: false, color: 0xFFFFFFFF, width: 1.5, growth: 1.4, from: 0.0, paths: vec![vec![(-20, 5), (300, 4100)], vec![]] },
            ],
            labels: vec![Label { x: 100, y: 200, size: 12, color: 0x555555FF, rank: 3, text: "Marina · 海".into() }],
        };
        let b = d.encode();
        assert_eq!(DrawList::decode(&b).unwrap(), d);
        for cut in [0, 3, 10, 20, b.len() - 1] {
            assert!(DrawList::decode(&b[..cut]).is_err(), "cut at {cut}");
        }
        assert!(DrawList::decode(b"nope").is_err());
    }
}
