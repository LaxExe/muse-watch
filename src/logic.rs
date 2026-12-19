//! What the app does, without the watch: screens, taps, timeouts. Pure, so it is tested on the Mac.

use crate::net::Verdict;

/// The one button, in the middle of the screen: speak, then finish.
pub const CENTRE: i32 = 233;
pub const BUTTON_R: i32 = 92;
/// Finish sits where Speak was: a double tap on Speak must not send an empty recording.
pub const GUARD_MS: u32 = 600;

pub const SENT_MS: u32 = 1_800;
/// Muse's answer is looked for this long; later it waits for the next start of the app.
const ASKED_MS: u32 = 10 * 60_000;

/// A little past the edge counts too.
pub fn on_button(x: i16, y: i16) -> bool {
    let (dx, dy) = (i32::from(x) - CENTRE, i32::from(y) - CENTRE);
    dx * dx + dy * dy <= (BUTTON_R + 12) * (BUTTON_R + 12)
}

/// The pill with Muse's message under the button; a finger needs more room than it shows.
pub const DOT_Y: i32 = 388;

fn on_dot(x: i16, y: i16) -> bool {
    (i32::from(x) - CENTRE).abs() <= 140 && i32::from(y) >= 350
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
    /// FMC Companion has not been told yes.
    Allow,
    /// The service does not know the key FMC Companion shows it.
    Key,
    Gmail,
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Foot {
    None,
    Mail,
    Working,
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
    pub mail: Mail,
    /// Since when Muse works on something.
    asked: Option<u32>,
    /// When the screen last changed.
    since: u32,
}

impl App {
    pub fn new() -> App {
        App { screen: Screen::Home, mail: Mail::None, asked: None, since: 0 }
    }

    fn go(&mut self, screen: Screen, now: u32) {
        self.screen = screen;
        self.since = now;
    }

    pub fn fail(&mut self, why: Why, now: u32) {
        self.go(Screen::Failed(why), now);
    }

    /// Acts as the finger lands: on the real watch the place where it lifts is not reliable, and a quick tap would
    /// look like a swipe. The crown undoes a recording started by accident.
    pub fn touch(&mut self, x: i16, y: i16, now: u32) -> Do {
        match self.screen {
            Screen::Home if on_button(x, y) => {
                self.go(Screen::Recording, now);
                Do::StartMic
            }
            Screen::Home if self.foot() == Foot::Mail && on_dot(x, y) => self.read(now),
            Screen::Recording if on_button(x, y) && now.wrapping_sub(self.since) >= GUARD_MS => self.finish(now),
            Screen::Sent | Screen::Failed(_) => {
                self.go(Screen::Home, now);
                Do::Nothing
            }
            _ => Do::Nothing,
        }
    }

    pub fn read(&mut self, now: u32) -> Do {
        self.mail = Mail::Read;
        self.go(Screen::Reading, now);
        Do::Read
    }

    /// A whole message is here. True: show it, it is the answer somebody waits for.
    pub fn arrived(&mut self, unread: bool) -> bool {
        self.mail = if unread { Mail::Unread } else { Mail::Read };
        let open = unread && self.asked.is_some() && matches!(self.screen, Screen::Home | Screen::Sent);
        if open {
            self.asked = None; // answered: no more looking
        }
        open
    }

    /// ms until the service is asked for Muse's answer again: often at first, then less, not for ever.
    pub fn look_in(&self, last: u32, now: u32) -> Option<u32> {
        let asked = self.asked?;
        let every = if now.wrapping_sub(asked) < 60_000 { 5_000 } else { 15_000 };
        matches!(self.screen, Screen::Home | Screen::Sent).then(|| every - now.wrapping_sub(last).min(every))
    }

    /// What the home screen has under the button.
    pub fn foot(&self) -> Foot {
        match (self.mail, self.asked) {
            (Mail::Unread, _) => Foot::Mail,
            (_, Some(_)) => Foot::Working,
            (Mail::Read, _) => Foot::Mail,
            _ => Foot::None,
        }
    }

    /// Finish was tapped, or the recording reached its limit.
    pub fn finish(&mut self, now: u32) -> Do {
        self.go(Screen::Sending, now);
        Do::FinishMic
    }

    /// Crown press or back swipe.
    pub fn back(&mut self, now: u32) -> Do {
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

    /// True if the screen changed.
    pub fn tick(&mut self, now: u32) -> bool {
        if self.asked.is_some_and(|t| now.wrapping_sub(t) >= ASKED_MS) {
            self.asked = None;
        }
        let over = self.screen == Screen::Sent && now.wrapping_sub(self.since) >= SENT_MS;
        if over {
            self.go(Screen::Home, now);
        }
        over
    }

    /// What became of the spoken request.
    pub fn verdict(&mut self, v: Verdict, now: u32) {
        match (self.screen, v) {
            (Screen::Sending, Verdict::Sent) => {
                self.asked = Some(now);
                self.go(Screen::Sent, now);
            }
            (Screen::Sending | Screen::Recording, Verdict::Failed(why)) => self.fail(why, now),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MID: i16 = CENTRE as i16;

    fn press(a: &mut App, now: u32) -> Do {
        a.touch(MID, MID, now)
    }

    fn sending() -> App {
        let mut a = App::new();
        assert_eq!(press(&mut a, 0), Do::StartMic);
        assert_eq!(press(&mut a, 1_000), Do::FinishMic);
        a
    }

    #[test]
    fn speak_finish_sent_home() {
        let mut a = sending();
        assert_eq!(a.screen, Screen::Sending);
        assert_eq!(press(&mut a, 1_100), Do::Nothing);
        a.verdict(Verdict::Sent, 1_200);
        assert_eq!(a.screen, Screen::Sent);
        assert!(!a.tick(1_200 + SENT_MS - 1));
        assert!(a.tick(1_200 + SENT_MS));
        assert_eq!(a.screen, Screen::Home);
    }

    #[test]
    fn a_double_tap_on_speak_keeps_recording() {
        let mut a = App::new();
        press(&mut a, 0);
        assert_eq!(press(&mut a, 200), Do::Nothing);
        assert_eq!(a.screen, Screen::Recording);
        assert_eq!(press(&mut a, GUARD_MS), Do::FinishMic);
    }

    #[test]
    fn a_touch_acts_at_once_but_only_on_the_circle() {
        let mut a = App::new();
        assert_eq!(a.touch(60, 400, 0), Do::Nothing);
        assert_eq!(a.touch(MID + 80, MID - 40, 0), Do::StartMic);
        assert_eq!(a.back(100), Do::CancelMic);
        assert_eq!(a.back(200), Do::Exit);
    }

    #[test]
    fn the_dot_opens_a_message_and_back_returns() {
        let mut a = App::new();
        let dot = |a: &mut App| a.touch(MID, DOT_Y as i16, 0);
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
        let mut a = App::new();
        press(&mut a, 0);
        assert_eq!(a.back(10), Do::CancelMic);
        assert_eq!(a.screen, Screen::Home);
        assert_eq!(a.back(20), Do::Exit);
    }

    #[test]
    fn the_answer_somebody_waits_for_opens_by_itself() {
        let mut a = App::new();
        assert!(!a.arrived(true), "found at the start: offered, not forced");
        assert_eq!((a.look_in(0, 0), a.foot()), (None, Foot::Mail));
        let mut a = sending();
        a.verdict(Verdict::Sent, 2_000);
        assert_eq!(a.look_in(2_000, 3_000), Some(4_000));
        assert_eq!(a.look_in(2_000, 90_000), Some(0));
        assert!(!a.arrived(false), "the one from before");
        a.tick(2_000 + SENT_MS);
        assert_eq!((a.screen, a.foot()), (Screen::Home, Foot::Working));
        press(&mut a, 5_000);
        assert!(!a.arrived(true), "never over a recording");
        assert_eq!(a.look_in(0, 9_000), None);
        a.back(6_000);
        assert!(a.arrived(true));
        assert_eq!(a.look_in(0, 7_000), None, "answered");
        let mut a = sending();
        a.verdict(Verdict::Sent, 2_000);
        a.tick(2_000 + ASKED_MS);
        assert_eq!(a.look_in(0, 2_000 + ASKED_MS), None, "not for ever");
    }

    #[test]
    fn a_failure_shows_at_once_but_only_where_it_belongs() {
        let mut a = App::new();
        a.verdict(Verdict::Failed(Why::Key), 0);
        assert_eq!(a.screen, Screen::Home);
        press(&mut a, 0);
        a.verdict(Verdict::Failed(Why::Key), 100);
        assert_eq!(a.screen, Screen::Failed(Why::Key), "no talking into the void");
        let mut a = sending();
        a.verdict(Verdict::Failed(Why::NoPhone), 2_000);
        assert_eq!(a.screen, Screen::Failed(Why::NoPhone));
        assert_eq!(press(&mut a, 3_000), Do::Nothing);
        assert_eq!(a.screen, Screen::Home);
    }
}
