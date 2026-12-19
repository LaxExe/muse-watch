//! Muse's full answer: put together from the phone's pieces, laid out, scrolled.

use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::{Surface, draw, font};

/// The longest message; the iPhone cuts anything longer and says so in the text.
pub const MAX: usize = 4096;
const LINES: usize = 512;

pub const TOP: i32 = 64;
pub const BOTTOM: i32 = 402;
const X: i32 = 77;
const W: i32 = 312;
const LINE_H: i32 = 30;
const GAP_H: i32 = 14;
const INDENT: i32 = 20;
/// One crown step.
pub const STEP: i32 = 45;

const BG: u16 = 0;
const TITLE: Rgb = Rgb(255, 255, 255);
const BODY: Rgb = Rgb(196, 200, 206);

#[derive(PartialEq, Eq, Debug)]
pub enum Got {
    /// Not a message piece.
    No,
    Part,
    /// All of it is here.
    Done { unread: bool },
    /// A piece is missing: ask for it again.
    Gap,
}

pub struct Inbox {
    buf: [u8; MAX],
    len: usize,
    total: usize,
    pub mid: u8,
    unread: bool,
    open: bool,
}

impl Inbox {
    pub const fn new() -> Inbox {
        Inbox { buf: [0; MAX], len: 0, total: 0, mid: 0, unread: false, open: false }
    }

    pub fn take(&mut self, m: &[u8]) -> Got {
        match *m {
            [b'M', b'n', mid, flags, lo, hi] => {
                let total = usize::from(u16::from_le_bytes([lo, hi]));
                (self.mid, self.unread, self.len, self.total) = (mid, flags & 1 != 0, 0, total);
                self.open = (1..=MAX).contains(&total);
                Got::Part
            }
            [b'M', b't', mid, lo, hi, ref text @ ..] => {
                if !self.open || mid != self.mid {
                    return Got::Part; // the rest of a message already given up on
                }
                let end = self.len + text.len();
                if usize::from(u16::from_le_bytes([lo, hi])) != self.len || text.is_empty() || end > self.total {
                    self.open = false;
                    return Got::Gap;
                }
                self.buf[self.len..end].copy_from_slice(text);
                self.len = end;
                if end < self.total {
                    return Got::Part;
                }
                self.open = false;
                Got::Done { unread: self.unread }
            }
            _ => Got::No,
        }
    }

    pub fn text(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Title,
    Body,
    /// The first line of a list item; `Item` the ones after it.
    Bullet,
    Item,
    Gap,
}

#[derive(Clone, Copy)]
struct Line {
    at: u16,
    end: u16,
    kind: Kind,
}

pub struct Doc {
    text: [u8; MAX],
    len: usize,
    lines: [Line; LINES],
    n: usize,
    scroll: i32,
}

impl Doc {
    pub const fn new() -> Doc {
        Doc { text: [0; MAX], len: 0, lines: [Line { at: 0, end: 0, kind: Kind::Gap }; LINES], n: 0, scroll: 0 }
    }

    /// Takes a message and lays it out: the first line is the title, `- ` starts a list item, an empty line a gap.
    /// Markdown's `**` and leading `#` are left out.
    pub fn set(&mut self, src: &[u8]) {
        let src = match core::str::from_utf8(src) {
            Ok(s) => s,
            Err(e) => core::str::from_utf8(&src[..e.valid_up_to()]).unwrap_or(""),
        };
        self.len = 0;
        for b in src.split("**") {
            self.text[self.len..self.len + b.len()].copy_from_slice(b.as_bytes());
            self.len += b.len();
        }
        (self.n, self.scroll) = (0, 0);
        let text = core::str::from_utf8(&self.text[..self.len]).unwrap_or("");
        let (lines, n) = (&mut self.lines, &mut self.n);
        let at = |s: &str| (s.as_ptr() as usize - text.as_ptr() as usize) as u16;
        let (mut gap, mut first) = (false, true);
        for para in text.split('\n') {
            let para = para.trim();
            if para.is_empty() {
                gap = !first;
                continue;
            }
            let heading = para.trim_start_matches('#').trim_start();
            let bullet = ["- ", "* ", "\u{2022} "].iter().find_map(|p| para.strip_prefix(p));
            let (mut rest, mut kind) = match bullet {
                Some(t) => (t.trim_start(), Kind::Bullet),
                None if first || heading.len() != para.len() => (heading, Kind::Title),
                None => (para, Kind::Body),
            };
            if gap && *n < LINES {
                lines[*n] = Line { at: 0, end: 0, kind: Kind::Gap };
                *n += 1;
            }
            let w = if bullet.is_some() { W - INDENT } else { W };
            while !rest.is_empty() && *n < LINES {
                let mut out = [""; 2];
                let k = font::wrap(rest, w, &mut out);
                // wrap gives the last slot everything that is left
                let (line, next) = if k == 2 { (out[0], out[1]) } else { (out[0], "") };
                lines[*n] = Line { at: at(line), end: at(line) + line.len() as u16, kind };
                *n += 1;
                rest = next;
                if kind == Kind::Bullet {
                    kind = Kind::Item;
                }
            }
            gap = first && *n > 0; // air under the title
            first = false;
        }
    }

    fn height(&self) -> i32 {
        self.lines[..self.n].iter().map(|l| if l.kind == Kind::Gap { GAP_H } else { LINE_H }).sum()
    }

    fn max(&self) -> i32 {
        (self.height() - (BOTTOM - TOP)).max(0)
    }

    /// True if it moved.
    pub fn scroll_by(&mut self, px: i32) -> bool {
        let to = (self.scroll + px).clamp(0, self.max());
        core::mem::replace(&mut self.scroll, to) != to
    }

    pub fn draw(&self, s: &mut impl Surface, accent: Rgb) {
        s.rect(0, TOP, 466, BOTTOM - TOP, BG);
        let text = core::str::from_utf8(&self.text[..self.len]).unwrap_or("");
        let mut c = Clip { s };
        // a short message sits in the middle
        let mut y = TOP - self.scroll + ((BOTTOM - TOP - self.height()) / 2).max(0);
        for l in &self.lines[..self.n] {
            let h = if l.kind == Kind::Gap { GAP_H } else { LINE_H };
            if y + h > TOP && y < BOTTOM && l.kind != Kind::Gap {
                let x = if matches!(l.kind, Kind::Bullet | Kind::Item) { X + INDENT } else { X };
                if l.kind == Kind::Bullet {
                    draw::disc(&mut c, X + 5, y + 13, 4, accent, Rgb(0, 0, 0));
                }
                let colour = if l.kind == Kind::Title { TITLE } else { BODY };
                font::draw(&mut c, x, y + 5, &text[usize::from(l.at)..usize::from(l.end)], colour.rgb565());
            }
            y += h;
        }
        draw::scroll_bar(s, self.scroll, self.max(), BOTTOM - TOP, Rgb(0, 0, 0));
    }
}

/// Keeps half-scrolled lines inside the reading area.
struct Clip<'a, S> {
    s: &'a mut S,
}

impl<S: Surface> Surface for Clip<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        let (a, b) = (y.max(TOP), (y + h).min(BOTTOM));
        if b > a {
            self.s.rect(x, a, w, b - a, c);
        }
    }
    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{boxed::Box, format, string::String, vec, vec::Vec};

    fn send(i: &mut Inbox, mid: u8, text: &[u8]) -> Got {
        let t = (text.len() as u16).to_le_bytes();
        assert_eq!(i.take(&[b'M', b'n', mid, 1, t[0], t[1]]), Got::Part);
        let mut last = Got::No;
        for (k, piece) in text.chunks(123).enumerate() {
            let off = ((k * 123) as u16).to_le_bytes();
            let mut m = vec![b'M', b't', mid, off[0], off[1]];
            m.extend(piece);
            assert!(m.len() <= 128);
            last = i.take(&m);
        }
        last
    }

    fn lines(d: &Doc) -> Vec<(Kind, String)> {
        let t = core::str::from_utf8(&d.text[..d.len]).unwrap();
        d.lines[..d.n].iter().map(|l| (l.kind, t[usize::from(l.at)..usize::from(l.end)].into())).collect()
    }

    #[test]
    fn the_longest_message_arrives_and_reads_to_the_last_word() {
        let mut text: String = (0..).map(|i| format!("word{i} ")).take(500).collect();
        text.truncate(MAX - 4);
        text.push_str(" END");
        let (mut i, mut d) = (Box::new(Inbox::new()), Box::new(Doc::new()));
        assert_eq!(send(&mut i, 3, text.as_bytes()), Got::Done { unread: true });
        d.set(i.text());
        let joined: Vec<String> = lines(&d).into_iter().filter(|l| l.0 != Kind::Gap).map(|l| l.1).collect();
        assert_eq!(joined.join(" ").split_whitespace().collect::<Vec<_>>(), text.split_whitespace().collect::<Vec<_>>());
        assert!(joined.iter().all(|l| font::width(l) <= W));
        while d.scroll_by(STEP) {}
        assert_eq!(d.scroll, d.height() - (BOTTOM - TOP), "the end is reachable");
    }

    #[test]
    fn a_missing_piece_is_noticed() {
        let mut i = Box::new(Inbox::new());
        i.take(&[b'M', b'n', 1, 0, 10, 0]);
        assert_eq!(i.take(&[b'M', b't', 1, 5, 0, b'x']), Got::Gap);
        assert_eq!(i.take(&[b'M', b't', 1, 6, 0, b'x']), Got::Part, "asked for once");
        assert_eq!(i.take(&[b'M', b'n', 1, 0, 0xFF, 0xFF]), Got::Part);
        assert_eq!(i.take(&[b'M', b't', 1, 0, 0, b'x']), Got::Part, "too long: refused");
        i.take(&[b'M', b'n', 1, 0, 2, 0]);
        assert_eq!(i.take(&[b'M', b't', 1, 0, 0, b'x', b'x', b'x']), Got::Gap, "more than announced");
        assert_eq!(i.take(b"Mk\x01"), Got::No);
    }

    #[test]
    fn formatting() {
        let mut d = Box::new(Doc::new());
        d.set("# Dentist\nFound **two**.\n\n\n- Tuesday\n- Friday at a place with quite a long name in town\n\n## Next\nOk".as_bytes());
        let k: Vec<Kind> = lines(&d).iter().map(|l| l.0).collect();
        use Kind::*;
        assert_eq!(k, [Title, Gap, Body, Gap, Bullet, Bullet, Item, Gap, Title, Body]);
        assert_eq!(lines(&d)[0].1, "Dentist");
        assert_eq!(lines(&d)[2].1, "Found two.");
        assert!(!d.scroll_by(STEP), "a short message does not scroll");
    }

    #[test]
    fn odd_text_does_not_break_it() {
        let mut d = Box::new(Doc::new());
        for t in [&b""[..], b"\n\n", b"****", b"#", b"- ", &[b'a', 0xFF, b'b'], "\u{1F600}\u{00E9}".as_bytes(), &[b'W'; MAX], &b"a\n".repeat(MAX / 2)] {
            d.set(t);
            while d.scroll_by(STEP) {}
            d.draw(&mut cmf_wp2_ui::Count::default(), Rgb(0, 0, 255));
        }
    }
}
