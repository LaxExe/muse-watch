//! Web requests through FMC Companion on the iPhone (its docs/miniapp-rpc.md, `http.request`), and what this app
//! asks its web service (PROTOCOL.md). Two requests are under way at once: while the iPhone waits for the first
//! answer, the next 240 ms of speech already cross Bluetooth.

use crate::logic::Why;
use crate::reader::Inbox;
use crate::voice::{BLOCK_BYTES, Ring};
use cmf_wp2_app::MSG_MAX;

/// The service's address; the key to it stays on the iPhone.
pub const HOST: &str = include_str!("../host.txt");
/// Audio blocks to a request: about 1 KB, close to the most it takes.
pub const PER_CALL: u16 = 8;
/// One message carries this much of a request.
const CHUNK: usize = 121;
/// The longest host that still leaves room for the audio.
const _: () = assert!(HOST.len() <= 76);

/// No sign of life from the iPhone for this long. It answers within 8 s, good or bad.
pub const SILENT_MS: u32 = 10_000;
/// Times a request is sent again before giving up.
const TRIES: u8 = 3;
/// The service answers "working" after 4 s at the latest: this many times, then it is stuck.
const POLLS: u8 = 12;

const GET: u8 = 0;
const POST: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Audio { rec: u32, n: u16, blocks: u16 },
    End { rec: u32, blocks: u16 },
    Page { at: u16 },
    Seen { mid: u8 },
}

#[derive(Clone, Copy)]
struct Call {
    what: What,
    id: u8,
    len: usize,
    /// Messages handed to the link, of `parts()`.
    sent: u8,
    /// Records received, and the HTTP status from the first.
    got: u8,
    code: u16,
}

impl Call {
    fn parts(&self) -> u8 {
        self.len.div_ceil(CHUNK) as u8
    }
}

/// The small, fixed start of a request: method, URL length, URL.
struct Head {
    b: [u8; 120],
    n: usize,
}

impl Head {
    fn put(&mut self, s: &[u8]) {
        self.b[self.n..self.n + s.len()].copy_from_slice(s);
        self.n += s.len();
    }

    fn num(&mut self, v: u16) {
        let mut d = [0; 5];
        let (mut v, mut i) = (v, 5);
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.put(&d[i..]);
    }

    fn of(what: What) -> Head {
        let mut h = Head { b: [0; 120], n: 2 };
        h.put(b"https://");
        h.put(HOST.trim_ascii().as_bytes());
        let (method, path, rec, n) = match what {
            What::Audio { rec, n, .. } => (POST, b"/a?", Some(rec), n),
            What::End { rec, blocks } => (POST, b"/e?", Some(rec), blocks),
            What::Page { at } => (GET, b"/m?", None, at),
            What::Seen { mid } => (POST, b"/v?", None, mid.into()),
        };
        h.put(path);
        if let Some(rec) = rec {
            h.put(b"i=");
            for k in (0..8).rev() {
                h.put(&[b"0123456789abcdef"[(rec >> (k * 4) & 15) as usize]]);
            }
            h.put(b"&");
        }
        h.put(b"n=");
        h.num(n);
        h.b[0] = method;
        h.b[1] = (h.n - 2) as u8;
        h
    }
}

/// How a spoken request ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Sent,
    Failed(Why),
}

/// The recording on its way out.
#[derive(Clone, Copy)]
struct Talk {
    rec: u32,
    ended: bool,
    /// Calls 0..base are safe at the service; with `ahead`, base + 1 too.
    base: u16,
    ahead: bool,
    next: u16,
    tries: u8,
    polls: u8,
}

pub struct Net {
    calls: [Option<Call>; 2],
    id: u8,
    talk: Option<Talk>,
    page: Option<u16>,
    seen: Option<u8>,
    /// Last sign that something moves.
    since: u32,
}

impl Net {
    pub fn new(seed: u8) -> Net {
        Net { calls: [None; 2], id: seed, talk: None, page: None, seen: None, since: 0 }
    }

    pub fn is_idle(&self) -> bool {
        self.calls[0].is_none() && self.talk.is_none() && self.page.is_none() && self.seen.is_none()
    }

    /// A recording starts. `rec` names it at the service: never the same twice.
    pub fn start(&mut self, rec: u32, now: u32) {
        self.talk = Some(Talk { rec, ended: false, base: 0, ahead: false, next: 0, tries: 0, polls: 0 });
        self.since = now;
    }

    /// Nothing more will be recorded: send the rest, then ask for the email.
    pub fn end(&mut self) {
        if let Some(t) = &mut self.talk {
            t.ended = true;
        }
    }

    /// The service forgets a recording that never ends.
    pub fn cancel(&mut self) {
        self.talk = None;
    }

    pub fn ask_page(&mut self, at: u16) {
        self.page = Some(at);
    }

    pub fn tell_seen(&mut self, mid: u8) {
        self.seen = Some(mid);
    }

    /// After a pause nothing was heard for a good reason.
    pub fn wake(&mut self, now: u32) {
        self.since = now;
    }

    fn next_call(&mut self, ring: &Ring) -> Option<What> {
        if let Some(t) = &mut self.talk {
            let ready = if t.ended { ring.end.div_ceil(PER_CALL) } else { ring.end / PER_CALL };
            // a piece that is safe already has left the ring: sent again, it would be silence
            if t.ahead && t.next == t.base + 1 {
                t.next += 1;
            }
            if t.next < ready && t.next < t.base + 2 {
                let n = t.next;
                t.next += 1;
                return Some(What::Audio { rec: t.rec, n, blocks: PER_CALL.min(ring.end - n * PER_CALL) });
            }
            if t.ended && t.base == ready && !self.calls.iter().flatten().any(|c| matches!(c.what, What::End { .. })) {
                return Some(What::End { rec: t.rec, blocks: ring.end });
            }
            if t.ended {
                return None; // the spoken request goes first
            }
        }
        if let Some(mid) = self.seen.take() {
            return Some(What::Seen { mid });
        }
        self.page.take().map(|at| What::Page { at })
    }

    /// Moves what can move. `send`: the SDK's, 0 taken, -107 no iPhone, else full.
    pub fn pump(&mut self, ring: &Ring, now: u32, mut send: impl FnMut(&[u8]) -> i32) -> Option<Verdict> {
        while self.calls[1].is_none()
            && let Some(what) = self.next_call(ring)
        {
            if self.calls[0].is_none() {
                self.since = now; // nobody was asked anything until now
            }
            self.id = self.id.wrapping_add(1);
            let body = if let What::Audio { blocks, .. } = what { usize::from(blocks) * BLOCK_BYTES } else { 0 };
            let c = Call { what, id: self.id, len: Head::of(what).n + body, sent: 0, got: 0, code: 0 };
            let at = usize::from(self.calls[0].is_some());
            self.calls[at] = Some(c);
        }
        // one request's messages never mix with another's
        for c in self.calls.iter_mut().flatten() {
            while c.sent < c.parts() {
                let mut m = [0; MSG_MAX];
                let n = message(c, ring, &mut m);
                match send(&m[..n]) {
                    0.. => {
                        c.sent += 1;
                        self.since = now;
                    }
                    -107 => return self.lost(),
                    _ => return self.late(now),
                }
            }
        }
        self.late(now)
    }

    fn late(&mut self, now: u32) -> Option<Verdict> {
        if self.calls[0].is_some() && now.wrapping_sub(self.since) >= SILENT_MS {
            return self.lost();
        }
        None
    }

    /// The iPhone is gone, and with it everything under way.
    fn lost(&mut self) -> Option<Verdict> {
        self.calls = [None; 2];
        (self.page, self.seen) = (None, None);
        self.talk.take().map(|_| Verdict::Failed(Why::NoPhone))
    }

    /// A message from the iPhone.
    pub fn message(&mut self, m: &[u8], ring: &mut Ring, inbox: &mut Inbox, now: u32) -> Option<Verdict> {
        let [b'R', b'1', b'A', id, status, index, total, ref record @ ..] = *m else { return None };
        let at = self.calls.iter().position(|c| c.is_some_and(|c| c.id == id && c.sent == c.parts()))?;
        self.since = now;
        let c = self.calls[at].as_mut()?;
        let result = if status != 0 {
            Err(status)
        } else if index != c.got {
            Err(3) // a record is missing: as if it never came
        } else {
            match (index, record) {
                (0, &[a, b, ..]) => c.code = u16::from_le_bytes([a, b]),
                (1.., r) if matches!(c.what, What::Page { .. }) && c.code == 200 => inbox.take(index, r),
                _ => {}
            }
            c.got += 1;
            if c.got < total {
                return None;
            }
            Ok(c.code)
        };
        let what = c.what;
        if at == 0 {
            self.calls[0] = self.calls[1];
        }
        self.calls[1] = None;
        self.answered(what, result, ring, inbox)
    }

    fn answered(&mut self, what: What, result: Result<u16, u8>, ring: &mut Ring, inbox: &mut Inbox) -> Option<Verdict> {
        let rec = match what {
            What::Page { at } => {
                if result == Ok(200)
                    && let Some(next) = inbox.next(at)
                {
                    self.page = Some(next);
                }
                return None;
            }
            What::Seen { .. } => return None,
            What::Audio { rec, .. } | What::End { rec, .. } => rec,
        };
        // an answer about a cancelled recording is nobody's
        let t = self.talk.as_mut().filter(|t| t.rec == rec)?;
        let why = match (result, what) {
            (Ok(200), What::Audio { n, .. }) => {
                if n == t.base {
                    t.base += 1 + u16::from(t.ahead);
                    t.ahead = false;
                    t.tries = 0;
                } else if n == t.base + 1 {
                    t.ahead = true;
                }
                t.next = t.next.max(t.base);
                ring.release(t.base.saturating_mul(PER_CALL));
                return None;
            }
            (Ok(200), _) => {
                self.talk = None;
                return Some(Verdict::Sent);
            }
            (Ok(202), _) => {
                t.polls += 1;
                if t.polls < POLLS {
                    return None; // asked again by next_call
                }
                Why::NoAnswer
            }
            (Ok(401), _) => Why::Key,
            (Ok(422), _) => Why::NoSpeech,
            (Ok(424), _) => Why::Gmail,
            (Err(2 | 4), _) => Why::Allow,
            // the network, or a part that got lost: the service knows what it has, so asking again is safe
            (Err(1 | 3), _) => {
                t.tries += 1;
                if t.tries <= TRIES {
                    if let What::Audio { n, .. } = what {
                        t.next = t.next.min(n);
                    }
                    return None;
                }
                if result == Err(3) { Why::Offline } else { Why::Other }
            }
            _ => Why::Other,
        };
        self.talk = None;
        Some(Verdict::Failed(why))
    }
}

/// Message `c.sent` of a call: `R1Q id method index total chunk`.
fn message(c: &Call, ring: &Ring, m: &mut [u8; MSG_MAX]) -> usize {
    m[..7].copy_from_slice(&[b'R', b'1', b'Q', c.id, 0x41, c.sent, c.parts()]);
    let head = Head::of(c.what);
    let from = usize::from(c.sent) * CHUNK;
    let n = CHUNK.min(c.len - from);
    let first = if let What::Audio { n, .. } = c.what { n * PER_CALL } else { 0 };
    for (k, b) in m[7..7 + n].iter_mut().enumerate() {
        let at = from + k;
        *b = if at < head.n {
            head.b[at]
        } else {
            let at = at - head.n;
            // a cancelled recording's blocks are gone; its request still has to be completed
            ring.block(first + (at / BLOCK_BYTES) as u16).map_or(0, |b| b[at % BLOCK_BYTES])
        };
    }
    7 + n
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::voice::Recorder;
    use std::{boxed::Box, format, string::String, vec, vec::Vec};

    /// The iPhone's side: joins requests as FMC Companion does, refusing what it refuses.
    #[derive(Default)]
    struct Phone {
        parts: Vec<u8>,
        open: Option<(u8, u8, u8)>,
        asked: Vec<(u8, u8, String, Vec<u8>)>,
    }
    impl Phone {
        fn hear(&mut self, m: &[u8]) -> i32 {
            assert!(m.len() <= MSG_MAX && m[..3] == *b"R1Q" && m[4] == 0x41, "{m:?}");
            let (id, i, total) = (m[3], m[5], m[6]);
            match self.open {
                None => assert_eq!(i, 0),
                Some(o) => assert_eq!(o, (id, total, i)),
            }
            assert!((1..=9).contains(&total));
            self.parts.extend(&m[7..]);
            self.open = Some((id, total, i + 1));
            if i + 1 == total {
                let p = core::mem::take(&mut self.parts);
                self.open = None;
                let u = 2 + usize::from(p[1]);
                self.asked.push((id, p[0], String::from_utf8(p[2..u].to_vec()).unwrap(), p[u..].to_vec()));
            }
            0
        }
    }
    struct Rig {
        net: Net,
        ring: Box<Ring>,
        inbox: Box<Inbox>,
        phone: Phone,
    }
    impl Rig {
        fn new(blocks: u16) -> Rig {
            let mut ring = Box::new(Ring::new());
            let mut r = Recorder::new();
            r.start(&mut ring);
            for i in 0..u32::from(blocks) * 240 {
                r.sample((i * 37 % 5000) as i16, &mut ring);
            }
            let mut net = Net::new(0);
            net.start(0x0012_ABCD, 0);
            Rig { net, ring, inbox: Box::new(Inbox::new()), phone: Phone::default() }
        }
        fn pump(&mut self, now: u32) -> Option<Verdict> {
            let phone = &mut self.phone;
            self.net.pump(&self.ring, now, |m| phone.hear(m))
        }
        fn reply(&mut self, id: u8, code: u16) -> Option<Verdict> {
            let c = code.to_le_bytes();
            self.raw(&[b'R', b'1', b'A', id, 0, 0, 1, c[0], c[1], 0, 0])
        }
        fn raw(&mut self, m: &[u8]) -> Option<Verdict> {
            self.net.message(m, &mut self.ring, &mut self.inbox, 0)
        }
        fn urls(&self) -> Vec<String> {
            let skip = 8 + HOST.trim_ascii().len();
            self.phone.asked.iter().map(|a| a.2[skip..].into()).collect()
        }
    }

    #[test]
    fn a_whole_recording_arrives_in_order_then_the_end() {
        let mut r = Rig::new(20);
        let all: Vec<u8> = (0..20).flat_map(|i| *r.ring.block(i).unwrap()).collect();
        r.pump(0);
        assert_eq!(r.urls(), ["/a?i=0012abcd&n=0", "/a?i=0012abcd&n=1"], "two under way, the unfinished third waits");
        r.net.end();
        r.reply(1, 200);
        r.pump(0);
        // the third is acknowledged before the second
        assert_eq!(r.reply(3, 200), None);
        r.pump(0);
        assert_eq!(r.phone.asked.len(), 3, "no end while a piece is out");
        r.reply(2, 200);
        r.pump(0);
        assert_eq!(r.urls()[2..], ["/a?i=0012abcd&n=2", "/e?i=0012abcd&n=20"]);
        let got: Vec<u8> = r.phone.asked.iter().flat_map(|a| a.3.clone()).collect();
        assert_eq!(got, all);
        assert!(r.phone.asked.iter().all(|a| a.1 == POST && a.2.starts_with("https://")));
        assert_eq!(r.reply(4, 202), None);
        r.pump(0);
        assert_eq!(r.urls().last().unwrap(), "/e?i=0012abcd&n=20", "asks again while the service works");
        assert_eq!(r.reply(5, 200), Some(Verdict::Sent));
        r.pump(0);
        assert!(r.net.is_idle());
        assert_eq!(r.phone.asked.len(), 5);
    }

    #[test]
    fn a_dropped_piece_is_sent_again_and_given_up_after_a_while() {
        let mut r = Rig::new(16);
        r.net.end();
        r.pump(0);
        assert_eq!(r.raw(&[b'R', b'1', b'A', 1, 3, 0, 0]), None);
        r.reply(2, 200);
        r.pump(0);
        assert_eq!(r.urls()[2], "/a?i=0012abcd&n=0");
        assert_eq!(r.phone.asked[2].3, r.phone.asked[0].3);
        let mut last = None;
        for _ in 0..TRIES {
            let id = r.phone.asked.iter().rev().find(|a| a.2.ends_with("n=0")).unwrap().0;
            last = r.raw(&[b'R', b'1', b'A', id, 3, 0, 0]);
            if last.is_none() {
                r.pump(0);
            }
        }
        assert_eq!(last, Some(Verdict::Failed(Why::Offline)));
    }

    #[test]
    fn a_piece_sent_again_is_never_silence() {
        let mut r = Rig::new(32);
        let want: Vec<Vec<u8>> = (0..4).map(|n| (n * 8..n * 8 + 8).flat_map(|i| *r.ring.block(i).unwrap()).collect()).collect();
        r.net.end();
        let (mut k, mut at) = (0, 0);
        loop {
            r.pump(0);
            let Some((id, _, url, body)) = r.phone.asked.get(at).cloned() else { panic!("stuck") };
            at += 1;
            if url.contains("/e") {
                break;
            }
            let n: usize = url.rsplit('=').next().unwrap().parse().unwrap();
            assert_eq!(body, want[n], "piece {n}");
            k += 1;
            if k % 3 == 1 { r.raw(&[b'R', b'1', b'A', id, 3, 0, 0]) } else { r.reply(id, 200) };
        }
    }

    #[test]
    fn every_refusal_has_its_words() {
        for (code, why) in [(401, Why::Key), (422, Why::NoSpeech), (424, Why::Gmail), (500, Why::Other), (409, Why::Other), (404, Why::Other)] {
            let mut r = Rig::new(8);
            r.pump(0);
            assert_eq!(r.reply(1, code), Some(Verdict::Failed(why)));
        }
        for (status, why) in [(4, Why::Allow), (2, Why::Allow), (5, Why::Other)] {
            let mut r = Rig::new(8);
            r.pump(0);
            assert_eq!(r.raw(&[b'R', b'1', b'A', 1, status, 0, 0]), Some(Verdict::Failed(why)));
        }
    }

    #[test]
    fn silence_is_no_phone() {
        let mut r = Rig::new(8);
        assert_eq!(r.pump(50_000), None, "an idle hour before does not count");
        assert_eq!(r.pump(50_000 + SILENT_MS - 1), None);
        assert_eq!(r.pump(50_000 + SILENT_MS), Some(Verdict::Failed(Why::NoPhone)));
        assert!(r.net.is_idle());
        let mut r = Rig::new(8);
        assert_eq!(r.net.pump(&r.ring, 0, |_| -107), Some(Verdict::Failed(Why::NoPhone)));
        let mut r = Rig::new(8);
        assert_eq!(r.net.pump(&r.ring, 5, |_| -11), None, "full is not gone");
    }

    #[test]
    fn the_service_cannot_be_stuck_for_ever() {
        let mut r = Rig::new(8);
        r.net.end();
        r.pump(0);
        r.reply(1, 200);
        for k in 1..=POLLS {
            r.pump(0);
            let id = r.phone.asked.last().unwrap().0;
            assert_eq!(r.reply(id, 202), (k == POLLS).then_some(Verdict::Failed(Why::NoAnswer)));
        }
    }

    #[test]
    fn a_cancelled_recording_never_ends_and_never_answers() {
        let mut r = Rig::new(16);
        // cut off in the middle of a request: it is completed, or the iPhone would refuse the next one
        let (mut left, phone) = (3, &mut r.phone);
        r.net.pump(&r.ring, 0, |m| if left > 0 { left -= 1; phone.hear(m) } else { -11 });
        r.net.cancel();
        r.ring.clear();
        r.net.start(7, 0);
        r.pump(0);
        assert_eq!(r.reply(1, 500), None);
        assert_eq!(r.reply(2, 200), None);
        r.pump(0);
        assert!(!r.urls().iter().any(|u| u.starts_with("/e")));
    }

    #[test]
    fn a_long_answer_is_fetched_in_pages() {
        let mut r = Rig::new(0);
        r.net.cancel();
        let text: Vec<u8> = (0..3000u32).map(|i| b'a' + (i % 26) as u8).collect();
        r.net.ask_page(0);
        let mut at = 0;
        while at < text.len() {
            r.pump(0);
            let (id, method, url, body) = r.phone.asked.last().unwrap().clone();
            assert_eq!((method, body.len()), (GET, 0));
            assert!(url.ends_with(&format!("/m?n={at}")), "{url}");
            let mut page = vec![42, 1, (text.len() & 255) as u8, (text.len() >> 8) as u8];
            page.extend(&text[at..text.len().min(at + 2044)]);
            at += page.len() - 4;
            let total = 1 + page.len().div_ceil(CHUNK) as u8;
            r.raw(&[b'R', b'1', b'A', id, 0, 0, total, 200, 0, 0, 8]);
            for (i, c) in page.chunks(CHUNK).enumerate() {
                assert!(r.inbox.arrived().is_none());
                let mut m = vec![b'R', b'1', b'A', id, 0, i as u8 + 1, total];
                m.extend(c);
                r.raw(&m);
            }
        }
        assert_eq!(r.inbox.arrived(), Some((42, true)));
        assert_eq!(r.inbox.text(), text);
        assert!(r.net.is_idle());
    }

    #[test]
    fn junk_is_ignored() {
        let mut r = Rig::new(8);
        r.pump(0);
        for m in [&b""[..], b"R1A", b"Mk\x01", &[b'R', b'1', b'A', 99, 0, 0, 1, 200, 0, 0, 0], &[b'R', b'1', b'Q', 1, 0, 0, 1, 200, 0]] {
            assert_eq!(r.raw(m), None);
        }
        assert_eq!(r.phone.asked.len(), 1);
    }
}
