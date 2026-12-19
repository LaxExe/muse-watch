//! The messages between the watch app and the iPhone app (PROTOCOL.md). At most 128 bytes each.

use crate::logic::Why;

/// Speech goes out as 8 kHz IMA ADPCM, 240 samples (30 ms) to a message.
pub const BLOCK_SAMPLES: usize = 240;
pub const BLOCK_BYTES: usize = 3 + BLOCK_SAMPLES / 2;
/// `M a id seq:u16le` + block
pub const AUDIO_HEAD: usize = 5;
pub const AUDIO_LEN: usize = AUDIO_HEAD + BLOCK_BYTES;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    Sent { id: u8 },
    Failed { id: u8, why: Why },
}

pub fn parse(m: &[u8]) -> Option<Reply> {
    match *m {
        [b'M', b'k', id] => Some(Reply::Sent { id }),
        [b'M', b'f', id, code] => Some(Reply::Failed {
            id,
            why: match code {
                1 => Why::NoSpeech,
                2 => Why::SignIn,
                3 => Why::Offline,
                _ => Why::Other,
            },
        }),
        _ => None,
    }
}

pub fn start(id: u8) -> [u8; 3] {
    [b'M', b's', id]
}

/// `blocks`: how many audio messages came before, so the phone can tell if one is missing.
pub fn end(id: u8, blocks: u16) -> [u8; 5] {
    let b = blocks.to_le_bytes();
    [b'M', b'e', id, b[0], b[1]]
}

/// The app opened: send the latest message from Muse.
pub const LATEST: [u8; 2] = *b"Mr";

/// The user opened message `mid`.
pub fn seen(mid: u8) -> [u8; 3] {
    [b'M', b'v', mid]
}

pub fn cancel(id: u8) -> [u8; 3] {
    [b'M', b'c', id]
}
