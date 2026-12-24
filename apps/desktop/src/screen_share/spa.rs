//! PipeWire's own little data format (SPA's "POD"), as much as asking for
//! a screen's frames takes: each value is its length, its type and its
//! bytes, padded to eight. PipeWire's headers have it only as C to compile
//! in, and we load the library at run time (pipewire.rs).

/// Types, objects, params and keys, by their names in SPA's headers.
pub const PARAM_ENUM_FORMAT: u32 = 3;
pub const PARAM_FORMAT: u32 = 4;
pub const PARAM_BUFFERS: u32 = 5;
pub const PARAM_META: u32 = 6;
pub const OBJECT_FORMAT: u32 = 0x40003;
pub const OBJECT_BUFFERS: u32 = 0x40004;
pub const OBJECT_META: u32 = 0x40005;
pub const FORMAT_MEDIA_TYPE: u32 = 1;
pub const FORMAT_MEDIA_SUBTYPE: u32 = 2;
pub const FORMAT_VIDEO_FORMAT: u32 = 0x20001;
pub const FORMAT_VIDEO_SIZE: u32 = 0x20003;
pub const FORMAT_VIDEO_FRAMERATE: u32 = 0x20004;
pub const MEDIA_VIDEO: u32 = 2;
pub const MEDIA_RAW: u32 = 1;
pub const VIDEO_RGBX: u32 = 7;
pub const VIDEO_BGRX: u32 = 8;
pub const VIDEO_RGBA: u32 = 11;
pub const VIDEO_BGRA: u32 = 12;
pub const BUFFERS_DATA_TYPE: u32 = 6;
pub const META_TYPE: u32 = 1;
pub const META_SIZE: u32 = 2;
pub const META_VIDEO_CROP: u32 = 2;
pub const DATA_MEM_PTR: u32 = 1;
pub const DATA_MEM_FD: u32 = 2;

const TYPE_ID: u32 = 3;
const TYPE_INT: u32 = 4;
const TYPE_RECTANGLE: u32 = 10;
const TYPE_FRACTION: u32 = 11;
const TYPE_OBJECT: u32 = 15;
const TYPE_CHOICE: u32 = 19;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Id(u32),
    Int(i32),
    Rectangle(u32, u32),
    Fraction(u32, u32),
}

impl Value {
    fn bytes(self) -> (u32, Vec<u8>) {
        let two = |a: u32, b: u32| [a.to_ne_bytes(), b.to_ne_bytes()].concat();
        match self {
            Value::Id(v) => (TYPE_ID, v.to_ne_bytes().to_vec()),
            Value::Int(v) => (TYPE_INT, v.to_ne_bytes().to_vec()),
            Value::Rectangle(a, b) => (TYPE_RECTANGLE, two(a, b)),
            Value::Fraction(a, b) => (TYPE_FRACTION, two(a, b)),
        }
    }
}

/// What a property may be.
pub enum May {
    Be(Value),
    /// One of these, the first liked best.
    OneOf(Vec<Value>),
    /// Between the last two, the first liked best.
    Range(Value, Value, Value),
    /// Any of these bits.
    Flags(Value),
}

/// An object (a format, say) as PipeWire takes it, where it takes a
/// pointer: aligned to eight.
pub fn object(kind: u32, param: u32, props: &[(u32, May)]) -> Vec<u64> {
    let mut body = [kind.to_ne_bytes(), param.to_ne_bytes()].concat();
    for (key, may) in props {
        body.extend_from_slice(&key.to_ne_bytes());
        body.extend_from_slice(&0u32.to_ne_bytes());
        let choice = |how: u32, values: &[Value]| {
            let (kind, one) = values[0].bytes();
            let mut b: Vec<u8> = [how, 0, one.len() as u32, kind].iter().flat_map(|v| v.to_ne_bytes()).collect();
            values.iter().for_each(|v| b.extend(v.bytes().1));
            (TYPE_CHOICE, b)
        };
        let (kind, bytes) = match may {
            May::Be(v) => v.bytes(),
            May::Range(like, min, max) => choice(1, &[*like, *min, *max]),
            // The first is the default, and one of them.
            May::OneOf(v) => choice(3, &[&v[..1], v].concat()),
            May::Flags(v) => choice(4, &[*v]),
        };
        pod(&mut body, kind, &bytes);
    }
    let mut out = vec![];
    pod(&mut out, TYPE_OBJECT, &body);
    out.chunks_exact(8).map(|c| u64::from_ne_bytes(c.try_into().unwrap_or_default())).collect()
}

fn pod(out: &mut Vec<u8>, kind: u32, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(bytes);
    out.resize(out.len().next_multiple_of(8), 0);
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The settled properties of an object's bytes (its length and type
/// first); those with several values left, or of other types, are skipped.
pub fn read_object(b: &[u8]) -> Option<(u32, Vec<(u32, Value)>)> {
    let len = word(b, 0)? as usize;
    if word(b, 4)? != TYPE_OBJECT {
        return None;
    }
    let body = b.get(8..8usize.checked_add(len)?)?;
    let kind = word(body, 0)?;
    let (mut props, mut at) = (vec![], 8);
    while let (Some(key), Some(size), Some(t)) = (word(body, at), word(body, at + 8), word(body, at + 12)) {
        let value = body.get(at + 16..)?.get(..size as usize)?;
        // A choice of one: its kind, flags, the value's size and type.
        let (t, value) = if t == TYPE_CHOICE && word(value, 0) == Some(0) { (word(value, 12)?, value.get(16..)?) } else { (t, value) };
        let v = match t {
            TYPE_ID => word(value, 0).map(Value::Id),
            TYPE_INT => word(value, 0).map(|v| Value::Int(v as i32)),
            TYPE_RECTANGLE => word(value, 0).zip(word(value, 4)).map(|(a, b)| Value::Rectangle(a, b)),
            TYPE_FRACTION => word(value, 0).zip(word(value, 4)).map(|(a, b)| Value::Fraction(a, b)),
            _ => None,
        };
        props.extend(v.map(|v| (key, v)));
        at += 16 + (size as usize).next_multiple_of(8);
    }
    Some((kind, props))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn bytes(o: &[u64]) -> Vec<u8> {
        o.iter().flat_map(|w| w.to_ne_bytes()).collect()
    }

    /// The layout SPA's headers give (spa/pod/pod.h). That PipeWire itself
    /// reads it is pipewire.rs's tests' to show.
    #[test]
    fn an_object_as_pipewire_lays_it_out() {
        let o = object(OBJECT_FORMAT, PARAM_ENUM_FORMAT, &[(FORMAT_MEDIA_TYPE, May::Be(Value::Id(MEDIA_VIDEO))), (FORMAT_VIDEO_SIZE, May::Range(Value::Rectangle(3, 4), Value::Rectangle(1, 1), Value::Rectangle(9, 9)))]);
        let words: Vec<u32> = bytes(&o).chunks_exact(4).map(|c| u32::from_ne_bytes(c.try_into().unwrap())).collect();
        #[rustfmt::skip]
        assert_eq!(words, [
            88, 15, 0x40003, 3,
            1, 0, 4, 3, 2, 0,
            0x20003, 0, 40, 19, 1, 0, 8, 10, 3, 4, 1, 1, 9, 9,
        ]);
    }

    #[test]
    fn settled_values_are_read_back() {
        let props = [
            (FORMAT_VIDEO_FORMAT, May::Be(Value::Id(VIDEO_BGRX))),
            (FORMAT_VIDEO_FRAMERATE, May::Range(Value::Fraction(15, 1), Value::Fraction(0, 1), Value::Fraction(60, 1))),
            (FORMAT_VIDEO_SIZE, May::Be(Value::Rectangle(1920, 1080))),
        ];
        let b = bytes(&object(OBJECT_FORMAT, PARAM_FORMAT, &props));
        // Nothing is settled of a range.
        assert_eq!(read_object(&b).unwrap(), (OBJECT_FORMAT, vec![(FORMAT_VIDEO_FORMAT, Value::Id(VIDEO_BGRX)), (FORMAT_VIDEO_SIZE, Value::Rectangle(1920, 1080))]));
        // Cut anywhere, it's no object, and no panic.
        for n in 0..b.len() {
            assert!(read_object(&b[..n]).is_none(), "{n}");
        }
        // A choice of one value is that value.
        let mut one = bytes(&object(1, 1, &[(5, May::Flags(Value::Int(6)))]));
        one[32..36].copy_from_slice(&0u32.to_ne_bytes());
        assert_eq!(read_object(&one).unwrap(), (1, vec![(5, Value::Int(6))]));
    }
}
