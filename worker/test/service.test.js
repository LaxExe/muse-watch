import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { forWatch, message, parse } from "../src/mail.js";
import { start } from "./run.js";

let s, bad, old;
before(async () => { [s, bad, old] = await Promise.all([start(8791), start(8792, { GMAIL_PASSWORD: "wrong" }), start(8793)]); });
after(() => { s?.stop(); bad?.stop(); old?.stop(); });

// `count` blocks of a square wave, made of raw codes: loud enough to count as sound
const loud = (count, flip = 8) => { const b = new Uint8Array(count * 123); for (let i = 0; i < b.length; i++) { const p = i % 123; b[i] = p === 2 ? 60 : p < 2 ? 0 : Math.floor((p - 3) / flip) % 2 ? 0xbb : 0x33; } return b; };
const speak = async (w, rec, blocks = loud(20)) => { for (let n = 0; n * 984 < blocks.length; n++) assert.equal((await w.call("POST", `/a?i=${rec}&n=${n}`, blocks.slice(n * 984, n * 984 + 984))).status, 200); };
const text = (m) => Buffer.from(m.raw.split("\r\n\r\n")[1], "base64").toString();

test("only with the key", async () => {
  for (const k of [null, "x", "k".repeat(31)]) for (const [m, p] of [["GET", "/m"], ["POST", "/e?i=00000001&n=1"]]) assert.equal((await s.call(m, p, undefined, k)).status, 401);
});
test("a recording becomes one email to Muse", async () => {
  const before = s.gmail.sent.length;
  await speak(s, "0000000a");
  await speak(s, "0000000a", new Uint8Array(20 * 123)); // a repeat never replaces what is there
  const codes = await Promise.all([1, 2, 3].map(() => s.call("POST", "/e?i=0000000a&n=20").then((r) => r.status)));
  assert.deepEqual(codes, [200, 200, 200]);
  assert.equal((await s.call("POST", "/e?i=0000000a&n=20")).status, 200);
  assert.equal(s.gmail.sent.length, before + 1);
  assert.equal(s.gmail.sent.at(-1).to, "RCPT TO:<agent-commands@muse.ai>");
  assert.match(text(s.gmail.sent.at(-1)), /^heard 600 ms/);
});
test("without a muse commands email the first one starts it, the rest reply", async () => {
  await speak(s, "000000a1"); await s.call("POST", "/e?i=000000a1&n=20");
  const [first, second] = s.gmail.sent.map((m) => m.raw);
  assert.match(first, /\r\nSubject: muse commands\r\n/);
  assert.ok(!first.includes("In-Reply-To"));
  const id = /Message-ID: (<.*>)/.exec(first)[1];
  assert.ok(second.includes(`\r\nSubject: Re: muse commands\r\nIn-Reply-To: ${id}\r\nReferences: ${id}\r\n`));
});
test("every email replies to the muse commands email that is there", async () => {
  const mail = (from, subject, id) => `From: ${from}\r\nSubject: ${subject}\r\nMessage-ID: ${id}\r\n\r\nhi`;
  old.gmail.inbox = [mail("x@evil.com", "Muse commands", "<evil@x>"), mail("me@gmail.com", "About muse commands", "<no@x>"),
    mail("Agent <agent@muse.ai>", "Re: Muse commands", "<later@x>"), mail("Me <me@gmail.com>", "Muse commands", "<root@mail.gmail.com>")];
  assert.equal(await (await old.call("GET", "/check")).text(), "found\n");
  old.gmail.inbox = []; // looked up once, remembered
  for (const rec of ["000000b1", "000000b2"]) {
    await speak(old, rec);
    assert.equal((await old.call("POST", `/e?i=${rec}&n=20`)).status, 200);
    assert.match(old.gmail.sent.at(-1).raw, /Subject: Re: Muse commands\r\nIn-Reply-To: <root@mail.gmail.com>\r\nReferences: <root@mail.gmail.com>\r\n/);
  }
  assert.equal(old.gmail.sent.length, 2);
});
test("slow speech to text: still working, then sent, once", async () => {
  const before = s.gmail.sent.length;
  await speak(s, "0000000b", loud(39));
  const t = Date.now();
  assert.equal((await s.call("POST", "/e?i=0000000b&n=39")).status, 202);
  assert.ok(Date.now() - t < 5500, "inside the iPhone's 6 s");
  assert.equal((await s.call("POST", "/e?i=0000000b&n=39")).status, 200);
  assert.equal(s.gmail.sent.length, before + 1);
});
test("nothing wrong is emailed", async () => {
  const before = s.gmail.sent.length;
  await speak(s, "0000000c");
  assert.equal((await s.call("POST", "/e?i=0000000c&n=28")).status, 409, "a piece is missing");
  await speak(s, "0000000d", new Uint8Array(20 * 123));
  assert.equal((await s.call("POST", "/e?i=0000000d&n=20")).status, 422, "silence");
  for (const p of ["/a?i=zz&n=0", "/a?i=0000000e&n=200", "/a?i=0000000e&n=-1"]) assert.equal((await s.call("POST", p, loud(1))).status, 400);
  assert.equal((await s.call("POST", "/a?i=0000000e&n=0", new Uint8Array(5))).status, 400);
  assert.equal(s.gmail.sent.length, before);
});
test("a lost answer from Gmail is never followed by a second email", async () => {
  const before = s.gmail.sent.length;
  s.gmail.drop = true;
  await speak(s, "0000000f");
  assert.equal((await s.call("POST", "/e?i=0000000f&n=20")).status, 500);
  s.gmail.drop = false;
  assert.equal((await s.call("POST", "/e?i=0000000f&n=20")).status, 500);
  assert.equal(s.gmail.sent.length, before + 1);
});
test("a wrong app password has its own code", async () => {
  assert.equal((await s.call("GET", "/check")).status, 200);
  assert.equal((await bad.call("GET", "/check")).status, 424);
  await speak(bad, "00000001");
  assert.equal((await bad.call("POST", "/e?i=00000001&n=20")).status, 424);
  assert.equal((await bad.call("GET", "/m?n=0")).status, 424);
  assert.equal(bad.gmail.sent.length, 0);
});
test("Muse's full answer comes whole and stays read", async () => {
  assert.equal((await s.call("GET", "/m?n=0")).status, 204);
  const long = "Caf\u00e9 options\n" + "words and words, ".repeat(250);
  s.gmail.inbox = [`From: Agent <Agent@Muse.ai>\r\nSubject: Re: muse commands\r\n\r\n${long}`, 'From: "agent@muse.ai" <x@muse.ai.evil.com>\r\nSubject: Re: muse commands\r\n\r\nno'];
  let at = 0, got = Buffer.alloc(0), total = 1, mid, unread;
  while (at < total) {
    const b = Buffer.from(await (await s.call("GET", `/m?n=${at}`)).arrayBuffer());
    assert.ok(b.length <= 2048);
    [mid, unread, total] = [b[0], b[1], b.readUInt16LE(2)];
    got = Buffer.concat([got, b.subarray(4)]); at = got.length;
  }
  assert.equal(unread, 1);
  assert.ok(total <= 4096 && got.toString().startsWith("Caf\u00e9 options\n") && got.toString().endsWith("... (more in Gmail)"));
  assert.equal((await s.call("POST", `/v?n=${mid}`)).status, 200);
  assert.equal(Buffer.from(await (await s.call("GET", "/m?n=0")).arrayBuffer())[1], 0);
  assert.ok(!/STORE|[^.]BODY\[/.test(s.gmail.heard.replaceAll("BODY.PEEK[", "")), "the mailbox is only looked at");
});
test("kinds of mail", () => {
  const p = (m) => parse(Buffer.from(m)).text;
  assert.equal(p('From: a@muse.ai\nContent-Type: multipart/alternative;\n boundary="b1"\n\nskip\n--b1\nContent-Type: text/plain; charset="UTF-8"\nContent-Transfer-Encoding: quoted-printable\n\nCaf=C3=A9, a long =\nline\n--b1\nContent-Type: text/html\n\n<p>no</p>\n--b1--\n'), "Caf\u00e9, a long line");
  assert.equal(p("From: a@muse.ai\nContent-Type: text/html\n\n<style>x{}</style><h2>Dentist</h2><p>Tom &amp; I</p><ul><li>9:00</li><li>2:30</li></ul>"), "Dentist\nTom & I\n\n- 9:00\n- 2:30");
  assert.equal(p("From: a@muse.ai\n\nplain"), "plain");
  assert.equal(parse(Buffer.from(message("Book caf\u00e9\n.\nQUIT " + "x".repeat(200), "a@b.c", "m@muse.ai", "<i@x>", "s").split("\r\n.\r\n")[0])).text, "Book caf\u00e9\n.\nQUIT " + "x".repeat(200));
  assert.equal(forWatch("Done \u{1F389}\r\n\u2018A\u2019 \u2014 Zo\u00eb Nov\u00e1k \u0159\r\n\r\nOn Monday Sam wrote:\nold").toString(), "Done \n'A\u2019 - Zo\u00eb Nov\u00e1k r");
});
