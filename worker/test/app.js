// The service with pretend ears, talking to the pretend Gmail of fake-gmail.js.
import { connect } from "cloudflare:sockets";
import service, { Desk as Real } from "../src/index.js";

export class Desk extends Real {
  dial(host, port) { return connect({ hostname: "127.0.0.1", port: port === 465 ? Number(this.env.SMTP) : Number(this.env.IMAP) }); }
  async words(audio) {
    const v = new DataView(audio.buffer, audio.byteOffset + 44), n = (audio.length - 44) / 2;
    let turns = 0;
    for (let i = 1; i < n; i++) if (v.getInt16(i * 2 - 2, true) < 0 !== v.getInt16(i * 2, true) < 0) turns++;
    const hz = Math.round(turns * 8000 / n);
    if (n / 16 === 1170) await new Promise((ok) => setTimeout(ok, 5000)); // a slow one
    return `heard ${Math.round(n / 16)} ms at ${hz} Hz`;
  }
}
export default service;
