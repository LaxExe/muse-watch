//! Recording: the watch's mic into compressed blocks, kept until the web service has them.

use cmf_wp2_app::adpcm::{State, encode_block};

/// Speech goes out as 8 kHz IMA ADPCM, 240 samples (30 ms) to a block.
pub const BLOCK_SAMPLES: usize = 240;
pub const BLOCK_BYTES: usize = 3 + BLOCK_SAMPLES / 2;
pub const BLOCK_MS: u32 = 30;
/// 30 s of speech.
pub const MAX_BLOCKS: u16 = 1000;
/// 10 s of backlog, if the link is slower than speech. 43 KB of the app's 128 KB.
pub const SLOTS: usize = 352;

/// Blocks `base..end` of one recording.
pub struct Ring {
    buf: [[u8; BLOCK_BYTES]; SLOTS],
    base: u16,
    pub end: u16,
}

impl Ring {
    pub const fn new() -> Ring {
        Ring { buf: [[0; BLOCK_BYTES]; SLOTS], base: 0, end: 0 }
    }

    pub fn clear(&mut self) {
        (self.base, self.end) = (0, 0);
    }

    fn is_full(&self) -> bool {
        usize::from(self.end - self.base) == SLOTS
    }

    /// None: given away already, or never there.
    pub fn block(&self, i: u16) -> Option<&[u8; BLOCK_BYTES]> {
        (self.base..self.end).contains(&i).then(|| &self.buf[usize::from(i) % SLOTS])
    }

    /// The service has everything before block `i`.
    pub fn release(&mut self, i: u16) {
        self.base = i.clamp(self.base, self.end);
    }
}

pub struct Recorder {
    samples: [i16; BLOCK_SAMPLES],
    fill: usize,
    state: State,
    pub full: bool,
}

impl Recorder {
    pub const fn new() -> Recorder {
        Recorder { samples: [0; BLOCK_SAMPLES], fill: 0, state: State { predictor: 0, index: 0 }, full: false }
    }

    pub fn start(&mut self, ring: &mut Ring) {
        self.fill = 0;
        self.state = State::default();
        self.full = false;
        ring.clear();
    }

    pub fn sample(&mut self, s: i16, ring: &mut Ring) {
        if self.full {
            return;
        }
        self.samples[self.fill] = s;
        self.fill += 1;
        if self.fill == BLOCK_SAMPLES {
            self.block(ring);
        }
    }

    fn block(&mut self, ring: &mut Ring) {
        let at = usize::from(ring.end) % SLOTS;
        encode_block(&mut self.state, &self.samples, &mut ring.buf[at]);
        ring.end += 1;
        self.fill = 0;
        // stop the recording rather than lose words from the middle of it
        self.full = ring.end == MAX_BLOCKS || ring.is_full();
    }

    /// The last, unfinished block too.
    pub fn finish(&mut self, ring: &mut Ring) {
        if self.fill > 0 && !self.full {
            self.samples[self.fill..].fill(0);
            self.block(ring);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use cmf_wp2_app::adpcm::decode_block;
    use std::{boxed::Box, vec::Vec};

    #[test]
    fn speech_survives_the_trip() {
        let (mut ring, mut r) = (Box::new(Ring::new()), Recorder::new());
        let pcm: Vec<i16> = (0..1000).map(|i| ((i as f32 * 0.2).sin() * 9000.0) as i16).collect();
        r.start(&mut ring);
        pcm.iter().for_each(|&s| r.sample(s, &mut ring));
        r.finish(&mut ring);
        assert_eq!(ring.end, 5, "1000 samples are 5 blocks, the last padded");
        let mut out = Vec::new();
        for i in 0..5 {
            let mut b = [0; BLOCK_SAMPLES * 2];
            assert_eq!(decode_block(ring.block(i).unwrap(), &mut b), b.len());
            out.extend(b.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])));
        }
        let worst = pcm.iter().zip(&out).skip(16).map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs()).max().unwrap();
        assert!(worst < 1500, "{worst}");
    }

    #[test]
    fn stops_when_nothing_leaves_or_at_30_seconds() {
        let (mut ring, mut r) = (Box::new(Ring::new()), Recorder::new());
        r.start(&mut ring);
        while !r.full {
            r.sample(0, &mut ring);
        }
        assert_eq!(usize::from(ring.end), SLOTS);
        assert!(ring.block(0).is_some());
        r.start(&mut ring);
        while !r.full {
            r.sample(0, &mut ring);
            ring.release(ring.end);
        }
        assert_eq!(u32::from(ring.end) * BLOCK_MS, 30_000);
        assert!(ring.block(0).is_none());
    }
}
