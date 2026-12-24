# Changelog

## R1.07

### New
- **A new look.** The notch pours open and everything on a page glides into place one after another. The card is pure black and its edge glows inwards in the album's colours (or the page's own), brighter near the pointer; there's no shadow around it. Changing pages is a short glide and cross-fade, with the page's items following from the side you're heading to. **Prefer the original? Settings > Motion > Look > Classic** brings it back exactly as it was, straight away.
- **Redesigned desktop** (Settings > General, off until you turn it on). OpenNotch's own bar, dock, Start and search, all in the notch's black shape:
  - **The bar** is two pieces in the top corners, as tall as the closed notch, with your wallpaper between them. Over a maximised window the strip between them takes on the colours along that window's edge, gradients too, so the window seems to reach up around the notch; the strip beside the dock does the same.
  - **You choose what's in it** in Settings > Top bar: the app in front, Start, search, tray icons, keyboard language, battery, date and time, and the power menu.
  - **The arrow drops down your tray icons**, live, including those of apps that don't announce theirs. Left, right and double clicks go to the app as usual.
  - **The power menu**: Lock, Sleep, Sign out, Restart and Shut down (the last three ask once more).
  - **The dock** has your taskbar's apps. Icons rise under the pointer, starting apps hop, and over an icon pops up its name or a live picture of each of its windows, to switch to or close. Ctrl+click goes through an app's windows one by one. Right-click for the app's own tasks and recent files, opening another window and closing them all; its last line opens Windows' menu, to pin and unpin.
  - **Windhawk**: if you use it, the dock follows its taskbar mods: Middle click to close (with its keys to end a program), Taskbar height and icon size, and Taskbar Dock Animation. Settings > Dock shows it and can switch it off. Its other mods go on working in Windows itself.
  - **Start** takes shape in the middle of the screen when you press the Windows key: your pinned apps, all the others, and the power buttons. Right-click an app to pin or unpin it. Type to find apps, files, and every Windows setting by any of the names Windows knows it by, in your language.
  - **Windows+S** opens the search on its own.
  - **They can hide**, each by itself (Settings > Top bar, Settings > Dock): they come out when the pointer reaches their edge, and windows get the whole screen.
  - **In full screen** the Windows key, Windows+S and the volume and brightness slider go on being OpenNotch's, over videos and presentations; the bar, the notch and the dock come in with Start. In games everything stays Windows' own, and OpenNotch doesn't listen to the keyboard at all.

  While the notch sits in the bar, everything it shows closed is exactly the bar's height, so nothing hangs over the windows below. A new song shows in the notch itself, without the larger pop-up.

  Windows' own settings aren't changed: turn it off or quit and the taskbar and the Windows key are as they were. If Windows is set to hide the taskbar automatically, the taskbar stays and there's no dock.
- **Settings has a window of its own** (new look). The gear in the top bar opens it, in the middle of the screen; drag it anywhere, and leave it open while you try things. Without the top bar the gear is on the notch's Home page, and the tray icon's menu has Settings too.
- **Start before other apps** (Settings > General): starts OpenNotch at sign-in through Windows' Task Scheduler, which doesn't wait like ordinary startup apps do. No administrator rights needed.
- **Settings > About > Quit OpenNotch.**
- **It reacts to the pointer** (new look): one highlight glides from button to button, the album art, sliders and rings swell, the battery says how long is left, the gear turns, and the seek bar shows the time you'd jump to. The page dots are clickable.
- **New Home** (new look, top and bottom): a large clock whose digits roll, this week with today lit, and the battery.
- **New Music page** (new look, top and bottom): the art and title fly out of the closed notch to their places, the seek bar is a wave in the album art's average colour that moves with the song and lies flat when paused, and play/pause changes shape. Other apps with music are listed right beside the one showing; click one to switch.
- **The waveform follows the real sound** (new look): each bar has its own part of it, bass in the middle and treble at the ends, leaping up and dropping back. The bars run through the album's colours instead of one flat colour. Click it on the Music page to change its style: bars, dots or a line. The sound is only measured as it plays, never recorded.
- **Livelier lyrics** (new look): the white runs through each word with a soft edge, words lift as they're sung, long notes higher, and three dots count down an intro or a long break. The small arrow by the controls opens a taller view, top and bottom. Click a line to jump to it, in players that allow it (Apple Music doesn't).
- **Lyrics on the closed notch** (new look, top and bottom): with Synced lyrics on, the line being sung shows in place of the title.
- **Calendar.** Click the date on Home for the month; the arrows or the wheel step through months. In the new look, point at a day to see how far away it is and its week number. Click a day to keep it marked, and the title to come back to today.
- **Click Home's clock** (new look) for the week and day of the year, the days left in it, or how long the PC has been on.
- **Clipboard page.** The last 20 things you copied, text or files: click one to copy it again, or remove it. Kept in memory only and gone when OpenNotch closes. Anything an app marks private, as password managers do, is never kept. Switch the page off in Settings > Pages and nothing is read, and what it had kept is forgotten.
- **Controls** (new look): a volume slider for each app, microphone on/off, Keep awake (the screen and PC stay on while it's lit), and Windows' dark mode. On the top and bottom edges also Lock, Screen off, Screenshot (saved in Pictures > Screenshots) and Desktop.
- **Wi-Fi signal strength** (new look): the Wi-Fi icon lights one to four parts by how strong the signal is, for each network in the list and for the one you're on.
- **Low battery pop-up** at 20% and 10%, and a pop-up naming the device when sound moves to another one, such as headphones.
- **Settings > Motion > Lyrics timing:** move the lyrics sooner or later by ear, separately for each player. It changes the one that's showing. **This song's lyrics** below it does the same for one song and is remembered.

### Fixed
- **Connecting Bluetooth headphones and speakers.** OpenNotch looked for a device through its Windows sound output, which some only have once they're connected, so for those nothing was ever sent. It now asks the device's own drivers, for music and for calls, gives it longer to answer and asks again halfway. If it still doesn't connect, the list says so instead of just going quiet.
- **Lyrics timing with Apple Music.** Its reported time runs one to two seconds behind its own sound, by a different amount each time, so the lyrics could never line up. OpenNotch now goes by the sound itself: it notices when Apple Music starts and stops, and works out the rest from the reports. Lyrics are within about a third of a second as a song starts, closer as it plays, and right after a pause or a jump. It reads only how loud Apple Music is, only with Synced lyrics on; nothing is recorded.
- Jumping within a song no longer flicks back to the old place for a moment with players that are slow to report the new one.
- **More songs find their lyrics.** If LRCLIB doesn't know a song by its full name, OpenNotch asks with the plain one, without extras such as "(feat. ...)", "- Remastered" or "(Official Video)", then searches. It reads video titles too, and only takes a song whose title and artist (or album) match, at the same length, so a music video gets lyrics timed to the video and a cover or karaoke version doesn't count.
- **Lyrics for the wrong version, or none, in browsers.** When a video's title came before its length, or an ad ran first, OpenNotch asked LRCLIB with the wrong length and never again. It now asks again once the right one is known.
- **Lyrics from the very album you're playing.** LRCLIB answers a title and artist with its oldest file for them, which can be another release, timed differently. OpenNotch now asks for the album too, when the player gives it, and otherwise takes the file closest in length.
- **Word-by-word lyrics for more songs:** if the album's own file has line timing only, OpenNotch looks for one with words and uses it when their timings agree. The lines show in the meantime.
- When LRCLIB is busy, OpenNotch leaves it alone for as long as it asks.
- Lyrics run in players that never report a position, counted from when the song starts.
- Lyrics and the seek bar keep up with videos played faster or slower, in players that report their speed.
- Lyrics could run half a second early in a browser after it reported a time in exact seconds.
- The charger pop-up could be missed when the charger was plugged in just as the minute changed.
- **The Claude page's "Sign in to Claude Code"** now says what's wrong: Claude Code's sign-in has expired, and the Claude app's own is a separate one. A new sign-in is noticed within seconds instead of minutes.
- **Claude Code could lose its sign-in** if OpenNotch had just renewed it and couldn't save it. It's now kept and saved as soon as possible. When both renew at the same moment, the page no longer says the sign-in has expired.
- The Claude page appears when you sign in to Claude Code, without restarting OpenNotch.
- Album covers were decoded again on every update while music was loaded.
- Settings can't be lost any more if the PC crashes or the disk is full while they're saved.
- Music, Wi-Fi and the Wi-Fi and Bluetooth switches come up by themselves if Windows wasn't ready when OpenNotch started, and an adapter plugged in later gets its switch.
- Two Bluetooth devices with the same name are both listed.
- Pressing one button on the notch and letting go over another no longer clicks the other one.

### Under the hood
- The new look animates at the screen's full refresh rate, evenly, and drops to every second refresh only if a PC can't keep up. Pages that aren't moving still cost nothing. With lyrics showing, its Music page uses about 40% more processor time than Classic's while it's open.

## R1.06

### New
- **Synced lyrics.** The Music page shows the line being sung in large type, with the line before and the next one dimmed around it. For songs LRCLIB has word timing for, the words fill in white one by one as they're sung; other songs light up a line at a time. Lines that don't fit wrap onto two rows. Turn it on in Settings > General > Synced lyrics (off by default). Lyrics come from LRCLIB (lrclib.net), a free community library: when a song starts, OpenNotch sends it the song's title, artist and length (once per song, or twice if the player was slow to report the new length). They're kept only while the song plays and never saved. Songs LRCLIB doesn't have just show no lyrics. Timing is exact with players that report their exact position (Spotify, browsers); Apple Music only reports whole seconds, so for the first seconds of a song its lyrics can be slightly off.
- **Settings > General > Full size with music.** While music plays the notch stays full size over maximised apps, as before; turn this off and it shrinks to the thin bar there like it does without music. On by default.
- **Left and right edges catch up with the top:** lyrics show on the Music page (it opens in the wider side card while a song has lyrics), the closed notch shows your Claude limits while the Claude app is in front, the song's title runs down the closed notch while music plays, and files on the shelf show as mini thumbnails under the date.
- **Caps Lock pop-up.** Pressing Caps Lock shows "Caps Lock On" or "Caps Lock Off" in the closed notch for a moment. Like the charger and download pop-ups below, if it happens while the notch is open it shows as soon as the notch closes.
- **Charger pop-up.** Plugging the charger in or pulling it out shows "Charging" or "On battery" with the battery level.
- **Download finished pop-up.** When a download lands in your Downloads folder, the closed notch shows "Downloaded" with the file's name. Half-finished browser downloads (.crdownload, .part and the like) are ignored until they're done.

### Fixed
- Apple Music's song position (and so its seek bar) moves smoothly. Apple Music only reports whole seconds; OpenNotch now keeps its own clock between reports instead of jumping to each one.

### Under the hood
- The keyboard hook (volume keys, Caps Lock) runs on its own thread, so a busy notch never slows typing anywhere, and it's removed completely while a full-screen app such as a game is in front.
- A watchdog notices if the notch's window stops responding for a second or more and reports it to Windows' debug output (nothing is written to disk).
- Each release lists the exe's SHA-256 in its notes, so you can check your download.
- The window code was split into smaller files (no behaviour change).

## R1.05

### New
- **Position: any screen edge.** Settings > General > Position (or Position in the tray icon's menu) puts the notch on the top, bottom, left or right edge, beside a taskbar on that edge rather than over it. Text always stays upright. At the bottom the notch opens upward. On the left and right it's a slim strip down the edge: closed, a tall pill (time over the day, battery, camera/mic; album art and waveform while music plays); open, a column of rings and round buttons for every page (big time and battery on Home; art, title, seek bar and controls on Music; tall volume and brightness sliders you drag up and down on Controls; file thumbnails on Shelf; Wi-Fi and Bluetooth switches on Network; CPU, RAM, GPU and SSD rings on System). Pages slide up and down along the edge. Settings and the Wi-Fi, Bluetooth and device lists open in a wider card. The volume/brightness pop-up and the new-song pop-up are tall too.
- **Claude page.** Shows your Claude plan (Pro, Max 5x…) and how much of your session (5-hour) and weekly limits you've used, as two large rings, with when each resets ("22:10 · in 4 h 25 min"). A white tick on each ring marks how much of the window has passed, and a line underneath says how your use keeps pace: Plenty left, On pace, how full it will be at reset when you're running ahead ("~85% by 22:10"), or when you'd run out at this rate. The top right shows when it last updated. It uses Claude Code's sign-in, renews it by itself when it expires (saving it back so Claude Code stays signed in), and only shows when Claude Code is signed in with a Claude account (not an API key); plans without limits say so instead of showing empty rings. It checks every 3 minutes while the page is open or the Claude app is in front, every 10 minutes otherwise; if Anthropic says it's asking too often, the last numbers stay up and it waits 15 minutes (up to an hour) before asking again.
- **Claude status while Claude is in front.** While the Claude app is the active window, the closed notch shows your session and weekly use (two small orange rings) instead of the clock, and it stays at full size instead of shrinking to the thin bar over a maximised Claude window.
- **Claude limit warning.** When either limit reaches 90%, the closed notch shows an orange bar for 3 seconds, once per limit until it resets.
- **Replace Windows' volume pop-up.** The volume up, down and mute keys now show only the notch's slider: OpenNotch catches them before Windows does, changes the volume itself (Windows' own 2% steps) and Windows' pop-up no longer appears. Settings > General > Replace Windows pop-ups, on by default; while a full-screen app hides the notch, the keys go to Windows as before. (Brightness keys are handled by the laptop itself on most PCs, so Windows still shows its brightness pop-up.)

### Fixed
- Album art could stay a placeholder all song in Apple Music. Apple Music shows a small placeholder cover first and swaps in the real one once it's downloaded; OpenNotch only looked for that swap in the first 30 seconds, and even when it saw the new cover it kept drawing the placeholder it already had. It now notices the real cover whenever it arrives and shows it.

## R1.04

### New
- **New-song pop-up.** When a new song starts playing, the closed notch grows for 3 seconds with the album art, title, artist and time left, then shrinks back. It also shows over the thin bar on maximised windows.
- **Song title on the closed notch.** While music plays, the closed notch shows the title (and the artist when there's room) between the album art and the waveform.
- **Settings > General > Paused music.** Choose how long paused music stays on the closed notch: Never, 10 s, 30 s (default), 1 min or 5 min. After that the clock comes back, and the thin bar can return over maximised windows. The Music page stays, so you can still resume.
- **Time left.** The Music page shows how much of the song is left (-2:30) instead of its total length.

### Fixed
- Album art could stay a placeholder when Apple Music opened with a song loaded and you only pressed play more than 30 seconds later. The cover is now checked again every time playback starts or pauses.
- Live streams no longer show an empty seek bar.
- When several apps play at once and their tabs don't fit, a "+N" pill now shows the rest instead of hiding them.
- A song change in one app no longer makes every other app's album art load again.
- Updating from the old Dynamic Island while it was still running (for example, started with Windows) left two notches on screen, one on top of the other. OpenNotch now closes the old copy when it starts.

### Under the hood
- main.rs split again: now-playing code moved to music.rs, typing (Wi-Fi password, hover delay) to typing.rs; no change in behaviour.

## R1.03: renamed to OpenNotch

### Changed
- **The app is now called OpenNotch.** The exe is `release\OpenNotch.exe`, and the window, tray menu and Settings say OpenNotch. Your settings move over by themselves (copied once from `%APPDATA%\DynamicIsland` to `%APPDATA%\OpenNotch`), and if "Launch at startup" was on it stays on under the new name.

## R1.03

### Fixed
- Album art could stay blank for the first song after opening Apple Music, until you skipped tracks. The notch now reloads the cover when the app signals a change, and for the first 30 seconds of each song it also notices when the app quietly swaps a placeholder for the real cover.

### Under the hood
- More of the code is split into smaller files (window, home); no change in behaviour.

## R1.02

### New
- **Now playing on the closed notch.** While music plays, the closed notch shows the album art on the left and a moving waveform in the album's colour on the right, like the iPhone. Paused music stays on the notch with the waveform resting flat; the clock only comes back once nothing is loaded.
- **Hidden in full screen.** When a game, video or anything else goes full screen, the notch disappears completely and frees its drawing memory, then comes back when you leave full screen. Maximised windows still get the thin bar.

### Changed
- **Music keeps the notch out of the thin bar.** While music is playing or paused, a maximised window no longer shrinks the notch to the bar. It goes back to the bar once no music app is loaded.
- **One waveform everywhere.** The old three-bar equalizer on the Home and Music pages is replaced by the six-bar waveform from the closed notch.
- **Wider shadow.** About twice as wide, and it runs all the way up the curves that meet the top of the screen. Near the top its downward shift eases to nothing, so it follows those curves evenly instead of pooling past their tips.
- **The thin bar** is now only for maximised apps; full screen hides the notch instead. Always show keeps it full size in both cases.

### Fixed
- Desktop AMD processors showed as "Core" on the System page; they now show e.g. "Ryzen 5 5600X".
- The hover delay box could round a delay like 0.855 s to "0.85" and change it when saved.
- Music apps with "_" in their exe name showed a cut-off name on the Music page.
- The camera/mic bubble could show a closed app's name for a new app.

### Under the hood
- The code is split into smaller files (shadow, waveform, pages, settings card); no change in behaviour.

## R1.01

### New
- **Settings in tabs.** Settings (the gear on Home) is now split into General, Motion, Pages and About.
- **Launch at startup** (General): starts with Windows. It shows the real state, including when you turned it off in Task Manager, and keeps working if you move the folder.
- **Always show** (General): the notch stays full size over full-screen and maximised apps instead of shrinking to the thin bar.
- **Animation speed** (Motion), seven speeds: Slow, Normal, Fast, Faster, Gotta go faster, Faster faster fasterrrr, Wally West.
- **Hover delay** (Motion): type how long the pointer rests on the notch before it opens, from 0.15 to 1.5 seconds. The thin bar over full-screen apps uses it too.
- **Open on** (Motion): Hover, Click or Both. With Click or Both, the thin bar can be clicked as well.
- **Opens where you left off.** The notch opens on the page you were on last, even after a restart, or on Home if that page is gone.
- **Pages loop.** Next from the last page slides forward onto Home, and Previous from Home slides back onto the last page. It no longer rewinds through every page.
- **App icon.** The exe and the tray now have their own icon.

### Changed
- **Music sources stay put.** The app you pick on the Music page stays shown until it stops or closes, so another app starting to play no longer takes over. Two sessions from the same app are labelled apart, e.g. "Chrome" and "Chrome 2". Your keyboard's media keys still control the app Windows considers current, which may not be the one shown.
- **Shuffle and Repeat** only appear for apps that support them, so there are no more buttons that do nothing. The workaround that pressed the app's own buttons is gone.
- **The shadow is new:** thin, soft and close to the edge all the way round, including the curves at the top, with no bands or blocks.
- **The thin bar** opens after your hover delay instead of a fixed 0.75 s.
- **The hover delay** now defaults to 0.3 s; R1.00 opened instantly.

### Fixed
- Clicking a second app's tab on the Music page jumped to the Controls page.
- Connecting or disconnecting a Bluetooth audio device could also connect or disconnect another device with a similar name ("JBL Flip" and "JBL Flip 5").
- A 24-hour clock showed AM/PM on Home.
- A page listed twice as hidden in settings.ini couldn't be turned back on.
- Some photos on the file shelf showed as small icons instead of filling their tile.
- Media buttons could control the wrong session when one app had two.
- Wi-Fi could get stuck on "Joining…" if the adapter disappeared mid-join, and every Wi-Fi click was then ignored.
- A failed Wi-Fi join could delete a network you had already saved, along with its password.
- Song changes could show up to 4 seconds late after an app swapped one media session for another.
- The first CPU reading after opening the System page was out of date.

### Under the hood
- No new dependencies. The exe is 0.77 MB, including the icon.
- Removed unused code: debug-only printouts, about 110 lines of tray-icon drawing (it now uses the app icon), and 9 redundant Windows features in Cargo.toml.
- Privacy: still no internet connections. The only new thing written outside the app's settings file is the Windows startup entry, and only while Launch at startup is on.
