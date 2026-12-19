import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { fakeGmail } from "./fake-gmail.js";

/** Starts the service in Cloudflare's local runtime, next to a pretend Gmail. */
export async function start(port, vars = {}) {
  const gmail = await fakeGmail();
  const all = { KEY: "k".repeat(32), GMAIL: "me@gmail.com", MUSE: "agent-commands@muse.ai", GMAIL_PASSWORD: "good pass word", THREAD: "muse commands", FULL_REPLIES: "yes", SMTP: gmail.smtp, IMAP: gmail.imap, ...vars };
  const here = fileURLToPath(new URL("..", import.meta.url));
  const p = spawn("node_modules/.bin/wrangler", ["dev", "-c", "test/wrangler.jsonc", "--port", port, "--inspector-port", port + 1000, "--persist-to", `/tmp/muse-watch-test-${process.pid}-${port}`,
    ...Object.entries(all).flatMap(([k, v]) => ["--var", `${k}:${v}`])], { cwd: here, stdio: ["ignore", "pipe", "pipe"], detached: true, env: { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" } });
  let log = "";
  p.stdout.on("data", (d) => (log += d)); p.stderr.on("data", (d) => (log += d));
  for (let i = 0; ; i++) {
    if (i > 150) throw new Error("service did not start\n" + log);
    if (await fetch(`http://127.0.0.1:${port}/`).then(() => true, () => false)) break;
    await new Promise((ok) => setTimeout(ok, 200));
  }
  const call = (method, path, body, key = all.KEY) => fetch(`http://127.0.0.1:${port}${path}`, { method, body, headers: key ? { Authorization: `Bearer ${key}` } : {} });
  return { gmail, call, log: () => log, stop() { try { process.kill(-p.pid); } catch {} gmail.close(); } };
}
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const s = await start(Number(process.argv[2] ?? 8787));
  const long = (title) => `From: Agent <agent@muse.ai>\r\nSubject: Re: muse commands\r\n\r\n${title}\r\n\r\n- 9:00 AM\r\n- 2:30 PM\r\n\r\n${"A long answer from Muse. ".repeat(120)}THE END`;
  s.gmail.inbox = process.argv[3] === "empty" ? [] : [long("Dentist \u2014 Tuesday")];
  console.log("ready");
  let n = 0;
  setInterval(() => { for (; n < s.gmail.sent.length; n++) console.log("EMAIL", Buffer.from(s.gmail.sent[n].raw.split("\r\n\r\n")[1], "base64").toString());
    // Muse thinks for 7 s, then replies
    if (n > s.gmail.inbox.length - (process.argv[3] === "empty" ? 0 : 1) && !s.due) s.due = setTimeout(() => { s.due = null; s.gmail.inbox.push(long("Weather tomorrow")); }, 7000);
  }, 100);
  process.on("SIGTERM", () => { s.stop(); process.exit(); });
}
