// Gmail with an app password: SMTP to send, IMAP to read Muse's full answers.
import { Buffer } from "node:buffer";

/** What went wrong, as the HTTP status the watch understands. */
export class Trouble extends Error {
  constructor(status, why) { super(why); this.status = status; }
}
export const NO_WORDS = 422, GMAIL = 424, FAILED = 500;

const latin = (bytes) => Buffer.from(bytes).toString("latin1");
// an address that cannot smuggle in another command or header
const plain = (a) => /^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+$/.test(a);

/** One line-by-line conversation over a socket ({readable, writable, close}), ended after `ms`. */
class Talk {
  constructor(socket, ms) {
    this.socket = socket;
    this.reader = socket.readable.getReader();
    this.writer = socket.writable.getWriter();
    this.held = Buffer.alloc(0);
    this.late = new Promise((_, no) => { this.timer = setTimeout(() => no(new Trouble(FAILED, "mail server too slow")), ms); });
    this.late.catch(() => {});
  }
  async write(text) { await Promise.race([this.writer.write(Buffer.from(text)), this.late]); }
  async more() {
    const { value, done } = await Promise.race([this.reader.read(), this.late]);
    if (done) throw new Trouble(FAILED, "mail server hung up");
    this.held = Buffer.concat([this.held, value]);
  }
  async line() {
    let at;
    while ((at = this.held.indexOf(10)) < 0) await this.more();
    const l = latin(this.held.subarray(0, at)).replace(/\r$/, "");
    this.held = this.held.subarray(at + 1);
    return l;
  }
  async bytes(n) {
    while (this.held.length < n) await this.more();
    const b = this.held.subarray(0, n);
    this.held = this.held.subarray(n);
    return b;
  }
  close() {
    clearTimeout(this.timer);
    try { Promise.resolve(this.socket.close()).catch(() => {}); } catch {}
  }
}

/** Google shows the password in groups of four. */
const password = (env) => (env.GMAIL_PASSWORD ?? "").replace(/\s/g, "");

export class Gmail {
  /** `dial(host, port)` opens a TLS socket. */
  constructor(env, dial) { this.env = env; this.dial = dial; }

  /** Never tried twice: once the text is out, a lost answer may still mean it was sent. */
  /** `root`: the email to reply to, or null to start the thread. `t`: from open().
   *  Returns what the next one replies to. */
  async send(text, root, t) {
    const { GMAIL: from, MUSE: to } = this.env;
    if (!plain(to ?? "")) throw new Trouble(FAILED, "MUSE is not an email address");
    const id = `<${crypto.randomUUID()}@muse-watch>`;
    try {
      await this.#say(t, `MAIL FROM:<${from}>`, 250);
      await this.#say(t, `RCPT TO:<${to}>`, 250);
      await this.#say(t, "DATA", 354);
      await t.write(message(text, from, to, id, this.#subject(), root));
      if ((await this.#code(t)) !== 250) throw new Trouble(FAILED, "Gmail refused the message");
      await t.write("QUIT\r\n").catch(() => {});
      return root ?? { id, subject: this.#subject() };
    } finally { t.close(); }
  }

  /** Signs in and leaves again. */
  async check() { this.leave(await this.open()); }

  leave(t) { t.write("QUIT\r\n").catch(() => {}).finally(() => t.close()); }

  /** Signed in, ready to send. */
  async open() {
    const { GMAIL: from } = this.env, pass = password(this.env);
    if (!plain(from ?? "") || !pass) throw new Trouble(GMAIL, "no Gmail address or app password");
    const t = new Talk(this.dial("smtp.gmail.com", 465), 25_000);
    try {
      if ((await this.#code(t)) !== 220) throw new Trouble(FAILED, "Gmail did not answer");
      await this.#say(t, "EHLO muse-watch", 250);
      await t.write(`AUTH PLAIN ${Buffer.from(`\0${from}\0${pass}`).toString("base64")}\r\n`);
      const code = await this.#code(t);
      if (code !== 235) throw new Trouble(code >= 530 && code <= 535 ? GMAIL : FAILED, `Gmail sign-in: ${code}`);
      return t;
    } catch (e) { t.close(); throw e; }
  }

  async #say(t, command, want) {
    await t.write(command + "\r\n");
    const code = await this.#code(t);
    if (code !== want) throw new Trouble(FAILED, `Gmail answered ${code}`);
  }

  async #code(t) {
    for (;;) {
      const l = await t.line();
      if (!/^\d{3}/.test(l)) throw new Trouble(FAILED, "Gmail said something else");
      if (l[3] !== "-") return Number(l.slice(0, 3));
    }
  }

  #subject() { return clean(this.env.THREAD) || "muse commands"; }

  /** The email all others reply to, between this mailbox and Muse: {id, subject}, or null. */
  async root() {
    const want = this.#subject(), domain = "@" + this.env.MUSE.split("@")[1].toLowerCase();
    const t = await this.#imap();
    try {
      // sent mail is not in the inbox; the folder's name depends on the language
      const all = (await this.#ask(t, "b1", 'LIST "" "*"')).lines.find((l) => /\\All\b/.test(l));
      const box = /("(?:[^"\\]|\\.)*"|\S+)$/.exec(all ?? "")?.[1] ?? "INBOX";
      if (!(await this.#ask(t, "b2", `EXAMINE ${box}`)).ok) throw new Trouble(FAILED, "no mailbox");
      const found = await this.#ask(t, "b3", `UID SEARCH SUBJECT "${want.replace(/[\\"]/g, "\\$&")}"`);
      let reply = null;
      for (const uid of uids(found).sort((a, b) => a - b).slice(0, 10)) {
        const got = await this.#ask(t, `h${uid}`, `UID FETCH ${uid} BODY.PEEK[HEADER.FIELDS (MESSAGE-ID SUBJECT FROM)]`);
        const { head } = split(latin(got.literal ?? "").replaceAll("\r\n", "\n"));
        const from = address(head.from), id = head["message-id"] ?? "", subject = clean(head.subject);
        const bare = subject.replace(/^(re:\s*)+/i, "");
        if (bare.toLowerCase() !== want.toLowerCase() || !/^<[\x21-\x3B\x3D\x3F-\x7E]+>$/.test(id)) continue;
        if (from !== this.env.GMAIL.toLowerCase() && !from.endsWith(domain)) continue;
        if (bare === subject) return { id, subject };
        reply ??= { id, subject: bare }; // the first email is gone, an answer to it is left
      }
      return reply;
    } finally { t.close(); }
  }

  async #imap() {
    const { GMAIL: me, MUSE: muse } = this.env, pass = password(this.env);
    if (!plain(me ?? "") || !plain(muse ?? "") || !pass) throw new Trouble(GMAIL, "no Gmail address or app password");
    const t = new Talk(this.dial("imap.gmail.com", 993), 5_000); // the iPhone waits 6 s
    try {
      await t.line();
      if (!(await this.#ask(t, "a1", `LOGIN "${me}" "${pass.replace(/[\\"]/g, "\\$&")}"`)).ok) throw new Trouble(GMAIL, "Gmail sign-in");
      return t;
    } catch (e) { t.close(); throw e; }
  }

  /** Muse's newest reply in the thread: {id, text}, or null. */
  async latest() {
    const t = await this.#imap(), domain = this.env.MUSE.split("@")[1].toLowerCase();
    try {
      // EXAMINE: looks without changing anything, not even "read"
      if (!(await this.#ask(t, "a2", "EXAMINE INBOX")).ok) throw new Trouble(FAILED, "no inbox");
      const found = await this.#ask(t, "a3", `UID SEARCH FROM "${domain}" SUBJECT "${this.#subject().replace(/[\\"]/g, "\\$&")}"`);
      // the search matches parts of words: the sender is checked again here
      for (const id of uids(found).sort((a, b) => b - a).slice(0, 3)) {
        const got = await this.#ask(t, `f${id}`, `UID FETCH ${id} BODY.PEEK[]<0.200000>`);
        if (!got.literal) continue;
        const mail = parse(got.literal);
        if (mail.sender.endsWith("@" + domain)) return { id, text: mail.text };
      }
      return null;
    } finally { t.close(); }
  }

  async #ask(t, tag, command) {
    await t.write(`${tag} ${command}\r\n`);
    const lines = [];
    let literal = null;
    for (;;) {
      const l = await t.line();
      if (l.startsWith(tag + " ")) return { ok: l.startsWith(tag + " OK"), lines, literal };
      lines.push(l);
      const n = Number(/\{(\d+)\}$/.exec(l)?.[1] ?? 0);
      if (n > 250_000) throw new Trouble(FAILED, "message too long");
      if (n) literal = Buffer.from(await t.bytes(n));
    }
  }
}

const uids = (found) => found.lines.filter((l) => l.startsWith("* SEARCH")).flatMap((l) => l.split(" ").map(Number).filter(Boolean));
const clean = (s) => (s ?? "").replace(/[^\x20-\x7E]/g, "").replace(/\s+/g, " ").trim().slice(0, 200);
const address = (from = "") => (/<([^<>]*)>\s*$/.exec(from)?.[1] ?? from).trim().toLowerCase();

export function message(text, from, to, id, subject, root = null) {
  // base64: no line too long, none that is a lone dot
  const body = Buffer.from(text, "utf8").toString("base64").replace(/.{76}/g, "$&\r\n");
  return [`From: <${from}>`, `To: <${to}>`, ...(root ? [`Subject: Re: ${root.subject}`, `In-Reply-To: ${root.id}`, `References: ${root.id}`] : [`Subject: ${subject}`]), `Date: ${new Date().toUTCString().replace("GMT", "+0000")}`,
    `Message-ID: ${id}`, "MIME-Version: 1.0", "Content-Type: text/plain; charset=utf-8",
    "Content-Transfer-Encoding: base64", "", body, ".", ""].join("\r\n");
}

/** Who sent an email, and its text. @param {Buffer} raw */
export function parse(raw) {
  const s = latin(raw).replaceAll("\r\n", "\n");
  const all = parts(s, 0);
  return {
    sender: address(split(s).head.from),
    text: all.find((p) => !p.html)?.text ?? (all[0] ? strip(all[0].text) : ""),
  };
}

function split(s) {
  const gap = s.startsWith("\n") ? 0 : s.indexOf("\n\n");
  if (gap < 0) return { head: {}, body: s };
  const head = {};
  for (const l of s.slice(0, gap).replace(/\n[ \t]+/g, " ").split("\n")) {
    const c = l.indexOf(":");
    if (c > 0) head[l.slice(0, c).toLowerCase()] ??= l.slice(c + 1).trim();
  }
  return { head, body: s.slice(s.startsWith("\n") ? 1 : gap + 2) };
}

function parts(s, depth) {
  const { head, body } = split(s);
  const type = head["content-type"] ?? "text/plain", kind = type.toLowerCase();
  const value = (n) => new RegExp(`${n}=(?:"([^"]*)"|([^;\\s]+))`, "i").exec(type)?.slice(1).find(Boolean);
  if (kind.startsWith("multipart/") && depth < 6 && value("boundary")) {
    return ("\n" + body).split("\n--" + value("boundary")).slice(1).filter((p) => !p.startsWith("--"))
      .flatMap((p) => parts(p.slice(p.indexOf("\n") + 1), depth + 1));
  }
  if (!/^text\/(plain|html)/.test(kind) || /^attachment/i.test(head["content-disposition"] ?? "")) return [];
  const how = (head["content-transfer-encoding"] ?? "").toLowerCase();
  const bytes = how === "base64" ? Buffer.from(body, "base64")
    : Buffer.from(how === "quoted-printable"
      ? body.replace(/=\n/g, "").replace(/=([0-9A-F]{2})/gi, (_, h) => String.fromCharCode(parseInt(h, 16))) : body, "latin1");
  const single = /^(iso-8859|windows-125)/i.test(value("charset") ?? "");
  return [{ html: kind.startsWith("text/html"), text: new TextDecoder(single ? "windows-1252" : "utf-8").decode(bytes) }];
}

function strip(html) {
  return html.replace(/\s+/g, " ").replace(/<(style|script|head)[ >].*?<\/\1>/gi, "").replace(/<li[^>]*>/gi, "\n- ")
    .replace(/<br[^>]*>|<\/(div|tr|h[1-6])>/gi, "\n").replace(/<\/(p|ul|ol)>/gi, "\n\n").replace(/<[^>]+>/g, "")
    .replace(/&nbsp;/g, " ").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;|&rsquo;/g, "'").replace(/&amp;/g, "&")
    .replace(/ *\n */g, "\n").replace(/\n{3,}/g, "\n\n").replace(/ {2,}/g, " ").trim();
}

/** What the watch's font can show, as UTF-8, at most 4096 bytes, without the mail quoted under a reply. */
export function forWatch(raw) {
  const lines = [];
  for (const l of raw.replaceAll("\r\n", "\n").split("\n")) {
    const t = l.trim();
    if (t.startsWith("________") || t.startsWith("-----Original Message") || (t.startsWith("On ") && t.endsWith("wrote:"))) break;
    lines.push(l);
  }
  const shown = (s) => /^[\n\x20-\x7E\u00A1-\u00FF\u2019\u201C\u201D\u2022\u2026]*$/.test(s);
  const text = [...lines.join("\n").normalize("NFC").replace(/[\u2010-\u2015\u2212]/g, "-").replace(/\u2018/g, "'").replace(/[\u00A0\u202F\t]/g, " ")]
    .map((c) => { if (shown(c)) return c; const p = c.normalize("NFD").replace(/\p{M}/gu, ""); return shown(p) ? p : ""; }).join("").trim();
  const bytes = Buffer.from(text), more = "... (more in Gmail)";
  if (bytes.length <= 4096) return bytes;
  let end = 4096 - more.length;
  while ((bytes[end] & 0xC0) === 0x80) end--;
  return Buffer.concat([bytes.subarray(0, end), Buffer.from(more)]);
}
