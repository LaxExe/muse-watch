# Putting Muse Watch on your watch

No Xcode, nothing to renew. Do the parts in this order; the only risky one, the watch firmware, is part 4.

In these steps `you@gmail.com` is the Gmail address that writes to Muse, `your-agent@muse.ai` your agent's address and
"muse commands" the subject it listens to. Copy `private.example.env` to `private.env` and put yours in. Keep them to
yourself: sender addresses can be faked, so who knows all three could try to give your agent tasks. Pick your own subject.

## 1. Teach Muse, and test it

Paste this into Muse, as it is:

> When you get an email from you@gmail.com with the subject "muse commands" or "Re: muse commands", treat it
> as a task from me. When you're done, or if you need something from me, do both of these. First, reply to that email once
> with your complete answer: a short title on the first line, then an empty line, then the full answer in plain text, with
> "- " for list items and no links or tables. Don't send an email just to say you started. Second, send me one push
> notification from the Muse app with the most important part in under 150 characters. Ask me before you buy, send or
> delete anything. Save this as a standing rule and replace the old one.

From you@gmail.com, email **your-agent@muse.ai** with the subject **muse commands** (or reply in that thread if you
have one) and the text "What's the weather tomorrow?".
Every recording becomes a reply to that email, so keep it. Go on only when the answer appears on your watch as a notification.

The notification is the short version: the watch's own system cuts them at about 240 bytes. The email is how the full
answer gets into Muse Watch. It opens there by itself if the app is open, else it waits under the mic.

## 2. Make a Gmail app password (once)

1. Signed in to Google as you@gmail.com, turn on **2-Step Verification**: https://myaccount.google.com/security
2. Open https://myaccount.google.com/apppasswords, name it Muse Watch and create it.
3. Keep the 16 letters for part 3. They open the whole mailbox: type them only where part 3 asks.

To cut the service off later, delete that app password on the same page.

## 3. Your web service

It turns your speech into text and emails Muse. It runs on your own Cloudflare account and should fit the free plan.

1. Make a free Cloudflare account: https://dash.cloudflare.com/sign-up
2. Once: `./setup`. Then, in this folder, run `./deploy`. It signs you in to Cloudflare, may ask you to pick a
   name for your workers.dev address, and then asks for the app password.
3. It ends with "Done": `muse-watch.wp2app` is ready, and the header value for part 5 is on the clipboard.

## 4. The watch

Read https://fmc.tools/firmware first: this is unofficial firmware, it can brick the watch, and recovery isn't guaranteed.

1. The watch must run stock firmware **1.0.0.73** (on the watch: Settings > About). Charge it well past 50%.
2. Install **FMC Companion** on the iPhone: https://testflight.apple.com/join/ByWsMnfD
3. In its **Watch** tab, connect, open **Firmware** and install **Patched firmware** (FMC). **Not Cinder.** Follow its
   checklist: close Nothing X, keep the phone next to the watch.
4. After the watch restarts, install the **App Loader** on the same page if it isn't there yet.
5. Get five apps first: in FMC Companion's **Apps** tab pick **Store** at the top and install any five small ones. Stay in
   Store until the fifth is done. FMC Companion (18 December 2026) crashes on its Installed list with 1 to 4 apps on the
   watch, whatever they are. Keep five until that is fixed.
6. AirDrop `muse-watch.wp2app` from the Mac to the iPhone and save it to Files.
7. In FMC Companion: **Apps** tab > Installed > **+** (Install from File) > `muse-watch.wp2app`.

To go back: **Firmware > Other Firmware > Stock 1.0.0.73** in FMC Companion.

## 5. Let the watch reach your service

1. With FMC Companion open, open Muse Watch on the watch (app list, list style > **Apps**) and speak once. It says
   "Allow it in FMC Companion".
2. In FMC Companion: **Apps** > Muse Watch. Turn on the row with your `workers.dev` address.
3. Under that row: **Headers** > **Add Header**. Name `Authorization`, value: paste what `./deploy` copied (it starts with
   "Bearer"). `./key` on the Mac copies it again; with the same Apple Account it pastes straight onto the iPhone.
4. Speak again. The check mark on the watch means Gmail has sent it to Muse.

The key is what keeps strangers out: without it, anyone who finds your service's address could give Muse tasks as you.

Don't swipe FMC Companion away: the watch talks through it. If the watch says "Open FMC Companion", open it once.

## If something is off

| The watch says | Do this |
|---|---|
| Open FMC Companion | Open it on the iPhone and wait until it shows the watch |
| Allow it in FMC Companion | Part 5, step 2 |
| Check the key in Companion | Part 5, step 3 |
| Check the Gmail password | Make a new app password, then `./deploy password` |

FMC Companion closes by itself: there are 1 to 4 apps on the watch. Delete them in the watch's own Apps menu, then do part 4
from step 5.
