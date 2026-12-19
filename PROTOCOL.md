# Watch ↔ iPhone messages

Sent over the SDK's app channel (`.sdk/cmf-watch-sdk/docs/abi-1.4.md`, "Writing a host"). At most 128 bytes each.
`id` is one byte naming one request; every answer carries it. Numbers are little-endian.

## Watch to iPhone

| Bytes | Meaning |
|---|---|
| `M s id` | Recording started |
| `M a id seq:u16 block` | 30 ms of speech: 8 kHz mono IMA ADPCM, 3 header bytes + 120 code bytes |
| `M e id blocks:u16` | Recording finished; `blocks` audio messages were sent before it |
| `M r` | The watch app opened, or a piece went missing: send Muse's latest message, if there is one |
| `M v mid` | The user opened message `mid`: it is read now |
| `M c id` | Cancelled: throw the recording away |

## iPhone to watch

| Bytes | The watch shows |
|---|---|
| `M k id` | Sent |
| `M f id 1` | No words (nothing recognised) |
| `M f id 2` | Sign in (Gmail) |
| `M f id 3` | Offline |
| `M f id` + any other | Not sent |
| `M n mid flags total:u16` | Nothing yet: a message of `total` bytes (1 to 4096) follows. `flags` bit 0: unread |
| `M t mid offset:u16 text` | The message dot, once all `total` bytes are there. Up to 123 bytes each, in order |

A message is plain UTF-8. The first line is the title, `- ` starts a list item, an empty line a gap; `**` and leading
`#` are dropped. The watch's font has Western letters only: replace long dashes with `-` and leave out emoji.

## Rules for the iPhone app

- Email Muse only after `M e`. If more than a tenth of the audio is missing, answer Not sent instead of guessing.
- Answer `M k` only once Gmail accepted the email. The watch gives up 20 s after its last message.
- Never act on the same `M e` twice.
- Muse's full text cannot come from its notification: iOS lets no app read another app's. The iPhone app gets it
  from the email Muse sends next to the notification.
- Cut a text over 4096 bytes and end it with `... (more in Gmail)`.
- `mid` changes with every new message; sending the same one again is fine.
- Anyone in Bluetooth range can read and send on this channel: nothing that spends, deletes or sends to other
  people should be approved through it.
