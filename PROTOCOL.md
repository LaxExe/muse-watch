# Watch and web service

The watch asks through FMC Companion's `http.request` (`.sdk/companion/docs/miniapp-rpc.md`), two requests at a time. The
iPhone adds `Authorization: Bearer KEY` from its Keychain; the watch never has the key. Numbers are little-endian.

| Request | Meaning |
|---|---|
| `POST /a?i=REC&n=N` | Piece N of recording REC (8 hex digits): up to 8 blocks of 30 ms, 123 bytes each, 8 kHz mono IMA ADPCM |
| `POST /e?i=REC&n=BLOCKS` | The recording is complete: turn it into text and email it. Asked again until it is not 202 |
| `GET /m?n=BYTE` | Muse's latest full answer from that byte on: `mid flags total:u16 text`. `flags` bit 0: unread |
| `POST /v?n=MID` | That answer was opened |
| `GET /check` | Signs in to Gmail and looks for the "muse commands" email |

| Answer | The watch shows |
|---|---|
| 200 | Sent, after `/e` |
| 202 | Keeps waiting |
| 204 | No message dot |
| 401 | Check the key in Companion |
| 422 | No words |
| 424 | Check the Gmail password |
| anything else | Not sent |

After a request was sent the watch asks for the answer every 5 s for a minute, then every 15 s, for 10 minutes at most
and only while the app is on screen. The service only reads Gmail when asked.

Rules the service keeps:

- Every email is a reply to the one called "muse commands" between this Gmail address and Muse. If there is none, the first
  recording starts it.
- One recording is emailed at most once, also when Gmail's answer is lost or the service restarts halfway.
- A piece can come twice; the first one counts. A recording with a piece missing is refused (409).
- Sound is deleted once it is text, or after 10 to 20 minutes if the recording never ends.
- Full answers come from Muse's replies in the "muse commands" thread, checked by sender. The mailbox is only
  looked at, never changed. At most 4096 bytes, in letters the watch can show.
- Anyone in Bluetooth range can read what passes between watch and iPhone, speech included.
