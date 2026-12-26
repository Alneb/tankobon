# The Android app

`android/` is an app for phones, tablets and e-ink readers with Android 12 or later: Kotlin and Compose, on the
server's own API (`API.md`). One APK serves every screen. It is published with each change as a release
`android-<build>`; an installed app looks once a day and offers the newer build under **More**.

## Signing in

The app asks for the server's address. When the server answers, that is all. When a sign-in proxy answers in its place
(`AUTH.md`), there are two ways:

- Authelia, or a proxy that answers the same calls: the app has its own screen (`android/authelia`): name and password,
  then a security key or a one-time code. A YubiKey, over NFC or USB, needs Android 14 and an app that offers it to
  others, such as [Authnkey](https://github.com/mimi89999/Authnkey).
- Any other: the proxy's own page in a browser view inside the app.

Either way the app keeps the proxy's cookie, as a browser does. Where the proxy gives out tokens for apps, a token can be pasted instead; it is sent as the
password of Basic authentication, with the user `token`.

An account that may only read keeps what it reads on the device, as in the web UI, and has no *Browse* and no *History*.
The app asks again what the account may do whenever it is opened.

## Reading

- **Chapters follow each other** (`ui/Reel.kt`). The next one is put behind the open one as soon as that is opened, and
  the one before in front of it near its beginning, so a turn or a scroll goes over the border like over any other. The
  reader stops only where chapters are missing, at the last one, or with *Stop between chapters*.
- **Pages come ahead of the reader** (`ui/Pages.kt`, `Ahead.kt`): five are decoded, and the next forty, over into the
  following chapters, are fetched to a cache of 2 GB on the device; eight where the connection is metered. A series'
  screen already fetches the first pages of the chapter to go on with.
- A page that is zoomed in on is decoded again with all its detail. The slider shows the page it would go to.

## Without a connection

- **Chapters kept on the device** (`Offline.kt`): a series' download button, over Wi-Fi only unless told otherwise.
  The next few can follow when one is finished, and a finished one can go.
- **What the screens showed last** (`Net.getKept`) stays, so the library and its series open offline.
- **Where you are** (`Reading.kt`) is written on the device first and sent when the server answers. A place older than
  ten minutes is checked against the server before it is sent: if the chapter was read on something else since, that
  one stands, unless the chapter was finished here.

## E-ink

The app knows BOOX and a few other makers' tablets, and *Settings › E-ink screen* turns it on or off for any other.
Then (`Eink.kt`):

- The look is black on white, an eighth larger, with thicker lines. There are no ripples, no slides, no spinners and no
  flings, since each frame of those leaves a ghost. Sliders become buttons, and lists have two buttons that go a screen
  at a time. Percentages step by 25.
- A page is decoded once to the panel's own pixels, and the pages around it are decoded ahead.
- After a turned page (each, or every 3 or 6) and after a new screen, the panel gets a *calm* refresh: the REGAL
  waveform, which takes most ghosts away without the black flash. Screens other than the reader do so at most every
  five seconds. The full black flash is only done when asked for: the reader's ⟳ or *More › Clear the screen*.
- While a list or a strip scrolls, a BOOX draws with its fast waveform (A2 with dither). Newer BOOX firmware keeps that
  for apps on its own list. *Settings* then offers to ask the device to add this app; it is never done unasked.
- The reader has contrast and colour settings for pale colour panels.

The refreshes use BOOX's own framework by reflection. On other e-ink tablets the look is the same and the device
refreshes as it does by itself.

## Notes on pages

In the reader, the pen in the upper bar starts writing on the pages. It is there on devices with a pen: those with a
digitizer of its own, and any other once a pen has touched its screen. The pen writes, its other end or its button
erases, and a finger still turns pages with a swipe, or writes when the hand in the bar is on. *More › Notes* lists every
page with something written on it.

On a BOOX the line under the pen is drawn by the screen itself (`QuickInk.kt`), as in its own notes app, and the app's
lasting copy follows when the pen rests. That needs the app on the BOOX's list, which *Settings* offers to ask for;
without it the app draws the line, a little later.

Notes are kept on the device first (`Notes.kt`: a file for each chapter, points as parts of the page's width and height),
so they can be written without a connection. They go to the server a few seconds after the pen rests, and from there to
the person's other devices when the app is opened there. Where two devices wrote on the same page, the later one stays.
A guest's notes stay on the device.

## Pictures

Pages come as the server has them. JPEG, PNG, WebP and GIF are shown by Android. JPEG XL, which Android cannot show, is
decoded in the app with libjxl (`Jxl.kt`), and AVIF with libavif (`Avif.kt`): Android can show it, but through the
device's video decoder, and on some devices that garbles the page. A page is decoded at most half as wide again as the
screen.

## Building

GitHub builds it (`.github/workflows/android.yml`): debug build, unit tests, lint, then the signed release. By hand:
`cd android && ./gradlew :app:assembleDebug`, with JDK 17 or later and the Android SDK 36.

A fork signs with its own key, kept in two repository secrets. Without them nothing is published:

    keytool -genkeypair -keystore release.jks -storetype PKCS12 -alias tankobon -keyalg RSA -keysize 4096 -validity 36500 -dname CN=tankobon
    base64 -w0 release.jks | gh secret set ANDROID_KEYSTORE_BASE64
    gh secret set ANDROID_KEYSTORE_PASSWORD

Keep the key: Android updates an app only with one signed by the same key. A fork also changes `applicationId`
(`app/build.gradle.kts`) and `RELEASES` (`AppUpdate.kt`).
