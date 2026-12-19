//! The screens: one circle in the middle, words only where they are needed. Drawn through `Surface`, so the same
//! code runs on the watch, in the simulator and in tests.

use crate::logic::{BUTTON_R, CENTRE, DOT_Y, Mail, Screen, Why};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::{Band, Paint};
use cmf_wp2_ui::{Surface, draw, font};

const BG: Rgb = Rgb(0, 0, 0);
pub const BLUE: Rgb = Rgb(8, 102, 255);
const PRESSED: Rgb = Rgb(6, 74, 186);
const HALO_C: Rgb = Rgb(4, 40, 100);
const TRACK: Rgb = Rgb(28, 30, 34);
const SOFT: Rgb = Rgb(150, 154, 160);
const WHITE: Rgb = Rgb(255, 255, 255);
const C: i32 = CENTRE;

/// How far the voice pushes the halo out.
pub const HALO: i32 = 44;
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

/// The halo around the finish button, `out` px wide.
pub fn voice(s: &mut impl Surface, out: i32) {
    let bands = [
        Band { r: BUTTON_R, paint: Paint::Keep(BLUE), soft: 1 },
        Band { r: BUTTON_R + out.clamp(1, HALO), paint: Paint::Solid(HALO_C), soft: 1 },
        Band { r: BUTTON_R + HALO + 2, paint: Paint::Solid(BG), soft: 0 },
    ];
    draw::radial_n::<3>(s, C, C, &bands, None, |_, _| BG);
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

/// A message waits: blue until it was opened.
fn dot(s: &mut impl Surface, mail: Mail) {
    let bg = match mail {
        Mail::None => return,
        Mail::Unread => BLUE,
        Mail::Read => TRACK,
    };
    draw::disc(s, C, DOT_Y, 24, bg, BG);
    for (dy, w) in [(-8, 20), (-1, 20), (6, 12)] {
        s.rect(C - 10, DOT_Y + dy, w, 3, WHITE.rgb565());
    }
}

fn failed(s: &mut impl Surface, why: Why) {
    let y = 168;
    draw::ring(s, C, y, 46, 52, BLUE, BG);
    draw::rrect(s, C - 4, y - 24, 8, 30, 4, WHITE, BG);
    draw::disc(s, C, y + 18, 5, WHITE, BG);
    let (a, b) = match why {
        Why::NoPhone => ("No phone", "Open the app on your iPhone"),
        Why::NoAnswer => ("No answer", "It may not have been sent"),
        Why::Mic => ("No microphone", "Try again"),
        Why::NoSpeech => ("Didn't catch that", "Nothing was sent"),
        Why::SignIn => ("Not sent", "Sign in to Gmail on iPhone"),
        Why::Offline => ("Not sent", "Your iPhone is offline"),
        Why::Other => ("Not sent", "Check your iPhone"),
    };
    label(s, 262, a, WHITE);
    label(s, 296, b, SOFT);
}

pub fn screen(s: &mut impl Surface, screen: Screen, mail: Mail, secs: u32, down: bool, now: u32) {
    s.rect(0, 0, 466, 466, BG.rgb565());
    let blue = if down { PRESSED } else { BLUE };
    match screen {
        Screen::Home => {
            draw::disc(s, C, C, BUTTON_R, blue, BG);
            mic(s, blue);
            dot(s, mail);
        }
        Screen::Recording => {
            draw::disc(s, C, C, BUTTON_R, blue, BG);
            tick(s, blue);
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
        for s in [Screen::Home, Screen::Recording, Screen::Sending, Screen::Sent] {
            screen(&mut Glass, s, Mail::Unread, 30, false, 0);
        }
        voice(&mut Glass, HALO);
        for w in [Why::NoPhone, Why::NoAnswer, Why::Mic, Why::NoSpeech, Why::SignIn, Why::Offline, Why::Other] {
            screen(&mut Glass, Screen::Failed(w), Mail::None, 0, false, 0);
        }
    }

    #[test]
    fn clock_reads_as_minutes() {
        assert_eq!(clock(7, &mut [0; 4]), "0:07");
        assert_eq!(clock(75, &mut [0; 4]), "1:15");
    }
}
