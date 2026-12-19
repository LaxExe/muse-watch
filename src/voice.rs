//! Recording: the watch's mic into messages, and the queue that holds them while Bluetooth catches up.

use crate::wire::{self, AUDIO_HEAD, AUDIO_LEN, BLOCK_SAMPLES};
use cmf_wp2_app::MSG_MAX;
use cmf_wp2_app::adpcm::{State, encode_block};

/// 30 s of speech.
pub const MAX_BLOCKS: u16 = 1000;
pub const BLOCK_MS: u32 = 30;
/// 10 s of backlog, if the link is slower than speech. 45 KB of the app's 128 KB.
pub const SLOTS: usize = 352;

const _: () = assert!(AUDIO_LEN <= MSG_MAX);

#[derive(PartialEq, Eq, Debug)]
pub enum Flush {
    Idle,
    Moved,
    NoHost,
}

pub struct Queue {
    buf: [[u8; MSG_MAX]; SLOTS],
    len: [u8; SLOTS],
    head: usize,
    count: usize,
}

impl Queue {
    pub const fn new() -> Queue {
        Queue { buf: [[0; MSG_MAX]; SLOTS], len: [0; SLOTS], head: 0, count: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Room for audio: one slot stays free for the end message.
    pub fn has_room(&self) -> bool {
        self.count + 1 < SLOTS
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn push(&mut self, m: &[u8]) -> bool {
        if self.count == SLOTS || m.len() > MSG_MAX {
            return false;
        }
        let at = (self.head + self.count) % SLOTS;
        self.buf[at][..m.len()].copy_from_slice(m);
        self.len[at] = m.len() as u8;
        self.count += 1;
        true
    }

    /// Hands over what the link takes now; the rest keeps its order.
    pub fn flush(&mut self, mut send: impl FnMut(&[u8]) -> i32) -> Flush {
        let mut out = Flush::Idle;
        while self.count > 0 {
            match send(&self.buf[self.head][..usize::from(self.len[self.head])]) {
                0.. => {
                    self.head = (self.head + 1) % SLOTS;
                    self.count -= 1;
                    out = Flush::Moved;
                }
                -107 => return Flush::NoHost,
                _ => break,
            }
        }
        out
    }
}

pub struct Recorder {
    samples: [i16; BLOCK_SAMPLES],
    fill: usize,
    state: State,
    id: u8,
    pub blocks: u16,
    pub full: bool,
}

impl Recorder {
    pub const fn new() -> Recorder {
        Recorder { samples: [0; BLOCK_SAMPLES], fill: 0, state: State { predictor: 0, index: 0 }, id: 0, blocks: 0, full: false }
    }

    pub fn start(&mut self, id: u8, q: &mut Queue) {
        self.fill = 0;
        self.state = State::default();
        self.id = id;
        self.blocks = 0;
        self.full = false;
        q.clear();
        q.push(&wire::start(id));
    }

    pub fn sample(&mut self, s: i16, q: &mut Queue) {
        if self.full {
            return;
        }
        self.samples[self.fill] = s;
        self.fill += 1;
        if self.fill == BLOCK_SAMPLES {
            self.block(q);
        }
    }

    fn block(&mut self, q: &mut Queue) {
        let mut m = [0; AUDIO_LEN];
        m[..3].copy_from_slice(&[b'M', b'a', self.id]);
        m[3..5].copy_from_slice(&self.blocks.to_le_bytes());
        encode_block(&mut self.state, &self.samples, &mut m[AUDIO_HEAD..]);
        q.push(&m);
        self.fill = 0;
        self.blocks += 1;
        // stop the recording rather than lose words from the middle of it
        self.full = self.blocks == MAX_BLOCKS || !q.has_room();
    }

    pub fn finish(&mut self, q: &mut Queue) {
        if self.fill > 0 && !self.full {
            self.samples[self.fill..].fill(0);
            self.block(q);
        }
        q.push(&wire::end(self.id, self.blocks));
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
        let (mut q, mut r) = (Box::new(Queue::new()), Recorder::new());
        let pcm: Vec<i16> = (0..1000).map(|i| ((i as f32 * 0.2).sin() * 9000.0) as i16).collect();
        r.start(5, &mut q);
        pcm.iter().for_each(|&s| r.sample(s, &mut q));
        r.finish(&mut q);
        let mut got: Vec<Vec<u8>> = Vec::new();
        assert_eq!(q.flush(|m| { got.push(m.to_vec()); 0 }), Flush::Moved);
        assert_eq!(got[0], [b'M', b's', 5]);
        assert_eq!(got.last().unwrap()[..], [b'M', b'e', 5, 5, 0], "1000 samples are 5 blocks, the last padded");
        let mut out = Vec::new();
        for (i, m) in got[1..6].iter().enumerate() {
            assert_eq!((m[1], usize::from(u16::from_le_bytes([m[3], m[4]]))), (b'a', i));
            let mut b = [0; BLOCK_SAMPLES * 2];
            assert_eq!(decode_block(&m[AUDIO_HEAD..], &mut b), b.len());
            out.extend(b.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])));
        }
        let worst = pcm.iter().zip(&out).skip(16).map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs()).max().unwrap();
        assert!(worst < 1500, "{worst}");
    }

    #[test]
    fn a_dead_link_stops_the_recording_with_room_for_the_end() {
        let (mut q, mut r) = (Box::new(Queue::new()), Recorder::new());
        r.start(1, &mut q);
        while !r.full {
            r.sample(0, &mut q);
        }
        let blocks = r.blocks;
        assert_eq!(q.flush(|_| -11), Flush::Idle);
        r.finish(&mut q);
        let (mut n, mut last) = (0, Vec::new());
        q.flush(|m| { n += 1; last = m.to_vec(); 0 });
        assert_eq!(n, SLOTS);
        assert_eq!(last, wire::end(1, blocks));
    }

    #[test]
    fn stops_at_30_seconds() {
        let (mut q, mut r) = (Box::new(Queue::new()), Recorder::new());
        r.start(1, &mut q);
        while !r.full {
            r.sample(0, &mut q);
            q.flush(|_| 0);
        }
        assert_eq!(u32::from(r.blocks) * BLOCK_MS, 30_000);
    }

    #[test]
    fn no_phone_is_told_apart_from_a_busy_link() {
        let mut q = Box::new(Queue::new());
        q.push(b"x");
        assert_eq!(q.flush(|_| -11), Flush::Idle);
        assert_eq!(q.flush(|_| -107), Flush::NoHost);
        assert!(!q.is_empty());
    }
}
