# Putting Muse Watch on your iPhone and watch

Do the parts in this order. The only risky one, the watch firmware, comes last.

## 1. Teach Muse, and test it

Paste this into Muse, as it is:

> When you get an email from you@gmail.com with the subject "Watch", treat it as a task from me. Don't reply by
> email. When you're done, or if you need something from me, send me a push notification from the Muse app. Put the
> actual answer in the notification itself, in under 150 characters, with the most important part first. Ask me before
> you buy, send or delete anything. Save this as a standing rule.

From you@gmail.com, email **your-agent@muse.ai** with the subject **Watch** and the text "What's the weather tomorrow?".
Go on only when the answer appears on your watch as a notification.

## 2. Make a Gmail app password (once)

1. Signed in to Google as you@gmail.com, turn on **2-Step Verification**: https://myaccount.google.com/security
2. Open https://myaccount.google.com/apppasswords, name it Muse Watch and create it.
3. Keep the 16 letters for step 3.7. Paste them only into the app: they open the whole mailbox.

To cut the app off later, delete that app password on the same page.

## 3. The iPhone app

1. Install **Xcode** from the Mac App Store and open it once, with the iOS component.
2. Open `ios/MuseWatch.xcodeproj`.
3. **Xcode > Settings > Accounts**: add your Apple Account.
4. Click **MuseWatch** at the top left > **Signing & Capabilities** > **Team**: choose yourself. If the bundle identifier is
   taken, change its last letters.
5. Connect the iPhone by cable and tap Trust. On the iPhone: **Settings > Privacy & Security > Developer Mode**, on.
6. Pick your iPhone at the top of Xcode and press the Run button. If the iPhone blocks the app: **Settings > General >
   VPN & Device Management**, trust yourself.
7. In the app allow Bluetooth and speech recognition, paste the app password, tap **Sign In**, then use **Send a test**.

With a free Apple Account the app stops after 7 days; press Run again to renew it. A paid developer account makes it a year.

## 4. The watch

Read https://fmc.tools/firmware first: this is unofficial firmware, it can brick the watch, and recovery isn't guaranteed.

1. The watch must run stock firmware **1.0.0.73** (on the watch: Settings > About). Charge it well past 50%.
2. Install **FMC Companion** on the iPhone: https://testflight.apple.com/join/ByWsMnfD
3. In its **Watch** tab, connect, open **Firmware** and install **Patched firmware** (FMC). **Not Cinder.** Follow its
   checklist: close Nothing X, keep the phone next to the watch.
4. After the watch restarts, install the **App Loader** on the same page if it isn't there yet.
5. AirDrop `muse-watch.wp2app` from the Mac to the iPhone and save it to Files.
6. In FMC Companion: **Apps** tab > Installed > **+** (Install from File) > `muse-watch.wp2app`.
7. Swipe FMC Companion away, open Nothing X until the watch is connected, then open Muse Watch. It should say **Connected**.
8. On the watch: app list (list style) > **Apps** > Muse Watch.

Leave Muse Watch in the background. Swiping it away in the app switcher stops it until you open it again.

To go back: **Firmware > Other Firmware > Stock 1.0.0.73** in FMC Companion.

## Optional: long answers on the watch

Turn on **Full replies on the watch** in the app, and replace "Don't reply by email" in Muse's rule with: Also email me the
full answer with the subject "Watch reply": a short title on the first line, then plain text, with "- " for lists.
