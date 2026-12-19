//! Muse Watch: speak a task for Muse. The iPhone app does the rest (PROTOCOL.md).
#![cfg_attr(any(target_os = "none", wp2_sim), no_main)]
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]

mod logic;
mod net;
mod reader;
mod sound;
mod view;
mod voice;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{App, Do, Screen, Why};
    use crate::net::Net;
    use crate::reader::{Doc, Inbox, STEP};
    use crate::sound::{Cue, Player};
    use crate::view;
    use crate::voice::{BLOCK_MS, Recorder, Ring};
    use cmf_wp2_app::mic::Voice;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{ALERT, DONE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP2);

    /// The mic gave nothing for this long: it is not working.
    const MIC_MS: u32 = 3_000;
    /// One step of a gliding text.
    const GLIDE_MS: u32 = 33;
    /// One step of an animation.
    const FRAME_MS: u32 = 50;

    // statics: the app's stack is 8 KB. Only the app thread touches them.
    static mut RING: Ring = Ring::new();
    static mut REC: Recorder = Recorder::new();
    static mut INBOX: Inbox = Inbox::new();
    static mut DOC: Doc = Doc::new();

    fn main(api: &'static Api) -> i32 {
        let ring = unsafe { &mut *core::ptr::addr_of_mut!(RING) };
        let rec = unsafe { &mut *core::ptr::addr_of_mut!(REC) };
        let inbox = unsafe { &mut *core::ptr::addr_of_mut!(INBOX) };
        let doc = unsafe { &mut *core::ptr::addr_of_mut!(DOC) };
        // a whole message waits in the inbox until nobody reads the one before it
        let mut shows = None;
        let mut mid = 0;
        // the finger on the text: where, when, and how fast in px a frame
        let (mut finger, mut moved_at, mut speed) = (0i16, 0u32, 0i32);
        // when the service was last asked for Muse's answer
        let mut looked = api.now();
        let mut sf = api;
        let mut motor = Motor::new(api);
        let mut app = App::new();
        let mut net = Net::new(api.now() as u8);
        // names a recording at the service; the clock makes it new after every start of the app
        let mut rec_id = api.time().map_or(0, |t| {
            let days = u32::from(t.month) * 31 + u32::from(t.day);
            ((days * 24 + u32::from(t.hour)) * 60 + u32::from(t.minute)) * 60 + u32::from(t.second)
        }).wrapping_mul(64) ^ u32::from(api.now() as u8) << 24;
        let mut mic: Option<Voice> = None;
        let mut sound = Player::new();
        // the start sound plays; the mic opens after it
        let mut opening = false;
        let (mut heard, mut frame_at) = (0u32, 0u32);
        let mut secs = 0u32;
        let mut waves = view::Waves::new();
        let mut paused = false;
        let mut shown = None;
        api.own_back(true);
        api.touch_moves(true);
        net.ask_page(0);

        loop {
            // 1. draw the screen if it changed
            if !paused && shown != Some((app.screen, app.mail, app.foot())) {
                // the buzz that goes with a new screen
                if shown.is_some_and(|(s, _, _)| s != app.screen) {
                    match app.screen {
                        Screen::Sent => motor.play(DONE),
                        Screen::Failed(_) => motor.play(ALERT),
                        Screen::Recording | Screen::Sending => motor.play(TICK),
                        Screen::Home | Screen::Reading => {}
                    }
                    api.keep_screen_on(matches!(app.screen, Screen::Sending));
                }
                view::screen(&mut sf, &app, doc.title(), secs, api.now());
                if app.screen == Screen::Reading {
                    doc.draw(&mut sf, view::BLUE);
                }
                api.show();
                shown = Some((app.screen, app.mail, app.foot()));
            }
            motor.update();

            // 2. wait for input, or for the next piece of work
            let mut wait = match app.screen {
                Screen::Recording => 15,
                Screen::Sending => 15,
                Screen::Sent => 100,
                Screen::Reading if doc.is_gliding() && !paused => GLIDE_MS,
                _ if !net.is_idle() => 30,
                _ => 60_000,
            };
            if !paused && let Some(m) = app.look_in(looked, api.now()) {
                wait = wait.min(m.max(1));
            }
            if let Some(m) = motor.wait() {
                wait = wait.min(m.max(1));
            }
            if let Some(m) = sound.wait(api.now()) {
                wait = wait.min(m.max(1));
            }
            let event = api.event(wait);
            let now = api.now();
            let mut todo = Do::Nothing;
            if let Some(e) = event {
                match e.kind {
                    TOUCH_DOWN => {
                        (finger, moved_at, speed) = (e.y, now, 0);
                        doc.scroll_by(0); // a touch stops the text
                        todo = app.touch(e.x, e.y, now);
                    }
                    CROWN if app.screen == Screen::Reading => doc.push(i32::from(e.delta) * STEP),
                    TOUCH_MOVE if app.screen == Screen::Reading => {
                        let by = i32::from(finger) - i32::from(e.y);
                        let ms = now.wrapping_sub(moved_at).clamp(1, 1_000) as i32;
                        speed = (speed + by * GLIDE_MS as i32 / ms) / 2;
                        (finger, moved_at) = (e.y, now);
                        if doc.scroll_by(by) && !paused {
                            doc.draw(&mut sf, view::BLUE);
                            api.show();
                        }
                    }
                    // let go while moving: the text runs on
                    TOUCH_UP if app.screen == Screen::Reading && now.wrapping_sub(moved_at) < 100 => {
                        doc.push(speed * 6);
                    }
                    BUTTON => {
                        todo = app.back(now);
                    }
                    PAUSE => {
                        paused = true;
                        motor.off();
                    }
                    RESUME => {
                        paused = false;
                        shown = None;
                        heard = now;
                        net.wake(now);
                        if app.screen == Screen::Home && net.is_idle() {
                            looked = now;
                            net.ask_page(0);
                        }
                    }
                    MESSAGE => {
                        let mut buf = [0; MSG_MAX];
                        while let Some(m) = api.recv(&mut buf) {
                            if let Some(v) = net.message(m, ring, inbox, now) {
                                app.verdict(v, now);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if app.screen != Screen::Reading
                && !paused
                && let Some((m, unread)) = inbox.arrived()
                && shows != Some(m)
            {
                shows = Some(m);
                doc.set(inbox.text());
                mid = m;
                if app.arrived(unread) {
                    motor.play(DONE);
                    todo = app.read(now);
                } else if unread && app.screen == Screen::Home {
                    motor.play(DONE);
                }
                shown = None; // another title
            }
            if app.screen == Screen::Recording && rec.full {
                todo = app.finish(now);
            }

            if !paused && net.is_idle() && app.look_in(looked, now) == Some(0) {
                looked = now;
                net.ask_page(0);
            }
            if app.screen == Screen::Reading && doc.is_gliding() && !paused && now.wrapping_sub(frame_at) >= GLIDE_MS {
                frame_at = now;
                doc.glide();
                doc.draw(&mut sf, view::BLUE);
                api.show();
            }

            // 3. do what it asked for
            match todo {
                Do::StartMic => {
                    rec.start(ring);
                    rec_id = rec_id.wrapping_add(1);
                    net.start(rec_id, now);
                    secs = 0;
                    waves = view::Waves::new();
                    sound.play(api, Cue::Start, now);
                    opening = true;
                }
                Do::FinishMic => {
                    if let Some(v) = &mut mic {
                        v.pump(api, |s| rec.sample(s, ring));
                    }
                    rec.finish(ring);
                    net.end();
                }
                Do::CancelMic => {
                    net.cancel();
                }
                Do::Read => {
                    net.tell_seen(mid);
                }
                Do::Exit => {
                    if mic.take().is_some() {
                        Voice::stop(api);
                    }
                    sound.stop(api);
                    api.keep_screen_on(false);
                    return 0;
                }
                Do::Nothing => {}
            }

            // 4. the mic runs only on the recording screen, and never while a sound plays
            let playing = sound.update(api, now);
            if app.screen == Screen::Recording {
                if opening && !playing {
                    opening = false;
                    (heard, frame_at) = (now, now);
                    let (mut v, rc) = Voice::start(api);
                    // the real mic always gives two channels; measuring it would swallow the first words
                    if cfg!(target_os = "none") {
                        v.channels = 2;
                    }
                    mic = Some(v);
                    if rc < 0 {
                        app.fail(Why::Mic, now);
                    }
                }
                if let Some(v) = &mut mic {
                    let n = v.pump(api, |s| rec.sample(s, ring));
                    if n > 0 {
                        heard = now;
                    }
                    if n < 0 || (!paused && now.wrapping_sub(heard) >= MIC_MS) {
                        app.fail(Why::Mic, now);
                    } else if !paused && now.wrapping_sub(frame_at) >= FRAME_MS {
                        frame_at = now;
                        waves.push(v.take_level());
                        waves.draw(&mut sf);
                        let t = u32::from(ring.end) * BLOCK_MS / 1000;
                        if t != secs {
                            secs = t;
                            view::timer(&mut sf, secs);
                        }
                        api.show();
                    }
                }
            } else if mic.take().is_some() {
                Voice::stop(api);
                sound.play(api, Cue::Stop, now);
            } else if opening {
                // cancelled before the mic opened
                opening = false;
                sound.stop(api);
            }

            // 5. the link
            if let Some(v) = net.pump(ring, now, |m| api.send(m)) {
                app.verdict(v, now);
            }
            if matches!(app.screen, Screen::Failed(_)) {
                // a failed request must not go out later, behind the user's back
                net.cancel();
            }
            if !paused {
                app.tick(now);
                if shown.is_some_and(|(s, _, _)| s == Screen::Sending) && app.screen == Screen::Sending
                    && now.wrapping_sub(frame_at) >= FRAME_MS
                {
                    frame_at = now;
                    view::spinner(&mut sf, now);
                    api.show();
                }
            }
        }
    }
}
