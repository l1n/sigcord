//! A video's sound, decoded for the output that plays it: AAC (ruaac, as
//! voice messages are), mixed to two channels and at the output's rate. A
//! unit that's damaged is silence, so the rest stays in time.

use super::mp4::{read_at, Bytes, Sound};
use super::Format;
use crate::voice_m4a::Resampler;

/// Units decoded before the one a seek lands in, whose first half is made
/// with the one before it.
const PREROLL: usize = 1;

pub struct Voice {
    index: Sound,
    dec: ruaac::AacDecoder,
    /// Samples to a unit, and a second.
    frame: usize,
    from: u32,
    to: u32,
    resample: Option<[Resampler; 2]>,
    /// How each of the file's channels goes to the left and the right.
    mix: Vec<(f32, f32)>,
    /// The next unit, and samples of it still to drop before the sound
    /// asked for starts.
    next: usize,
    drop: usize,
    /// Silence before the first unit (a sound that starts late), in the
    /// file's samples.
    quiet: usize,
    ended: bool,
}

impl Voice {
    /// The sound of `index` for an output of `rate` samples a second; the
    /// format's name if it's an AAC we don't decode.
    pub fn new(index: Sound, rate: u32) -> Result<Self, Format> {
        let bad = || Format::Uncommon("AAC", String::new());
        let config = ruaac::AudioSpecificConfig::parse(&index.asc).map_err(|_| bad())?;
        let dec = ruaac::AacDecoder::new(&config).map_err(|_| bad())?;
        if dec.channels() == 0 || dec.sample_rate() == 0 || rate == 0 {
            return Err(bad());
        }
        let mix = mix(dec.channel_layout(), dec.channels());
        let mut v = Voice { frame: dec.frame_length(), from: dec.sample_rate(), to: rate, resample: None, mix, dec, index, next: 0, drop: 0, quiet: 0, ended: false };
        v.seek(0);
        Ok(v)
    }

    /// Carry on from `to`, in microseconds.
    pub fn seek(&mut self, to: i64) {
        self.dec.reset();
        self.resample = (self.from != self.to).then(|| [Resampler::new(self.from, self.to), Resampler::new(self.from, self.to)]);
        self.ended = false;
        // The units run on from the first one's time.
        let start = self.index.units.first().map_or(0, |u| u.pts);
        let samples = i128::from(to - start) * i128::from(self.from) / 1_000_000;
        if samples < 0 {
            // At most the two hours a video may be.
            (self.next, self.drop, self.quiet) = (0, 0, (-samples).min(i128::from(self.from) * 7200) as usize);
            return;
        }
        let unit = (samples / self.frame as i128).min(self.index.units.len() as i128) as usize;
        let before = unit.min(PREROLL);
        self.next = unit - before;
        self.drop = (samples - self.next as i128 * self.frame as i128).clamp(0, 1 << 40) as usize;
        self.quiet = 0;
    }

    /// The next bit of sound, as left and right at the output's rate; None
    /// at the end.
    pub fn next(&mut self, src: &mut dyn Bytes) -> Option<Vec<[f32; 2]>> {
        if self.ended {
            return None;
        }
        let (mut l, mut r) = (vec![], vec![]);
        if self.quiet > 0 {
            let n = self.quiet.min(self.frame);
            self.quiet -= n;
            (l, r) = (vec![0.; n], vec![0.; n]);
        } else if let Some(u) = self.index.units.get(self.next).copied() {
            self.next += 1;
            let channels = self.mix.len();
            let mut pcm = vec![0f32; channels * self.frame];
            let ok = read_at(src, u.at, u.len as usize).is_some_and(|b| self.dec.decode(&b, &mut pcm).is_ok());
            if !ok {
                pcm.fill(0.);
            }
            let from = self.drop.min(self.frame);
            self.drop -= from;
            (l, r) = (vec![0.; self.frame - from], vec![0.; self.frame - from]);
            for (c, (to_l, to_r)) in self.mix.iter().enumerate() {
                let ch = &pcm[c * self.frame + from..(c + 1) * self.frame];
                for (i, s) in ch.iter().enumerate() {
                    // A decoder's overshoot is clipped; nothing else is louder.
                    let s = if s.is_finite() { s.clamp(-1., 1.) } else { 0. };
                    l[i] += s * to_l;
                    r[i] += s * to_r;
                }
            }
        } else {
            self.ended = true;
        }
        if let Some([a, b]) = &mut self.resample {
            let (mut l2, mut r2) = (vec![], vec![]);
            a.push(&l, &mut l2);
            b.push(&r, &mut r2);
            if self.ended {
                a.finish(&mut l2);
                b.finish(&mut r2);
            }
            (l, r) = (l2, r2);
        }
        Some(l.into_iter().zip(r).map(|(l, r)| [l.clamp(-1., 1.), r.clamp(-1., 1.)]).collect())
    }
}

/// What each channel adds to the left and the right: the usual fold-down of
/// surround (the centre and the back at 0.7, no bass channel), kept from
/// clipping.
fn mix(layout: &[ruaac::ChannelPosition], channels: usize) -> Vec<(f32, f32)> {
    use ruaac::ChannelPosition as P;
    if channels == 1 {
        return vec![(1., 1.)];
    }
    const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let mut out: Vec<(f32, f32)> = (0..channels)
        .map(|c| match layout.get(c) {
            Some(P::FrontLeft) => (1., 0.),
            Some(P::FrontRight) => (0., 1.),
            Some(P::FrontCenter | P::BackCenter) => (SIDE, SIDE),
            Some(P::FrontLeftOfCenter | P::SideLeft | P::BackLeft | P::TopFrontLeft) => (SIDE, 0.),
            Some(P::FrontRightOfCenter | P::SideRight | P::BackRight | P::TopFrontRight) => (0., SIDE),
            Some(P::Lfe) => (0., 0.),
            _ if channels == 2 => ((1 - c) as f32, c as f32),
            _ => (SIDE, SIDE),
        })
        .collect();
    let loudest = out.iter().fold((0f32, 0f32), |m, c| (m.0 + c.0, m.1 + c.1));
    let loudest = loudest.0.max(loudest.1).max(1.);
    out.iter_mut().for_each(|c| *c = (c.0 / loudest, c.1 / loudest));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_to_left_and_right() {
        use ruaac::ChannelPosition as P;
        assert_eq!(mix(&[P::FrontCenter], 1), [(1., 1.)]);
        assert_eq!(mix(&[P::FrontLeft, P::FrontRight], 2), [(1., 0.), (0., 1.)]);
        assert_eq!(mix(&[], 2), [(1., 0.), (0., 1.)]);
        let m = mix(&[P::FrontCenter, P::FrontLeft, P::FrontRight, P::BackLeft, P::BackRight, P::Lfe], 6);
        assert_eq!(m[5], (0., 0.));
        for side in [m.iter().map(|c| c.0).sum::<f32>(), m.iter().map(|c| c.1).sum::<f32>()] {
            assert!((side - 1.).abs() < 1e-5, "all of them at once never clip: {side}");
        }
    }
}
