//! OKLCH (Björn Ottosson's OKLab, as CSS has it): how light a colour is,
//! how colourful, and its hue, each to be changed without the others.
//! Mixing with black or white, as a veil does, takes the colour out too.

/// `l` from 0 to 1, `c` from 0 to about 0.32 on a screen, `h` in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

pub fn to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_linear(v: f64) -> f64 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// How bright linear red, green and blue are together (WCAG's).
pub fn bright([r, g, b]: [f64; 3]) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Red, green and blue in light, from 0 to 1, of 0xRRGGBB.
pub fn linear(c: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| LEVELS[(c >> s & 0xff) as usize])
}

/// [`to_linear`] of every level a channel has: a look asks thousands of
/// times.
static LEVELS: std::sync::LazyLock<[f64; 256]> = std::sync::LazyLock::new(|| std::array::from_fn(|v| to_linear(v as f64 / 255.0)));

pub fn packed(lin: [f64; 3]) -> u32 {
    lin.iter().fold(0, |out, v| out << 8 | (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u32)
}

impl Lch {
    pub fn of(c: u32) -> Lch {
        Lch::of_linear(linear(c))
    }

    pub fn of_linear([r, g, b]: [f64; 3]) -> Lch {
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        Lch { l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, c: a.hypot(b), h: b.atan2(a).to_degrees().rem_euclid(360.0) }
    }

    /// Below 0 or over 1 where no screen shows it.
    fn raw(self) -> [f64; 3] {
        let (sin, cos) = self.h.to_radians().sin_cos();
        let (a, b) = (self.c * cos, self.c * sin);
        let l = (self.l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (self.l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (self.l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ]
    }

    /// As it is, or as colourful as a screen can be at this lightness.
    pub fn to_linear(self) -> [f64; 3] {
        let fits = |c: f64| Lch { c, ..self }.raw().iter().all(|v| (-0.0005..=1.0005).contains(v));
        let c = if fits(self.c) {
            self.c
        } else {
            let (mut lo, mut hi) = (0.0, self.c);
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        Lch { c, ..self }.raw().map(|v| v.clamp(0.0, 1.0))
    }

    pub fn rgb(self) -> u32 {
        packed(self.to_linear())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for c in [0x000000, 0xffffff, 0x808080, 0xf3dc47, 0xe44040, 0x0093e9, 0x80d0c7, 0x10ff20, 0x0000ff] {
            assert_eq!(Lch::of(c).rgb(), c, "{c:06x}");
        }
        // CSS's own numbers for red and blue.
        let (red, blue) = (Lch::of(0xff0000), Lch::of(0x0000ff));
        assert!((red.l - 0.628).abs() < 0.001 && (red.c - 0.2577).abs() < 0.001 && (red.h - 29.23).abs() < 0.1, "{red:?}");
        assert!((blue.l - 0.452).abs() < 0.001 && (blue.c - 0.3132).abs() < 0.001 && (blue.h - 264.05).abs() < 0.1, "{blue:?}");
    }

    /// What no screen shows loses colour, never its hue or lightness.
    #[test]
    fn too_colourful_is_brought_back() {
        let c = Lch { l: 0.4, c: 0.37, h: 90.0 };
        let shown = Lch::of(c.rgb());
        assert!((shown.l - 0.4).abs() < 0.01 && (shown.h - 90.0).abs() < 3.0 && shown.c < 0.12, "{shown:?}");
    }
}
