# OpenNotch

A MacBook-style notch for Windows 10 and 11. It sits at the top centre of your screen and
shows what's playing, your devices and your system at a glance. It's light too: when nothing
moves it draws nothing, so it uses almost no CPU while idle.

## Get started

1. Download **`release/OpenNotch.exe`** from this repository.
2. Double-click it. There's nothing to install.

The first time, Windows may say "Windows protected your PC" because the app isn't signed.
Click **More info → Run anyway**.

To check your copy is the real one, run `Get-FileHash .\OpenNotch.exe` in PowerShell and
compare the result with the SHA-256 listed in that version's notes on the Releases page.

To quit, click the notch icon in the tray (by the clock) and choose **Quit OpenNotch**.

## Using it

Hover over the notch to open it, or click it if you set that up in Settings. Move away and it
closes after a moment. To switch pages, scroll on the open notch or click its left or right
edge; the pages go round in a loop, and it opens on the page you used last.

- **Home**: the time, date and battery. A green dot shows when an app is using the camera, an
  orange dot for the microphone; hover over the dots to see which apps. The closed notch also
  shows a short pop-up when you press Caps Lock, plug the charger in or out, or a download
  finishes in your Downloads folder (if the notch is open then, it shows once it closes).
- **Music**: album art, a live waveform and full controls for whatever is playing (Apple Music,
  Spotify, browsers and more). Shuffle and repeat appear for apps that support them. If several
  apps are playing, each gets a tab. While music plays, the closed notch shows the album art and
  a small waveform. With Synced lyrics on, the lyrics show under the controls, filling in word by word as
  they're sung (a line at a time for songs without word timing). Timing is exact with Spotify and
  browsers; Apple Music only reports whole seconds, so its lyrics can be slightly off for the
  first seconds of a song.
- **File shelf**: drag files onto the notch to keep them handy, then drag them out onto any
  folder or app. Files are always copied; the originals stay where they are.
- **Controls**: volume and brightness sliders, mute, and your audio output and input devices.
  The volume and brightness keys show a small slider in the closed notch.
- **Network**: turn Wi-Fi and Bluetooth on or off, join a Wi-Fi network (type the password right
  in the notch) or connect headphones and speakers.
- **System**: CPU, RAM, GPU and disk usage.
- **Claude**: your Claude plan, and how much of your session (5-hour) and weekly limits you've
  used, and when each resets. A white tick on each ring shows how much of the window has passed,
  and the line under it says whether you're on pace, how full it'll be at reset if you're running
  ahead, or when you'd run out at this rate. Shows when Claude Code is signed in with a Claude
  account (Pro or Max) on this PC. At 90% the closed notch shows a short warning, once per limit.
  While the Claude app is the active window, the closed notch (and the thin bar over a maximised
  Claude) shows both limits instead of the clock.
- **Pin** (top right of the open notch): keeps it open.

**Settings** (the gear on Home):

- **General**: launch at startup; Always show, which keeps the notch full size even over
  full-screen and maximised apps; Replace Windows pop-ups, which shows the notch's slider
  instead of Windows' volume pop-up when you press the volume keys; Full size with music, which
  keeps the notch full size over maximised apps while music plays (turn it off to let it shrink
  to the thin bar there too); Synced lyrics (off until you
  turn it on); and Position, which puts the notch on the top, bottom, left or
  right edge of the screen (also in the tray icon's menu). On the left and right the closed
  notch is a tall pill and every page has a narrow, tall layout.
- **Motion**: animation speed, how long the pointer rests on the notch before it opens (0.15 to
  1.5 seconds), and whether it opens on hover, click or both.
- **Pages**: turn pages on or off and drag them into your own order.

**Full-screen apps** (games, videos, F11): the notch hides completely and comes back when you
leave full screen. **Maximised apps**: it shrinks to a thin bar that opens like the notch does (while music plays it stays full size, unless you turn off Full size with music).

## Privacy

- Everything stays on your PC and nothing is collected. There are two internet connections.
- Synced lyrics, only if you turn them on: when a song starts, the title, artist and length of the
  song playing go to LRCLIB (lrclib.net) to find its lyrics. They're kept only while the song
  plays and never saved.
- The Claude page: it uses Claude Code's sign-in (`%USERPROFILE%\.claude\.credentials.json`) to ask
  Anthropic for your usage, the same way Claude Code does, every few minutes. When that sign-in
  expires it renews it and saves the new one back to that file, so Claude Code stays signed in.
  Without Claude Code, the page is hidden and nothing is sent.
- It saves only one file, `%APPDATA%\OpenNotch\settings.ini`, with your settings and the last
  page you were on. "Launch at startup" adds one entry to Windows' startup apps, removed when
  you turn it off.
- Wi-Fi passwords you type go to Windows, which stores them as the Wi-Fi menu does. The app
  doesn't keep them.

## What's new

See [CHANGELOG.md](CHANGELOG.md).
