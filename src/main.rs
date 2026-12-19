//! Muse Watch: speak a task for Muse. The iPhone app does the rest (PROTOCOL.md).
#![cfg_attr(any(target_os = "none", wp2_sim), no_main)]
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]

mod logic;
mod reader;
mod sound;
mod view;
mod voice;
mod wire;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{App, Do, Mail, Screen, Why, on_button};
    use crate::reader::{Doc, Got, Inbox, STEP};
    use crate::sound::{Cue, Player};
    use crate::view;
    use crate::voice::{BLOCK_MS, Flush, Queue, Recorder};
    use crate::wire;
    use cmf_wp2_app::mic::Voice;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{ALERT, DONE, Motor, TICK};
    use cmf_wp2_ui::motion::isqrt;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP2);

    /// The mic gave nothing for this long: it is not working.
    const MIC_MS: u32 = 3_000;
    /// One step of an animation.
    const FRAME_MS: u32 = 50;

    // statics: the app's stack is 8 KB. Only the app thread touches them.
    static mut QUEUE: Queue = Queue::new();
    static mut REC: Recorder = Recorder::new();
    static mut INBOX: Inbox = Inbox::new();
    static mut DOC: Doc = Doc::new();

    fn main(api: &'static Api) -> i32 {
        let q = unsafe { &mut *core::ptr::addr_of_mut!(QUEUE) };
        let rec = unsafe { &mut *core::ptr::addr_of_mut!(REC) };
        let inbox = unsafe { &mut *core::ptr::addr_of_mut!(INBOX) };
        let doc = unsafe { &mut *core::ptr::addr_of_mut!(DOC) };
        // a whole message waits in the inbox until nobody reads the one before it
        let mut arrived = None;
        let mut asks = 0;
        let mut mid = 0;
        let mut finger = 0i16;
        let mut sf = api;
        let mut motor = Motor::new(api);
        let mut app = App::new(api.now() as u8);
        let mut mic: Option<Voice> = None;
        let mut sound = Player::new();
        // the start sound plays; the mic opens after it
        let mut opening = false;
        let (mut heard, mut frame_at) = (0u32, 0u32);
        let (mut secs, mut halo) = (0u32, 0i32);
        let mut down = false;
        let mut paused = false;
        let mut shown = None;
        api.own_back(true);
        api.touch_moves(true);
        q.push(&wire::LATEST);

        loop {
            // 1. draw the screen if it changed
            if !paused && shown != Some((app.screen, app.mail, down)) {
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
                view::screen(&mut sf, app.screen, app.mail, secs, down, api.now());
                if app.screen == Screen::Reading {
                    doc.draw(&mut sf, view::BLUE);
                }
                api.show();
                shown = Some((app.screen, app.mail, down));
            }
            motor.update();

            // 2. wait for input, or for the next piece of work
            let mut wait = match app.screen {
                Screen::Recording => 15,
                Screen::Sending if !q.is_empty() => 15,
                Screen::Sending => FRAME_MS,
                Screen::Sent => 100,
                _ if !q.is_empty() => 50,
                _ => 60_000,
            };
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
                        app.touch_down(e.x, e.y);
                        finger = e.y;
                        down = app.screen != Screen::Reading && on_button(e.x, e.y);
                    }
                    TOUCH_UP => {
                        todo = app.touch_up(e.x, now);
                        down = false;
                    }
                    TOUCH_MOVE | CROWN if app.screen == Screen::Reading => {
                        let by = if e.kind == CROWN { i32::from(e.delta) * STEP } else { i32::from(finger) - i32::from(e.y) };
                        if e.kind == TOUCH_MOVE {
                            finger = e.y;
                        }
                        if doc.scroll_by(by) && !paused {
                            doc.draw(&mut sf, view::BLUE);
                            api.show();
                        }
                    }
                    BUTTON => {
                        todo = app.back(now);
                        down = false;
                    }
                    PAUSE => {
                        paused = true;
                        motor.off();
                    }
                    RESUME => {
                        paused = false;
                        shown = None;
                        heard = now;
                        app.progress(now);
                    }
                    MESSAGE => {
                        let mut buf = [0; MSG_MAX];
                        while let Some(m) = api.recv(&mut buf) {
                            match inbox.take(m) {
                                Got::No => {
                                    app.message(m, now);
                                }
                                Got::Part => arrived = None, // the one that waited is being replaced
                                Got::Done { unread } => arrived = Some(unread),
                                Got::Gap if asks < 3 => {
                                    asks += 1;
                                    q.push(&wire::LATEST);
                                }
                                Got::Gap => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            if app.screen != Screen::Reading && let Some(unread) = arrived.take() {
                asks = 0;
                doc.set(inbox.text());
                mid = inbox.mid;
                app.mail = if unread { Mail::Unread } else { Mail::Read };
                if unread && app.screen == Screen::Home && !paused {
                    motor.play(DONE);
                }
            }
            if app.screen == Screen::Recording && rec.full {
                todo = app.finish(now);
            }

            // 3. do what it asked for
            match todo {
                Do::StartMic => {
                    rec.start(app.id, q);
                    (secs, halo) = (0, 0);
                    sound.play(api, Cue::Start, now);
                    opening = true;
                }
                Do::FinishMic => {
                    if let Some(v) = &mut mic {
                        v.pump(api, |s| rec.sample(s, q));
                    }
                    rec.finish(q);
                }
                Do::CancelMic => {
                    q.clear();
                    q.push(&wire::cancel(app.id));
                }
                Do::Read => {
                    q.push(&wire::seen(mid));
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
                    let n = v.pump(api, |s| rec.sample(s, q));
                    if n > 0 {
                        heard = now;
                    }
                    if n < 0 || (!paused && now.wrapping_sub(heard) >= MIC_MS) {
                        app.fail(Why::Mic, now);
                    } else if !paused && now.wrapping_sub(frame_at) >= FRAME_MS {
                        frame_at = now;
                        // up at once with the voice, down slowly
                        halo = (isqrt(v.take_level()) * 2 / 3).min(view::HALO).max(halo * 7 / 8);
                        view::voice(&mut sf, halo);
                        let t = u32::from(rec.blocks) * BLOCK_MS / 1000;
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
            match q.flush(|m| api.send(m)) {
                Flush::Moved => app.progress(now),
                Flush::NoHost => {
                    q.clear();
                    if matches!(app.screen, Screen::Recording | Screen::Sending) {
                        app.fail(Why::NoPhone, now);
                    }
                }
                Flush::Idle => {}
            }
            if matches!(app.screen, Screen::Failed(_)) && !q.is_empty() {
                // a failed request must not go out later, behind the user's back
                q.clear();
                q.push(&wire::cancel(app.id));
            }
            if !paused {
                app.tick(!q.is_empty(), now);
                if shown == Some((Screen::Sending, app.mail, down)) && app.screen == Screen::Sending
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
