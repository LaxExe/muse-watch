//! The screens: one circle in the middle, words only where they are needed. Drawn through `Surface`, so the same
//! code runs on the watch, in the simulator and in tests.

use crate::logic::{App, BUTTON_R, CENTRE, DOT_Y, Foot, Mail, Screen, Why};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::{Band, Paint};
use cmf_wp2_ui::{ONE, Surface, draw, font};

const BG: Rgb = Rgb(0, 0, 0);
pub const BLUE: Rgb = Rgb(8, 102, 255);
/// The waves at their loudest.
const BRIGHT: Rgb = Rgb(70, 150, 255);
const TRACK: Rgb = Rgb(28, 30, 34);
const SOFT: Rgb = Rgb(150, 154, 160);
const WHITE: Rgb = Rgb(255, 255, 255);
const C: i32 = CENTRE;

const RING: (i32, i32) = (BUTTON_R - 6, BUTTON_R);

fn label(s: &mut impl Surface, y: i32, t: &str, c: Rgb) {
    font::centre(s, C, y, t, c.rgb565());
}

fn mic(s: &mut impl Surface, bg: Rgb) {
    draw::arc(s, C, C - 6, 32, 38, 0, 32768, WHITE, None, bg);
    draw::rrect(s, C - 17, C - 52, 34, 64, 17, WHITE, bg);
    draw::rrect(s, C - 3, C + 30, 6, 20, 3, WHITE, bg);
}

fn tick(s: &mut impl Surface, bg: Rgb) {
    let (a, b, c) = ((C - 34, C + 2), (C - 10, C + 26), (C + 36, C - 22));
    draw::line(s, a.0, a.1, b.0, b.1, 9, WHITE, bg);
    draw::line(s, b.0, b.1, c.0, c.1, 9, WHITE, bg);
    // round ends and corner
    for (x, y) in [a, b, c] {
        draw::disc(s, x, y, 4, WHITE, WHITE);
    }
}

/// Rings that leave the button as the voice comes in: the newest loudness next to it, older ones further out.
const RINGS: usize = 8;
const RING_W: i32 = 8;
/// Loudness 0..=FULL.
const FULL: i32 = 1024;

pub struct Waves([i32; RINGS]);

impl Waves {
    pub const fn new() -> Waves {
        Waves([0; RINGS])
    }

    /// `peak`: the loudest sample since the last frame, before any gain. On the real watch a silent room stays under
    /// about 130 and speech peaks near 3500; in between ears count in doublings, not in steps.
    pub fn push(&mut self, peak: i32) {
        let p = peak.clamp(1, 32767) as u32;
        let top = p.ilog2();
        let log = top as i32 * 256 + ((p << 8 >> top) as i32 - 256);
        let level = ((log - 7 * 256) * FULL / (9 * 256 / 2)).clamp(0, FULL);
        self.0.copy_within(..RINGS - 1, 1);
        // a short dip between two syllables does not cut the wave
        self.0[0] = level.max(self.0[1] / 2);
    }

    fn colour(&self, i: usize) -> Rgb {
        let fade = (RINGS - i) as i32;
        BG.mix(BRIGHT, self.0[i] * fade / RINGS as i32 * ONE / FULL)
    }

    pub fn draw(&self, s: &mut impl Surface) {
        let mut bands = [Band { r: BUTTON_R, paint: Paint::Keep(BLUE), soft: 1 }; RINGS + 1];
        for i in 0..RINGS {
            let r = BUTTON_R + RING_W * (i as i32 + 1);
            bands[i + 1] = Band { r, paint: Paint::Solid(self.colour(i)), soft: RING_W };
        }
        draw::radial_n::<{ RINGS + 1 }>(s, C, C, &bands, None, |_, _| BG);
    }
}

fn clock(secs: u32, buf: &mut [u8; 4]) -> &str {
    *buf = [b'0' + (secs / 60 % 10) as u8, b':', b'0' + (secs % 60 / 10) as u8, b'0' + (secs % 10) as u8];
    core::str::from_utf8(buf).unwrap_or("")
}

pub fn timer(s: &mut impl Surface, secs: u32) {
    s.rect(C - 40, 396, 80, font::HEIGHT + 4, BG.rgb565());
    label(s, 400, clock(secs, &mut [0; 4]), SOFT);
}

/// A quarter of the ring goes round once a second.
pub fn spinner(s: &mut impl Surface, now: u32) {
    let at = (now % 1000 * 65536 / 1000) as u16;
    draw::arc(s, C, C, RING.0, RING.1, at, 16384, BLUE, Some(TRACK), BG);
}

/// Under the button: Muse's message by its title, blue until it was opened, or that Muse is at it.
fn foot(s: &mut impl Surface, foot: Foot, mail: Mail, title: &str) {
    match foot {
        Foot::None => {}
        Foot::Working => label(s, DOT_Y - 8, "Muse is working", SOFT),
        Foot::Mail => {
            let bg = if mail == Mail::Unread { BLUE } else { TRACK };
            let (t, cut) = font::clip(title, 210);
            let dots = if cut { font::width("...") } else { 0 };
            let w = (font::width(t) + dots).max(20);
            draw::rrect(s, C - w / 2 - 20, DOT_Y - 24, w + 40, 48, 24, bg, BG);
            let x = font::draw(s, C - w / 2, DOT_Y - 9, t, WHITE.rgb565());
            if cut {
                font::draw(s, x, DOT_Y - 9, "...", WHITE.rgb565());
            }
        }
    }
}

fn failed(s: &mut impl Surface, why: Why) {
    let y = 168;
    draw::ring(s, C, y, 46, 52, BLUE, BG);
    draw::rrect(s, C - 4, y - 24, 8, 30, 4, WHITE, BG);
    draw::disc(s, C, y + 18, 5, WHITE, BG);
    let (a, b) = match why {
        Why::NoPhone => ("No phone", "Open FMC Companion"),
        Why::NoAnswer => ("No answer", "It may not have been sent"),
        Why::Mic => ("No microphone", "Try again"),
        Why::NoSpeech => ("Didn't catch that", "Nothing was sent"),
        Why::Allow => ("Not sent", "Allow it in FMC Companion"),
        Why::Key => ("Not sent", "Check the key in Companion"),
        Why::Gmail => ("Not sent", "Check the Gmail password"),
        Why::Offline => ("Not sent", "Your iPhone is offline"),
        Why::Other => ("Not sent", "Try again"),
    };
    label(s, 262, a, WHITE);
    label(s, 296, b, SOFT);
}

pub fn screen(s: &mut impl Surface, app: &App, title: &str, secs: u32, now: u32) {
    s.rect(0, 0, 466, 466, BG.rgb565());
    match app.screen {
        Screen::Home => {
            draw::disc(s, C, C, BUTTON_R, BLUE, BG);
            mic(s, BLUE);
            foot(s, app.foot(), app.mail, title);
        }
        Screen::Recording => {
            draw::disc(s, C, C, BUTTON_R, BLUE, BG);
            tick(s, BLUE);
            timer(s, secs);
        }
        Screen::Sending => spinner(s, now),
        Screen::Sent => {
            draw::ring(s, C, C, RING.0, RING.1, BLUE, BG);
            tick(s, BG);
        }
        Screen::Failed(why) => failed(s, why),
        Screen::Reading => {} // reader.rs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails on anything drawn outside the round glass (black aside).
    struct Glass;
    impl Surface for Glass {
        fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
            if c == 0 || w <= 0 || h <= 0 {
                return;
            }
            for (x, y) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let (dx, dy) = (x - 233, y - 233);
                assert!(dx * dx + dy * dy <= 233 * 233, "{x} {y}");
            }
        }
        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }

    #[test]
    fn every_screen_fits_the_round_glass() {
        let mut a = App::new();
        a.mail = Mail::Unread;
        for on in [Screen::Home, Screen::Recording, Screen::Sending, Screen::Sent] {
            a.screen = on;
            for title in ["", "Ok", "A title that is much longer than the pill under the button"] {
                screen(&mut Glass, &a, title, 30, 0);
            }
        }
        let mut w = Waves::new();
        (0..RINGS).for_each(|_| w.push(32767));
        w.draw(&mut Glass);
        for w in [Why::NoPhone, Why::NoAnswer, Why::Mic, Why::NoSpeech, Why::Allow, Why::Key, Why::Gmail, Why::Offline, Why::Other] {
            a.screen = Screen::Failed(w);
            screen(&mut Glass, &a, "", 0, 0);
        }
    }

    #[test]
    fn waves_follow_a_quiet_mic_and_travel_outwards() {
        let mut w = Waves::new();
        w.push(100);
        assert_eq!(w.0[0], 0, "a silent room is still");
        w.push(700);
        assert!((400..700).contains(&w.0[0]), "soft speech is plain to see: {}", w.0[0]);
        w.push(3_500);
        assert!(w.0[0] > 950, "{}", w.0[0]);
        let loud = w.0[0];
        w.push(0);
        assert_eq!(w.0[1], loud);
        (0..20).for_each(|_| w.push(0));
        assert!(w.0.iter().all(|&l| l < 5), "and it calms down: {:?}", w.0);
        // clear of the clock below
        assert!(C + BUTTON_R + RING_W * (RINGS as i32 + 1) < 400);
    }

    #[test]
    fn clock_reads_as_minutes() {
        assert_eq!(clock(7, &mut [0; 4]), "0:07");
        assert_eq!(clock(75, &mut [0; 4]), "1:15");
    }
}
