# Changelog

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
