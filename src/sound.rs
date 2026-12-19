//! Two short sounds: up when the mic is about to open, down once it is closed. They never overlap the recording:
//! the mic's gain would make a beep louder than the speech.

use cmf_wp2_app::Api;
use cmf_wp2_ui::motion::sin;

const KHZ: usize = 16;
const NOTE_MS: usize = 55;
const NOTE: usize = KHZ * NOTE_MS;
const BYTES: usize = NOTE * 2 * 2;
/// The notes: where the watch's speaker is even (docs/speaker-tuning.md: 1.3 to 4 kHz).
const LOW: u32 = 1319;
const HIGH: u32 = 1760;
/// About a third of full scale; the watch's own volume applies on top.
const PEAK: i32 = 11_000;
/// The sound, plus what the watch buffers (64 ms) and a little room to fade.
pub const PLAY_MS: u32 = 250;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    Start,
    Stop,
}

fn fill(cue: Cue, pcm: &mut [u8; BYTES]) {
    let notes = if cue == Cue::Start { [LOW, HIGH] } else { [HIGH, LOW] };
    for (k, hz) in notes.into_iter().enumerate() {
        for i in 0..NOTE {
            // a u16 is one full turn, so the wrap is the next one
            let turn = (i as u32 * (hz * 65536 / (KHZ as u32 * 1000))) as u16;
            // in over 4 ms, then out to silence: no clicks
            let env = (i as i32 * 1024 / (KHZ as i32 * 4)).min((NOTE - 1 - i) as i32 * 1024 / (NOTE as i32 * 3 / 4)).min(1024);
            let v = (sin(turn) * PEAK >> 14) * env >> 10;
            let at = (k * NOTE + i) * 2;
            pcm[at..at + 2].copy_from_slice(&(v as i16).to_le_bytes());
        }
    }
}

/// Plays one cue at a time and lets go of the speaker afterwards.
pub struct Player {
    until: Option<u32>,
}

impl Player {
    pub const fn new() -> Player {
        Player { until: None }
    }

    pub fn play(&mut self, api: &Api, cue: Cue, now: u32) {
        // the loader only takes samples from a static
        static mut PCM: [u8; BYTES] = [0; BYTES];
        let pcm = unsafe { &mut *core::ptr::addr_of_mut!(PCM) };
        self.stop(api);
        fill(cue, pcm);
        // an older loader has no speaker: go on without the sound, and without waiting for it
        if api.audio_open(KHZ as u8) == 0 {
            api.audio_write(pcm);
            self.until = Some(now.wrapping_add(PLAY_MS));
        }
    }

    /// ms until it is over, if one plays.
    pub fn wait(&self, now: u32) -> Option<u32> {
        self.until.map(|t| (t.wrapping_sub(now) as i32).max(0) as u32)
    }

    /// Call every loop turn. True while a cue plays.
    pub fn update(&mut self, api: &Api, now: u32) -> bool {
        if self.wait(now) == Some(0) {
            self.stop(api);
        }
        self.until.is_some()
    }

    pub fn stop(&mut self, api: &Api) {
        if self.until.take().is_some() {
            api.audio_close();
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn samples(cue: Cue) -> Vec<i32> {
        let mut b = [0; BYTES];
        fill(cue, &mut b);
        b.chunks(2).map(|c| i32::from(i16::from_le_bytes([c[0], c[1]]))).collect()
    }

    /// Zero crossings: twice the pitch.
    fn crossings(s: &[i32]) -> usize {
        s.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count()
    }

    #[test]
    fn start_goes_up_and_stop_goes_down() {
        let (a, b) = (samples(Cue::Start), samples(Cue::Stop));
        assert!(crossings(&a[..NOTE]) < crossings(&a[NOTE..]));
        assert!(crossings(&b[..NOTE]) > crossings(&b[NOTE..]));
    }

    #[test]
    fn no_clicks_and_not_too_loud() {
        for s in [samples(Cue::Start), samples(Cue::Stop)] {
            for at in [0, NOTE - 1, NOTE, 2 * NOTE - 1] {
                assert!(s[at].abs() < 200, "{at}: {}", s[at]);
            }
            let peak = s.iter().map(|v| v.abs()).max().unwrap();
            assert!((8_000..=PEAK).contains(&peak), "{peak}");
        }
    }

    #[test]
    fn it_fits_the_loaders_queue_and_ends_before_the_mic_opens() {
        assert!(BYTES <= 6 * 1024);
        assert!((2 * NOTE_MS + 64) as u32 <= PLAY_MS);
    }
}
