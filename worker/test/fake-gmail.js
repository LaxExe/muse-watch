import net from "node:net";

/** A pretend Gmail: takes the password "goodpassword", keeps what is sent, offers `inbox`. */
export async function fakeGmail() {
  const g = { sent: [], heard: "", inbox: [], drop: false };
  const serve = (hello, talk) => new Promise((ok) => {
    const s = net.createServer((c) => {
      let held = "", state = {};
      c.on("error", () => {});
      c.write(hello + "\r\n");
      c.on("data", (d) => {
        held += d.toString("latin1"); g.heard += d.toString("latin1");
        for (let at; (at = held.indexOf("\r\n")) >= 0;) { const l = held.slice(0, at); held = held.slice(at + 2); talk(c, l, state); }
      });
    });
    s.listen(0, "127.0.0.1", () => ok([s, s.address().port]));
  });
  const [a, smtp] = await serve("220 fake", (c, l, st) => {
    const say = (t) => c.write(t + "\r\n");
    if (st.data) { if (l !== ".") return st.data.push(l); g.sent.push({ to: st.to, raw: st.data.slice(1).join("\r\n") }); st.data = null; return g.drop ? c.destroy() : say("250 sent"); }
    if (l.startsWith("EHLO")) say("250-fake\r\n250 AUTH PLAIN");
    else if (l.startsWith("AUTH")) say(Buffer.from(l.split(" ")[2], "base64").toString().endsWith("\0goodpassword") ? "235 ok" : "535-no\r\n535 bad");
    else if (l.startsWith("RCPT")) { st.to = l; say("250 ok"); } else if (l === "DATA") { st.data = [null]; say("354 go"); } else if (l === "QUIT") c.end("221 bye\r\n"); else say("250 ok");
  });
  const [b, imap] = await serve("* OK fake", (c, l) => {
    const [tag, ...r] = l.split(" "), cmd = r.join(" ");
    if (cmd.startsWith("LOGIN")) c.write(`${tag} ${cmd.endsWith('"goodpassword"') ? "OK" : "NO"} x\r\n`);
    else if (cmd.startsWith("LIST")) c.write(`* LIST (\\HasNoChildren) "/" "INBOX"\r\n* LIST (\\All \\HasNoChildren) "/" "[Gmail]/Alle Nachrichten"\r\n${tag} OK\r\n`);
    else if (cmd.startsWith("UID SEARCH")) {
      const want = /SUBJECT "([^"]*)"/.exec(cmd)[1].toLowerCase();
      c.write(`* SEARCH ${g.inbox.flatMap((m, i) => (/^Subject: (.*)$/im.exec(m)?.[1].toLowerCase().includes(want) ? [i + 1] : [])).join(" ")}\r\n${tag} OK\r\n`);
    }
    else if (cmd.startsWith("UID FETCH")) { const m = Buffer.from(cmd.includes("HEADER") ? g.inbox[Number(r[2]) - 1].split("\r\n\r\n")[0] + "\r\n\r\n" : g.inbox[Number(r[2]) - 1]); c.write(Buffer.concat([Buffer.from(`* 1 FETCH (UID ${r[2]} BODY[]<0> {${m.length}}\r\n`), m, Buffer.from(`)\r\n${tag} OK\r\n`)])); }
    else c.write(`* 3 EXISTS\r\n${tag} OK\r\n`);
  });
  return Object.assign(g, { smtp, imap, close() { a.close(); b.close(); } });
}
