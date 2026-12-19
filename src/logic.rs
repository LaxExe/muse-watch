//! What the app does, without the watch: screens, taps, timeouts. Pure, so it is tested on the Mac.

use crate::wire::{self, Reply};

/// The one button, in the middle of the screen: speak, then finish.
pub const CENTRE: i32 = 233;
pub const BUTTON_R: i32 = 92;
/// Finish sits where Speak was: a double tap on Speak must not send an empty recording.
pub const GUARD_MS: u32 = 600;

/// The phone has this long to answer once it has everything (speech to text, then the email).
pub const ANSWER_MS: u32 = 20_000;
/// The link has this long to take the next message.
pub const STALL_MS: u32 = 5_000;
pub const SENT_MS: u32 = 2_500;
/// A finger that travels further sideways was a swipe, not a tap.
const TAP_SLOP: i16 = 24;

/// A little past the edge counts too.
pub fn on_button(x: i16, y: i16) -> bool {
    let (dx, dy) = (i32::from(x) - CENTRE, i32::from(y) - CENTRE);
    dx * dx + dy * dy <= (BUTTON_R + 12) * (BUTTON_R + 12)
}

/// The message dot under the button; a finger needs more room than it shows.
pub const DOT_Y: i32 = 388;

fn on_dot(x: i16, y: i16) -> bool {
    (i32::from(x) - CENTRE).abs() <= 60 && i32::from(y) >= 350
}

/// The message from Muse that waits behind the dot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mail {
    None,
    Unread,
    Read,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    NoPhone,
    NoAnswer,
    Mic,
    NoSpeech,
    SignIn,
    Offline,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Recording,
    Sending,
    Sent,
    Failed(Why),
    Reading,
}

/// What the device loop has to do after an input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    StartMic,
    FinishMic,
    CancelMic,
    Read,
    Exit,
}

pub struct App {
    pub screen: Screen,
    /// Names one request; the phone's answer must carry it.
    pub id: u8,
    pub mail: Mail,
    /// When the link last took a message, or the screen last changed.
    since: u32,
    down: Option<(i16, i16)>,
}

impl App {
    pub fn new(seed: u8) -> App {
        App { screen: Screen::Home, id: seed, mail: Mail::None, since: 0, down: None }
    }

    fn go(&mut self, screen: Screen, now: u32) {
        self.screen = screen;
        self.since = now;
        self.down = None;
    }

    pub fn fail(&mut self, why: Why, now: u32) {
        self.go(Screen::Failed(why), now);
    }

    pub fn touch_down(&mut self, x: i16, y: i16) {
        self.down = Some((x, y));
    }

    /// Acts when the finger lifts: a back swipe that starts on a button must not press it.
    pub fn touch_up(&mut self, x: i16, now: u32) -> Do {
        match self.down.take() {
            Some((dx, dy)) if (i32::from(x) - i32::from(dx)).abs() <= i32::from(TAP_SLOP) => self.tap(dx, dy, now),
            _ => Do::Nothing,
        }
    }

    fn tap(&mut self, x: i16, y: i16, now: u32) -> Do {
        match self.screen {
            Screen::Home if on_button(x, y) => {
                self.id = self.id.wrapping_add(1);
                self.go(Screen::Recording, now);
                Do::StartMic
            }
            Screen::Home if self.mail != Mail::None && on_dot(x, y) => {
                self.mail = Mail::Read;
                self.go(Screen::Reading, now);
                Do::Read
            }
            Screen::Recording if on_button(x, y) && now.wrapping_sub(self.since) >= GUARD_MS => self.finish(now),
            Screen::Sent | Screen::Failed(_) => {
                self.go(Screen::Home, now);
                Do::Nothing
            }
            _ => Do::Nothing,
        }
    }

    /// Finish was tapped, or the recording reached its limit.
    pub fn finish(&mut self, now: u32) -> Do {
        self.go(Screen::Sending, now);
        Do::FinishMic
    }

    /// Crown press or back swipe.
    pub fn back(&mut self, now: u32) -> Do {
        self.down = None;
        match self.screen {
            Screen::Recording => {
                self.go(Screen::Home, now);
                Do::CancelMic
            }
            Screen::Reading => {
                self.go(Screen::Home, now);
                Do::Nothing
            }
            _ => Do::Exit,
        }
    }

    /// The link took a message.
    pub fn progress(&mut self, now: u32) {
        if self.screen == Screen::Sending {
            self.since = now;
        }
    }

    /// `queued`: messages still wait for the link. True if the screen changed.
    pub fn tick(&mut self, queued: bool, now: u32) -> bool {
        let waited = now.wrapping_sub(self.since);
        match self.screen {
            Screen::Sending if queued && waited >= STALL_MS => self.fail(Why::NoPhone, now),
            Screen::Sending if !queued && waited >= ANSWER_MS => self.fail(Why::NoAnswer, now),
            Screen::Sent if waited >= SENT_MS => self.go(Screen::Home, now),
            _ => return false,
        }
        true
    }

    /// A message from the phone. True if the screen changed.
    pub fn message(&mut self, data: &[u8], now: u32) -> bool {
        let Some(reply) = wire::parse(data) else { return false };
        match (self.screen, reply) {
            (Screen::Sending, Reply::Sent { id }) if id == self.id => self.go(Screen::Sent, now),
            (Screen::Sending | Screen::Recording, Reply::Failed { id, why }) if id == self.id => self.fail(why, now),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MID: i16 = CENTRE as i16;

    fn press(a: &mut App, now: u32) -> Do {
        a.touch_down(MID, MID);
        a.touch_up(MID, now)
    }

    fn sending() -> App {
        let mut a = App::new(0);
        assert_eq!(press(&mut a, 0), Do::StartMic);
        assert_eq!(press(&mut a, 1_000), Do::FinishMic);
        a
    }

    #[test]
    fn speak_finish_sent_home() {
        let mut a = sending();
        assert_eq!(a.screen, Screen::Sending);
        assert_eq!(press(&mut a, 1_100), Do::Nothing);
        assert!(a.message(&[b'M', b'k', 1], 1_200));
        assert_eq!(a.screen, Screen::Sent);
        assert!(!a.tick(false, 1_200 + SENT_MS - 1));
        assert!(a.tick(false, 1_200 + SENT_MS));
        assert_eq!(a.screen, Screen::Home);
    }

    #[test]
    fn a_double_tap_on_speak_keeps_recording() {
        let mut a = App::new(0);
        press(&mut a, 0);
        a.progress(50);
        assert_eq!(press(&mut a, 200), Do::Nothing);
        assert_eq!(a.screen, Screen::Recording);
        assert_eq!(press(&mut a, GUARD_MS), Do::FinishMic);
    }

    #[test]
    fn outside_the_circle_and_back_swipes_do_nothing() {
        let mut a = App::new(0);
        a.touch_down(60, 400);
        assert_eq!(a.touch_up(60, 0), Do::Nothing);
        a.touch_down(MID, MID);
        assert_eq!(a.touch_up(MID + 120, 0), Do::Nothing);
        a.touch_down(MID, MID);
        assert_eq!(a.back(0), Do::Exit);
        assert_eq!(a.touch_up(MID, 0), Do::Nothing, "the lift after the swipe's back");
    }

    #[test]
    fn the_dot_opens_a_message_and_back_returns() {
        let mut a = App::new(0);
        let dot = |a: &mut App| {
            a.touch_down(MID, DOT_Y as i16);
            a.touch_up(MID, 0)
        };
        assert_eq!(dot(&mut a), Do::Nothing, "no message, no dot");
        a.mail = Mail::Unread;
        assert_eq!(dot(&mut a), Do::Read);
        assert_eq!((a.screen, a.mail), (Screen::Reading, Mail::Read));
        assert_eq!(press(&mut a, 0), Do::Nothing, "reading: the mic is not under the text");
        assert_eq!(a.back(0), Do::Nothing);
        assert_eq!(a.screen, Screen::Home);
    }

    #[test]
    fn back_cancels_a_recording_but_leaves_elsewhere() {
        let mut a = App::new(0);
        press(&mut a, 0);
        assert_eq!(a.back(10), Do::CancelMic);
        assert_eq!(a.screen, Screen::Home);
        assert_eq!(a.back(20), Do::Exit);
    }

    #[test]
    fn only_this_requests_answer_counts() {
        let mut a = sending();
        assert!(!a.message(&[b'M', b'k', 99], 1_010));
        assert!(!a.message(b"junk", 1_010));
        assert!(!a.message(&[], 1_010));
        assert_eq!(a.screen, Screen::Sending);
        assert!(a.message(&[b'M', b'f', 1, 2], 1_010));
        assert_eq!(a.screen, Screen::Failed(Why::SignIn));
    }

    #[test]
    fn silence_never_looks_like_success() {
        let mut a = sending();
        assert!(!a.tick(true, 1_000 + STALL_MS - 1));
        assert!(a.tick(true, 1_000 + STALL_MS));
        assert_eq!(a.screen, Screen::Failed(Why::NoPhone));
        let mut a = sending();
        a.progress(2_000);
        assert!(!a.tick(false, 2_000 + ANSWER_MS - 1));
        assert!(a.tick(false, 2_000 + ANSWER_MS));
        assert_eq!(a.screen, Screen::Failed(Why::NoAnswer));
    }
}
