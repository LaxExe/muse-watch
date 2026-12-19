// Muse Watch's web service (../PROTOCOL.md): the watch's recording in, an email to Muse out.
import { connect } from "cloudflare:sockets";
import { DurableObject } from "cloudflare:workers";
import { Buffer } from "node:buffer";
import { BLOCK, decode, double, wavHead } from "./speech.js";
import { FAILED, Gmail, NO_WORDS, Trouble, forWatch } from "./mail.js";

const KEEP_MS = 10 * 60_000;
/** The iPhone gives up on a request after 6 s: say "still working" before that. */
const WAIT_MS = 4_000;
const answer = (status, body = null) => new Response(body, { status });

async function allowed(request, env) {
  if (!env.KEY) return false;
  const hash = (s) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(s));
  const [a, b] = await Promise.all([hash(request.headers.get("Authorization") ?? ""), hash(`Bearer ${env.KEY}`)]);
  return crypto.subtle.timingSafeEqual(a, b);
}

export default {
  async fetch(request, env) {
    if (!(await allowed(request, env))) return answer(401);
    return env.DESK.get(env.DESK.idFromName("muse")).fetch(request);
  },
};

/** One desk for one user: it keeps a recording while it arrives and remembers what became of it. */
export class Desk extends DurableObject {
  #work = new Map();

  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec("CREATE TABLE IF NOT EXISTS audio (rec TEXT, n INTEGER, at INTEGER, blocks INTEGER, loud INTEGER, data BLOB, PRIMARY KEY (rec, n))");
    // status 202: being worked on
    this.sql.exec("CREATE TABLE IF NOT EXISTS done (rec TEXT PRIMARY KEY, at INTEGER, status INTEGER)");
    this.thread = `thread ${env.GMAIL} ${env.THREAD}`;
    this.gmail = new Gmail(env, (host, port) => this.dial(host, port));
  }

  dial(hostname, port) { return connect({ hostname, port }, { secureTransport: "on", allowHalfOpen: false }); }

  /** The email to reply to, looked up once. Null: there is none yet. */
  async root() {
    let root = await this.ctx.storage.get(this.thread);
    if (!root && (root = await this.gmail.root())) await this.ctx.storage.put(this.thread, root);
    return root ?? null;
  }

  async words(audio) {
    const r = await this.env.AI.run("@cf/openai/whisper-large-v3-turbo", { audio: Buffer.from(audio).toString("base64"), vad_filter: true });
    return (r.text ?? "").trim();
  }

  async fetch(request) {
    const url = new URL(request.url), q = url.searchParams, at = Number(q.get("n") ?? 0);
    const rec = /^[0-9a-f]{8}$/.test(q.get("i") ?? "") ? q.get("i") : null;
    try {
      switch (`${request.method} ${url.pathname}`) {
        case "POST /a": return await this.audio(rec, at, new Uint8Array(await request.arrayBuffer()));
        case "POST /e": return await this.end(rec, at);
        case "GET /m": return await this.page(at);
        case "POST /v": await this.ctx.storage.put("seen", at); return answer(200);
        case "GET /check": {
          await this.gmail.check();
          return answer(200, (await this.root()) ? "found\n" : "new\n");
        }
        default: return answer(404);
      }
    } catch (e) {
      console.error(e.message);
      return answer(e.status ?? FAILED, e instanceof Trouble ? e.message + "\n" : null);
    }
  }

  status(rec) { return this.sql.exec("SELECT status FROM done WHERE rec = ?", rec).toArray()[0]?.status; }

  async audio(rec, n, data) {
    if (!rec || !Number.isInteger(n) || n < 0 || n > 125 || !data.length || data.length > 8 * BLOCK || data.length % BLOCK) return answer(400);
    if (this.status(rec) === undefined) {
      // a piece can come twice: the first one stays
      // decoded here, piece by piece: no single request has much to compute (the free plan counts it)
      const pcm = decode(data), loud = pcm.some((v) => Math.abs(v) > 300) ? 1 : 0;
      this.sql.exec("INSERT OR IGNORE INTO audio VALUES (?, ?, ?, ?, ?, ?)", rec, n, Date.now(), data.length / BLOCK, loud, double(pcm));
      if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + KEEP_MS);
    }
    return answer(200);
  }

  /** Asked again and again until it is done; the email goes out once whatever happens. */
  async end(rec, blocks) {
    if (!rec || !(blocks > 0)) return answer(400);
    if (this.status(rec) === undefined) {
      const all = this.sql.exec("SELECT n, blocks, loud, data FROM audio WHERE rec = ? ORDER BY n", rec).toArray();
      const have = all.reduce((s, r) => s + r.blocks, 0);
      if (all.some((r, i) => r.n !== i) || have !== blocks) return answer(409);
      // written down before the work starts, in the same turn: no second start
      this.sql.exec("INSERT INTO done VALUES (?, ?, 202)", rec, Date.now());
      const job = this.deliver(rec, all);
      this.#work.set(rec, job);
      this.ctx.waitUntil(job);
    }
    const job = this.#work.get(rec);
    if (job) await Promise.race([job, new Promise((ok) => setTimeout(ok, WAIT_MS))]);
    const status = this.status(rec);
    // the service restarted in the middle: whether the email went out is not known
    return answer(status === 202 && !this.#work.has(rec) ? FAILED : status);
  }

  async deliver(rec, pieces) {
    let status = 200;
    try {
      const sound = pieces.map((p) => new Uint8Array(p.data)), size = sound.reduce((s, b) => s + b.length, 0);
      if (!pieces.some((p) => p.loud)) throw new Trouble(NO_WORDS, "silence");
      // Gmail's door is opened while the words are still being worked out: a second or so less to wait
      const door = this.gmail.open(), thread = this.root();
      let text, root;
      try {
        text = await this.words(Buffer.concat([wavHead(size), ...sound]));
        if (!/[\p{L}\p{N}]/u.test(text)) throw new Trouble(NO_WORDS, "no words");
        root = await thread;
      } catch (e) {
        thread.catch(() => {});
        door.then((t) => this.gmail.leave(t), () => {});
        throw e;
      }
      const next = await this.gmail.send(text, root, await door);
      if (!root) await this.ctx.storage.put(this.thread, next).catch(() => {}); // sent is sent
    } catch (e) {
      console.error(e.message);
      status = e.status ?? FAILED;
    }
    this.sql.exec("UPDATE done SET status = ? WHERE rec = ?", status, rec);
    this.sql.exec("DELETE FROM audio WHERE rec = ?", rec);
    this.#work.delete(rec);
  }

  /** `mid flags total:u16 text`: Muse's newest full answer from byte `at` on. */
  async page(at) {
    if (this.env.FULL_REPLIES !== "yes") return answer(204);
    if (at === 0) {
      const l = await this.gmail.latest();
      const text = l ? forWatch(l.text) : null;
      if (!text?.length) return answer(204);
      await this.ctx.storage.put("letter", { mid: l.id % 256, text: new Uint8Array(text) });
    }
    const l = await this.ctx.storage.get("letter");
    if (!l || !Number.isInteger(at) || at < 0 || at >= l.text.length) return answer(204);
    const unread = (await this.ctx.storage.get("seen")) !== l.mid;
    return answer(200, Buffer.concat([Buffer.from([l.mid, unread ? 1 : 0, l.text.length & 255, l.text.length >> 8]), l.text.subarray(at, at + 2044)]));
  }

  async alarm() {
    const old = Date.now() - KEEP_MS;
    this.sql.exec("DELETE FROM audio WHERE at <= ?", old);
    this.sql.exec("DELETE FROM done WHERE at <= ?", old);
    const left = this.sql.exec("SELECT (SELECT count(*) FROM audio) + (SELECT count(*) FROM done) AS n").one().n;
    if (left) await this.ctx.storage.setAlarm(Date.now() + KEEP_MS);
  }
}
