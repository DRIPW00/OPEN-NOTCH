# OpenNotch

A MacBook-style notch for Windows 11. It sits at the top centre of your screen and
shows what's playing, your devices and your system at a glance. It's light too: when nothing
moves it draws nothing, so it uses almost no CPU while idle, and what isn't in use isn't kept in memory.

## Get started

1. Download **[OpenNotch-Setup.exe](https://github.com/DRIPW00/OPEN-NOTCH/releases/latest/download/OpenNotch-Setup.exe)**.
2. Double-click it and choose **Install**. It's for you only and needs no administrator rights. If there's
   a newer version than the file you have, setup gets that one.
   If you've used OpenNotch before, say so: setup finds the old copies you downloaded and, if you want,
   puts them in the Recycle Bin. Your settings are kept.

In Task Manager you'll see OpenNotch more than once. One gives the taskbar back should the other ever crash;
others do a single job, such as looking up your apps, and are gone when it's done.

Prefer not to install? `release/OpenNotch.exe` in this repository is the same program and runs from
any folder.

The first time, Windows may say "Windows protected your PC" because the app isn't signed.
Click **More info → Run anyway**.

To check your copy is the real one, run `Get-FileHash .\OpenNotch-Setup.exe` in PowerShell and
compare the result with the SHA-256 listed in that version's notes on the Releases page.

To quit, click the notch icon in the tray (by the clock) and choose **Quit OpenNotch**, or use
Settings > About > Quit OpenNotch.

**To update**, open Settings > About and click **Update and restart**. A dot on the gear tells you when there's
a newer version: OpenNotch looks each time it starts (you can switch that off there). If the new version
doesn't start, the one you had comes back. Version 1.07 and older don't have this yet: run the new setup once.

**To go back to an earlier version**, run the setup again (or choose Modify in Windows' list of
installed apps), pick the version with the arrows and click **Go back**. Every version since 1.00 is there.

**To remove it**, use Windows' Settings > Apps > Installed apps. You can keep your settings.

## Using it

Hover over the notch to open it, or click it if you set that up in Settings. Move away and it
closes after a moment. To switch pages, click a tab or scroll on the open notch (in Classic, click
its left or right edge); the pages go round in a loop, and it opens on the page you used last.

- **Home**: the time, date and battery. Click the date for a month calendar and point at a
  day to see how far away it is. Click the clock for facts about today. A green dot shows when an app is using the camera, an
  orange dot for the microphone; hover over the dots to see which apps. The closed notch also
  shows a short pop-up when you press Caps Lock, plug the charger in or out, the battery runs
  low, sound moves to another device, or a download finishes in your Downloads folder (if the notch is open then, it shows once it closes).
- **Music**: album art, a live waveform (click it to change its style) and full controls for whatever is playing (Apple Music,
  Spotify, browsers and more). Shuffle and repeat appear for apps that support them. If several
  apps are playing, each gets a tab. While music plays, the closed notch shows the album art and
  a small waveform. With Synced lyrics on, the lyrics show under the controls, filling in word by word as
  they're sung (a line at a time for songs without word timing). Timing is exact with Spotify and
  browsers. Apple Music doesn't report exact times, so the lyrics go by its sound and can be
  slightly off for the first seconds of a song. The small arrow shows more lines, and clicking a
  line jumps to it in players that allow it (Apple Music doesn't).
- **File shelf**: drag files onto the notch to keep them handy, then drag them out onto any
  folder or app. Files are always copied; the originals stay where they are.
- **Controls**: volume and brightness sliders, mute, and your audio output and input devices,
  plus a volume for each app, microphone on/off, Keep awake, dark mode,
  lock, screen off, screenshot and show desktop. Copy text reads the text in anything on your screen, Pick colour copies
  a pixel's colour, Mirror shows your camera, and Layouts keeps your windows as they are and puts them back later.
  The volume and brightness keys show a small slider in the closed notch.
- **Network**: turn Wi-Fi and Bluetooth on or off, join a Wi-Fi network (type the password right
  in the notch) or connect headphones and speakers. Devices that tell Windows how full their battery is show it.
- **Clipboard**: the last 20 things you copied: text, files or pictures. Click one to copy it again, pin what should
  stay, or search. Windows+V opens it, and Enter then puts the chosen one where you were typing.
- **To-do**: type a task and press Enter; add a time if it has one, like "call mum tomorrow 5pm". It then pops up in
  the notch at that time, with Done and Later (ten minutes). "gym every monday 6pm" comes again each week. Click a task to tick it off.
- **Notifications**: what's waiting, an app's together. Click one to open it, take it away with its cross, or clear them all.
  A red dot on the tab says that something new came. A new one also shows for a few seconds in the closed notch: point at it to
  read all of it and open it.
- **System**: CPU, RAM, GPU and disk usage, for each of your drives and partitions; and screen time, if you turn it on: how long each app is open while you're there. Screen time is still in testing, so its numbers may be off.
- **Timer**: click the minutes to start it, or set hours, minutes and seconds: scroll each one, or click it and type
  (two digits go on to the next). The closed notch counts down beside
  the clock or the song, and says when time's up, with a sound.
- **Codex, GitHub Copilot and Google Antigravity**: how much of their limits you've used, once you turn them on in
  Settings > AI. Each on a tab of its own, or all on one with Claude. A button there sets each of them up.
- **Claude**: your Claude plan, and how much of your session (5-hour) and weekly limits you've
  used, and when each resets. A white tick on each ring shows how much of the window has passed,
  and the line under it says whether you're on pace, how full it'll be at reset if you're running
  ahead, or when you'd run out at this rate. Shows when Claude Code is signed in with a Claude
  account (Pro or Max) on this PC. At 90% the closed notch shows a short warning, once per limit.
  While the Claude app is the active window, the closed notch (and the thin bar over a maximised
  Claude) shows both limits instead of the clock. The same goes for Codex, Copilot (its app or VS Code) and
  Antigravity while they have a tab: with several open, it's the one you're in. Settings > On the notch
  has a switch for each.
- **Notifications** pop up in the notch: click one to open it, answer in its box, or press one of its
  buttons. Point at it to read all of it, or close it with its cross.
- **Pin** (top right of the open notch): keeps it open.

**Settings** (the gear in the top bar; without the bar, the one beside the pin, or the tray icon's menu):

- **General**: launch at startup; Start before other apps, which starts it ahead of the usual
  startup apps; Redesigned desktop (on until you turn it off), which swaps Windows' taskbar, Start and search for
  OpenNotch's own (see below); Always show, which keeps the notch full size even over
  full-screen and maximised apps; Full size with music, which
  keeps the notch full size over maximised apps while music plays (turn it off to let it shrink
  to the thin bar there too); Synced lyrics (off until you
  turn it on); and Position, which puts the notch on the top, bottom, left or
  right edge of the screen (also in the tray icon's menu). On the left and right the closed
  notch is a tall pill, and the open one has its tabs in a column beside a tall page. On the bottom edge,
  with the dock on, notch and dock are one piece: your apps on the left, the notch on the right.
- **Appearance**: Look (New, or Classic for the original interface); Material (Black or Acrylic, with a slider for how
  much shows through); Windows' own transparency effects; Shape (a notch joined to the screen's edge, or a floating pill); Music colours, which puts
  everything in the cover's colours; and Soft shadows.
- **Pop-ups**: which of them you want: notifications (as one quiet line in the notch, or large at once), volume, new song,
  brightness, Caps Lock, charger and battery, sound devices, downloads and AI limits.
- **On the notch** and **Controls**: a switch for each thing on the closed notch, for the calendar and facts on Home, and
  for each button on the Controls page.
- **Opening** and **Music** (together as Motion in Classic): Lyrics timing for each player and for single songs,
  animation speed, how long the pointer rests on the notch before it opens (0.15 to
  1.5 seconds), and whether it opens on hover, click or both.
- **Pages**: turn pages on or off and drag them into your own order.
- **Extras**: the weather on Home and your city (click it for the next hours and days), currency rates in search, and screen time (in testing). All off until you turn them on.
- **Shortcuts**: Windows+Alt+Space opens the notch (arrow keys, Enter, Esc), +T adds a task, +C copies text from the
  screen, +P picks a colour, +M switches the microphone; Windows+V opens the Clipboard page. Switch off any you don't want.
- **Top bar** and **Dock and Start** (with Redesigned desktop on): switch the bar, the dock, or Start and search off by
  themselves; hide either until the pointer comes to its
  edge; how tall and long the dock is; whether it has a Start button; how Start is laid out, whether it's tidied, and its row of new and often used apps; whether a middle click in it closes an app; and what the top bar holds. The app in front, Start, search, tray
  icons, notifications, keyboard language, battery, date and time, and the power menu.
- **Windows** (with Redesigned desktop on): the layout bar that comes out when you drag a window to the top of the
  screen, in place of Windows' own; the gap between windows; and layouts of your own.
- **What's new**: what this version brought and fixed, in a few plain words.

**Redesigned desktop**: two black pieces in the top corners are the bar, and your taskbar's apps
stand in a dock at the bottom. Point at an icon for its name or live pictures of its windows,
and rest on a picture to see the whole window where it is; right-click an icon for the app's tasks and
recent files, and to pin it to the dock or unpin it; Ctrl+click goes through its windows, Shift+click opens another, and a middle click closes it. The Windows key opens Start in the middle of the screen: your pins and all
your apps, as Icons, a List, Groups (games, chat, work…) or Two sides; click the layout's name for the next one. Manuals,
websites and uninstallers are left out, and apps that belong together are in a folder. Under your pins are apps you've just installed, and those you use most. Type
to find apps, Windows settings and files, those left out too. Under the best match, and in any app's right-click menu, is what else can be
done with it: its own tasks, run as administrator, open file location, pin, uninstall. Windows+S opens
the search alone. Every other Windows shortcut works as before, but for those in Settings > Shortcuts. Turn it off or quit and everything is
Windows' own again.

**Full-screen apps** (games, videos, F11): the notch hides completely and, with Game mode on (Settings >
General), OpenNotch pauses until you leave full screen or call it: with the Windows key, a shortcut, or the
volume keys over a video. **Maximised apps**: it shrinks to a thin bar that opens like the notch does (while music plays it stays full size, unless you turn off Full size with music).

## Privacy

- Everything stays on your PC and nothing is collected. The internet is used for four
  things only, all explained below: synced lyrics, AI limits (Claude, Codex, Copilot, Antigravity), weather and currency rates, and updates.
- Synced lyrics, only if you turn them on: when a song starts, the title, artist, album and length of
  the song playing go to LRCLIB (lrclib.net) to find its lyrics (up to four times more, without the
  album, under a plainer name and as a search, if it isn't found or has no word timing). They're kept only while the song plays and never saved. If you
  change one song's timing, that is saved under a code, not its title.
- The Claude page: it uses Claude Code's sign-in (`%USERPROFILE%\.claude\.credentials.json`) to ask
  Anthropic for your usage, the same way Claude Code does, every few minutes. When that sign-in
  expires it renews it and saves the new one back to that file, so Claude Code stays signed in.
  Without Claude Code, the page is hidden and nothing is sent.
- Codex and GitHub Copilot (off until you turn them on in Settings > AI): the sign-in each keeps on this PC is used to ask
  its own service (chatgpt.com, api.github.com) for your limits every few minutes, and for nothing else. It isn't changed,
  copied or sent anywhere else. For Copilot, OpenNotch asks through GitHub's gh tool if that's what you signed in with.
- Set up and Sign in for these (only when you click them): Windows' own installer, winget, gets the tool from its maker
  (Claude Code, Codex, GitHub's gh, Google's agy) and checks it, and the maker's terms apply. That tool then opens the maker's
  page in your browser. OpenNotch never sees your password. The tool stays on this PC until you remove it in Windows'
  Settings > Apps > Installed apps.
- Google Antigravity (off until you turn it on there): OpenNotch runs Google's own agy tool a few times an hour and
  reads what it says about your limits. It never sees that sign-in.
- Weather (off until you turn it on): open-meteo.com is asked for the city you typed, and then every 30 minutes for the
  weather at its rough position. Currency rates (off until you turn them on): frankfurter.dev is asked for the day's rates
  when you convert money in search; it isn't told what you convert.
- Tasks, pinned copies, window layouts and screen time (the last 14 days) are kept on this PC only, beside
  settings.ini and encrypted for your Windows account.
  Text on the screen is read by Windows itself, and the camera's pictures are never saved.
- Updates: each time it starts, OpenNotch asks GitHub which version is the latest. That's one small file; nothing
  about you or your PC goes with it, and nothing is downloaded or installed until you click Update and restart. Switch it off in
  Settings > About, and it's only asked when you click Check for updates. Setup asks as it opens and downloads the
  latest version if it isn't that itself, or an earlier one if you pick one.
- Notifications are read from Windows' own list and records to show them in the notch, on their tab and behind the
  top bar's bell, and never saved or sent. Turn off Notifications (Settings > Pop-ups) and take the bell out and the
  tab off (Settings > Pages), and
  nothing is read.
- With Acrylic, Windows itself blurs what's right behind OpenNotch. OpenNotch gets no picture of it,
  only the place where Windows shows it.
- Setup looks for old copies of OpenNotch in Downloads, Desktop and Documents, and only on your PC. Nothing is
  removed unless you choose Delete, and then it goes to the Recycle Bin.
- Your settings, your city and the last page you were on are in `%APPDATA%\OpenNotch\settings.ini`. Beside the
  files above, that's all it saves. "Launch at startup" adds one entry to Windows' startup apps, removed when
  you turn it off; "Start before other apps" uses a scheduled task instead, removed the same way.
- With Redesigned desktop on, OpenNotch notes the tray icons apps show (picture, name) to list them
  in the top bar, and passes everything on to Windows unchanged. It watches for the Windows key to
  open Start, and looks up files and settings in Windows' own indexes on your PC. An app's recent
  files, for its menu in the dock, are the ones Windows notes itself. Which apps you use most, for Start,
  is what Windows counts for its own. Saved are the apps you pin; and, for that row, which apps there are
  and how long each was used, as numbers without names, encrypted like the rest. Switch off New and often
  used (Settings > Dock and Start), and it isn't looked at.
- Clipboard history stays in memory and is gone when OpenNotch closes, except what you pin. It skips anything an app
  marks private, as password managers do. Turn off the Clipboard page in Settings > Pages and
  nothing is read.
- The moving waveform measures the sound your PC is playing (how much bass, middle and treble)
  as it plays, and Synced lyrics (when on) how loud Apple Music is. No sound is kept, saved or
  sent, and the microphone isn't used.
- Wi-Fi passwords you type go to Windows, which stores them as the Wi-Fi menu does. The app
  doesn't keep them.

## What's new

See [CHANGELOG.md](CHANGELOG.md).
