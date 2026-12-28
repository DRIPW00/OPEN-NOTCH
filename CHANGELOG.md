# Changelog

## Next

### New
- **Liquid**, a new material (Settings > Appearance > Material). Panels are a thick piece of clear glass: what's behind bends at the rim, the middle is frosted so text stays readable, and the edge catches the light, which follows the pointer. With Album art colours on, the cover's colours drift slowly through the glass while a song plays.
  - It's drawn by the graphics card with shaders of our own, and only while something of it shows. For that Windows hands OpenNotch a live picture of what lies behind and around each panel. It stays on the graphics card and is never saved or sent.
  - It takes some 60 MB more memory than Acrylic, and gives it back while a game or a film is full screen. Without a suitable graphics card, or while battery saver is on, Acrylic is used.
- **Graphite**, a calm dark surface with a fine grain. Nothing shines through it, so it costs no more than Black.
- **Glass can be set in detail**: Clear, Frosted or Dense in one click, or Transparency, Blur, Saturation and Grain one by one, and Refraction and Edge light for Liquid. As it comes, Acrylic looks as before.
- **Corners** can be Continuous: they bend gently at first instead of going from straight to round at once. That's how they come; Round gives you the old ones.
- **Follow Windows animation effects**: with animation effects off in Windows, OpenNotch changes without motion. Can be switched off.

### Changed
- Text moves smoothly with whatever it's on. It used to jump from one row of pixels to the next.
- Large and very small text use the cuts of Windows' font that are made for those sizes.
- Panels have a second, close shadow, which sets them off more clearly.
- Colours turn into one another without going dull half way.
- **Much lower processor use whenever something moves.** Compared with R2.2, with the same material: moving over Settings takes 90 % less, scrolling 65 %, dragging the window 60 %, and the notch, the top bar, the dock and opening Settings 35 to 45 %. The Music page with a song playing takes 80 % less.
  - Only what differs from the frame before is drawn and handed to Windows: a row that lights up costs that row, no longer the whole window.
  - What draws the windows no longer wakes a thread on every processor for each small shape.
  - Backgrounds and shadows that stay as they are aren't worked out again. A slider or a window that's dragged follows once per refresh of the screen, however often the mouse reports.
  - Picking text or a colour off the screen fades in twice as fast per frame, and takes 24 MB less while it's open.
- The two colours taken from a cover are picked by how different they look to the eye.

### Fixed
- The colours behind the top bar and the dock over a maximised window could show stripes.

## R2.2

### New
- **Settings has a new layout.** 12 pages instead of 16, in groups, with each setting in one place: everything about music is under Music, for example. Type anywhere in the window to search. Settings that depend on another one are indented below it and fold away when it's off. Appearance, Top bar and Dock have a preview that follows each change. All settings are kept.
  - "What's new" is now "Release notes", under About.
  - One switch covers the usage limits of all AI services in the closed notch.
- **The clipboard is a set of rings.** Each kind of thing you copied has one: Pinned, Text, Images (with colours), Links and files. Left and right, or the wheel, spin the ring you're in; up and down change the ring. The one you're in opens up and shows the entry itself: a text, an image in its own shape, a colour, a link's site, a file with its type. The others stay slim, and each remembers where you left it.
  - A long text shows more of itself when you stay on it for a moment.
  - Every entry says which app it's from and when it was copied. Like the history itself, that's in memory only, except for what you pin.
  - A click brings an entry to the middle, another one copies it (after Windows + V it's pasted). Delete removes it, Ctrl + P pins it, and typing searches all rings.
- **The layout bar fills the rest of the screen too.** Drop a window on a part of a layout, or at a side or corner of the screen, and your other open windows are offered for what's left, as live pictures in the free area. Click one, or use the arrow keys and Enter, and it goes there; then the next free area is up. Esc or a click beside them ends it. Settings > Window management > Suggest windows for free areas switches it off.
- **Windows + Tab shows all your windows at once** (OpenNotch desktop), live, with your desktops beside them. It has two layouts, in Settings > Window management:
  - **Panorama** (from the start): your windows in rows on a wall that curves around you. Up to twelve are all in sight; with more the wall turns, and goes round without an end.
  - **Spread**: each window glides from where it is to a place of its own, and back again when you're done. The notch grows into the strip with your desktops.
  - Type to find a window. The arrow keys, Tab and Enter work, a click goes to a window, the cross, a middle click or Delete closes it, Esc goes back.
  - The strip has a small live picture of each desktop: click one to go there, the plus makes a new one, and Xbox mode is there if Windows shows it in its own. In Spread, drag a window onto a desktop, or onto the plus, to move it there.
  - It also comes up in place of Windows' own over apps that run as administrator, and when you open that by touchpad. Settings > Window management > Windows + Tab gives you Windows' own again.
- **Alt + Tab is a wall of your windows** (OpenNotch desktop). Hold Alt and press Tab: your windows stand on a wall that curves around you, as live pictures, with the chosen one in the middle and its name below. Tab goes on, round and round without an end, Shift + Tab goes back, and so do the arrow keys, the wheel and the two buttons; let go of Alt to switch, press Esc to stay. Delete closes the window in the middle and the others move up; if it asks something first, let go of Alt to answer it. A click on a window goes straight there. What's behind the wall is frosted. A quick Alt + Tab only switches, without showing the wall. It also opens over Task Manager and other apps that run as administrator. In games Windows' own opens, and if you switch it off in Settings > Window management > Alt + Tab.

### Changed
- Windows in a layout sit edge to edge. The setting for a gap between them is gone.

### Fixed
- **Acrylic showed bands** where a soft change of colour lies behind it. It has a fine grain now, and is smooth.
- **Settings shone through its own glass.** With Acrylic, switches and other bright parts had a faint shimmer around them.
- **A top bar that hides stayed away on the empty desktop**, where the dock comes out. It comes out there too now, and goes again when you open a window.
- **The notch, the top bar and the dock were gone over some maximised apps**, such as ChatGPT, when the bar and the dock hide by themselves. Apps that draw their own title bar were taken for a full-screen game or video, so everything paused.

## R2.1

### New
- **Start is tidy, and has layouts** (Redesigned desktop). It listed everything Windows has shortcuts for, manuals and uninstallers among your apps. Now:
  - Only apps are shown. Manuals, websites, uninstallers and helper tools are left out, and still found by typing.
  - Apps that belong together are in a folder, and so are Windows' own tools.
  - Four layouts: **Icons**, **List** (by letter), **Groups** (Games, Chat, Music and video, Pictures, Internet, Work, Coding, Tools, Windows) and **Two sides** (all apps on the left, your pins on the right). Click the layout's name in Start, or pick one in Settings > Dock and Start. Tidy Start there switches the tidying off.
  - **New and often used**: a row under your pins with apps you've just installed, marked New until you open them (a week at most), and those you use most. It goes by Windows' own count on your PC, and what's long ago counts less every week. It has its switch there too.
- **What's new** in Settings: what this version brought and fixed, in a few plain words.
- **Limits in place of the clock for every AI service** (new look): Codex, Copilot and Antigravity too, while their app is in front. With several open it's the one you're in. Each has its switch under Settings > On the notch, there while the service has a tab.
- **OpenNotch tells you when there's a new version**: a dot on the gear, and a line in Settings > About. It looks each time it starts, and never installs anything by itself. Settings > About > Look for updates switches it off.
- **Dock and notch in one piece** (new look, with the notch on the bottom edge and the dock on). The notch is the dock's right end: your apps on the left, the clock or the song on the right, one shape in the middle of the screen. The open card, a new song and a notification you point at come up out of that end, and the apps stay where they are. A dock that hides takes the notch with it.
- **A new layout for the left and right edges** (new look). The tabs are a column beside the screen's edge that stays where it is, and every page is as wide as the next, with everything on it upright: a large cover on Music, the clock over the week on Home, all of Controls' buttons, your drives and screen time on System. The closed notch shows the time under the cover, where the song's title ran down sideways.
- **A layout bar of its own** (with Redesigned desktop on). Drag a window to the top of the screen: OpenNotch's bar comes out in place of Windows', and shows where the window will go. Twelve layouts, up to three of **your own** (Settings > Windows: click a part to split it, drag the lines), and the windows you've kept under Layouts. A **gap** between windows, if you like. The sides, the corners and the very top work as before, with the same gap, and a window you take away again gets its old size back. Settings > Windows > Layout bar gives you Windows' own again.
- **Reminders that come again**: type "gym every monday 6pm", "bins every other tuesday", "rent every 1st" or "pills daily 9am" on the To-do page. Tick it, and it's there for the next time.
- **More weather** (new look): a click on Home's weather shows the next six hours, and the nine days after today with their lowest and highest on one scale, coloured by how warm it is. It comes with the weather that's asked for anyway; Settings > Extras > Forecast switches it off.
- **Your own dock size** (Settings > Dock and Start): Height and Length. The icons share the room there is, so they get larger in a taller dock and smaller when there are many. Maximised windows end where the dock begins.

### Changed
- **Redesigned desktop is on** from the start, and comes on once with this update if you had it off. Settings > General switches it off, and then it stays off.
- A click on a tab further off goes straight there; the pages between no longer flash by (new look).
- On the bottom edge a page stays above the tabs while the card opens, where it ran over them for a moment.
- **Screen time is marked as in testing**, and stays off until you turn it on (Settings > Extras). How it counts has changed:
  - A day goes from 4 in the morning to 4, so an evening that ends after midnight belongs to that evening, and a night you stay up through isn't cut in two. It started at nothing at midnight.
  - Reading or thinking counts: each move of the mouse or key counts for five minutes. Pauses of more than two were left out altogether.
  - The time OpenNotch wasn't running while the PC was on is shown as "Not counted", where the day just looked shorter.
  - Time with the screen off doesn't count.
- **The card opens and closes smoothly on the dock.** It comes up from behind the dock's edge and goes back there in one move, where it used to shrink into the closed notch. When a song comes or goes just then, the colours change once the card is still: both at once made it stutter, on every edge.
- On the left and right edges the To-do page shows when a task is due, below its name, and a message such as "Headphones connected" slides out as a line that can be read.
- **Setup installs the newest version**, also from an old setup file: it asks GitHub as it opens. Without internet it installs its own, and says so.

### Fixed
- **A click on a notification could open another one of the same app** when two with similar words were there. The words are compared as a whole now, and for apps that can only be opened, the window that's about that person comes to the front.
- **Text that was cut off or ran into something on the left and right edges** (new look): long app names in screen time, names of layouts and Bluetooth devices, copied texts and the box to drop files in. What the camera and microphone signs say opens beside them, where it pointed at the pin.
- An app's window without a title is under its icon in the dock now, by the app's name: a click brings it to the front, and it's in screen time and layouts. A click started the app a second time.
- **Dropdowns, notifications and Settings flickered with Acrylic.** For a moment as they opened, a window that was covered, or nothing at all, showed through them. What's behind is now only looked at again when it has changed, and the new picture is there before the old one goes.
- **The notch on a side edge flickered as you went from tab to tab**, Home most of all: for a moment a page was drawn in another layout, or faded out.
- On the bottom edge the notch stood above where the taskbar would be when it came out over a full-screen video. It comes out of the screen's edge now, on the sides too.
- **Settings showed the wrong window behind it** (WhatsApp, say) as it opened from behind other maximised windows.
- **No dock with Windows' "Automatically hide the taskbar" on.** The dock takes its place now and hides itself instead; Windows' own setting is put back when the dock or OpenNotch goes.
- An old setup file called it "Update" when it would have brought an older version back. It says "Go back to" then.
- If a new version can't start after an update, the one before comes back and says so in Settings > About. Until now OpenNotch was just gone.
- If setup can't install, the OpenNotch that was running runs again.
- Setup no longer leaves an old copy of itself (3 MB) behind.
- The top bar called some apps by their maker's own name for them ("WhatsApp.Root"). It uses the name Windows shows.
- **The colour beside a maximised window** is one colour now if the window's edge has several: the one there's most of. Shades of one colour still run along it, and something that covers part of the edge doesn't change it.
- Windows' volume pop-up beside the notch's slider on Windows 11 before 22H2.
- A double click on a tray icon reaches apps that only Windows knows how to click, and that open by double click only.
- The Music page said "Chrome 2" without a "Chrome" beside it if the first one couldn't be read.
- A cover that can't be read isn't tried again and again.
- **Some apps had no icon in the dock, and a left click on them opened Windows' right-click menu** (Riot Client, for one). OpenNotch asks Windows itself now which app a window belongs to, where it went by names before, so any app on the taskbar has its icon and can be clicked. A left click never opens a menu any more.

## R2.0

### New
- **Game mode** (Settings > General, on until you switch it off). While a game or video is full screen, OpenNotch pauses: nothing is drawn, and nothing is looked up, listened to or checked in the background. Your timer and screen time go on, and notifications wait in the list. It wakes when you call it (the Windows key, your shortcuts, the volume keys over a video) and pauses again after. In games there's still no keyboard hook: Windows + Alt + Space comes from Windows itself. With Redesigned desktop on, the Windows key opens OpenNotch's Start in games too.
- **The cover's colours everywhere** (new look; Settings > Appearance > Music colours). While a song with a cover is loaded, the notch, top bar, dock, Start, menus and Settings take on its two main colours. They fade from song to song, and back to normal without music.
- **Everything can be switched off by itself** (new look). Settings has three new tabs: **Pop-ups** (notifications, volume, new song, brightness, Caps Lock, charger and battery, sound devices, downloads, AI limits), **On the notch** (waveform, camera and microphone dots, timer, Claude's limits, calendar, facts) and **Controls** (each of its twelve buttons). The **top bar**, the **dock**, and **Start and search** each have a switch of their own too: without the dock Windows' taskbar is back, and without Start the Windows key opens Windows' own.
- **Transparency** for Acrylic (Settings > Appearance): a slider from solid to almost clear.
- **Windows' transparency effects** can be switched in Settings > Appearance: for Windows' own Start, taskbar and menus. Acrylic works with or without them.
- **Soft shadows** under the open notch, menus, Start and Settings.
- **A tab for your notifications** (new look): what's waiting, an app's together, to open or take away one by one or all at once. A red dot on it says that something new came. It works without the redesigned desktop's bell too; Settings > Pages switches it off.
- **AI tools are set up with one click** (new look). No terminal any more: on their page and in Settings > AI, Claude, Codex, Copilot and Antigravity each have a button. OpenNotch has Windows install the maker's own tool if it's missing and opens the maker's page in your browser, where you sign in; the rest goes by itself. GitHub's code is shown in the notch and copied for you.
- **All your drives** on the System page (new look): each other disk, partition and USB drive with its name, how full it is and what's free. They're there by themselves if you have more than one; Settings > Extras > All drives switches them off.
- **A Start button in the dock**, left of the apps (Settings > Dock and Start, off until you switch it on).

### Changed
- **Notifications no longer sit at the bottom of the open notch.** A new one shows for a few seconds in the closed notch; point at it to read and open it before it goes. While the notch is open it goes to its own tab. Only a call or a reminder still shows on every tab, as it can't wait.
- **Windows 11 only.** OpenNotch isn't made for Windows 10 any more. Setup says so there and installs nothing; a copy that's installed can still be removed as before.
- **Acrylic is made by Windows itself now**, and takes a fraction of what it did: about 10 MB in memory for all of OpenNotch where it was 40, and a quarter of the processor time. What's behind moves in it as it moves there, and the open notch's lower corners are clean. Where Windows can't make it, it's black.
- **Screen time counts every open app**, not only the one in front: whatever has a window, also a minimised one. Apps that only sit in the tray don't count. The day's total is the time you were at the PC, not all of them added up.
- **Screen time counts only while you're there.** Time ends the moment you lock the PC or it goes to sleep. After two minutes without the mouse or keyboard you count as away, and those two minutes come off again; films, music and calls still count while they play. A day ends at midnight, also in the middle of something.
- **The cover's colours blend without stripes**, and without the dull grey there was between two strong ones.
- **Notifications are quiet.** One comes up as a single line inside the notch, no larger than it is anyway: the app, who it's from, and as much of the message as fits. Rest the pointer on it for all of it, its buttons and the box to answer in. Calls still show their buttons at once. Settings > Pop-ups > How they come has the large ones back (Pop out).
- **Timer**: a wheel each for hours, minutes and seconds. Scroll one, or click it and type; two digits go on to the next. Up to 23:59:59.
- **Less than half the work with a song playing**, and a quarter less at rest. On the closed notch only the waveform is drawn while nothing else changes, and its bars are more exact than before; an open page that shows nothing of the song isn't drawn again and again; and a look that finds nothing new draws nothing.
- The waveform moves evenly: every frame is as long as the next.

### Removed
- **Liquid glass and Mica.** Materials are Black and Acrylic; if you had one of those, it's Acrylic now.
- **The accents Windows and Pages.** Colours come from the music; switch Music colours off for the pages' own.

### Fixed
- **Antigravity, Codex and Copilot still said they weren't signed in** long after you had signed in: they were only asked again after up to half an hour. It's noticed within 10 seconds now while their page is open. A tool that was installed while OpenNotch was running is found too.
- **The AI page said "Loading…" for a quarter of an hour** if a service had been asked too often just before. It says so now, and that it tries again by itself.
- **A click on a notification you'd read for a while went nowhere.** Discord and many other apps only hear of a click for the first 6 seconds. Now they do for as long as the pointer rests on the notification (up to a minute), so it leads to the right chat or server. If the app can't be told any more, it's opened at least, also when it has taken its notification back. Older WhatsApp notifications in the bell's list now tell WhatsApp which chat to open.
- **Windows' volume pop-up still came up for the buttons on earphones and speakers** (Windows 11 22H2 and newer). Only the notch's slider shows now, as with the volume keys; the same goes for the brightness. Windows' own pop-up for anything the notch doesn't show, like airplane mode, still appears.
- **Settings opened or closed at once, without its animation.** With Acrylic its dark background was gone as soon as it began to close. If it was open behind another window, it jumped to the front; now it opens like any other time. And opened again while it's still closing, it turns round instead of starting over. So does Start, also when it becomes a search on the way.
- **A top bar that hides** went again after a moment with the pointer still on it, unless that was on a button, and never came out in the top right corner over a maximised window. It opens and closes as the notch does now: it comes out all along the top edge once the pointer has rested there for the Hover delay, stays while the pointer is anywhere on it, and goes half a second after. Until it's out, the window under it keeps its buttons, up to the edge. The same goes for a dock that hides.
- In the top bar, the outermost corner belongs to the button there: a pointer thrown into it can click.
- **Right-clicking tray icons.** With some apps nothing happened, other ones each time OpenNotch started: they announced their icon just as it wasn't listening. They're asked at a quiet moment now, and again if one was missed. Claude's and Discord's menus often didn't open either: OpenNotch took back the right to come to the front it had just given them. Menus that opened at the bottom of the screen (Windows Security) open under the pointer, and with NVIDIA's open Windows' box of hidden icons no longer shows.
- **Settings > Pages**: a click anywhere on a page's row switches it on or off. Only the small switch did, and a click on the name did nothing.
- **Tasks, pinned copies, layouts, screen time and settings can't be lost to a file that's busy.** If another program held one just as OpenNotch started, it counted as empty and was written over. OpenNotch waits a moment now, and what it still can't read is kept beside it as a .bak file.
- **Notifications go by their own switch.** With Volume off none showed at all, neither the notch's nor Windows'.
- **Times in tasks**: "at 5:30" is the next half past five, as "at 5" always was, and "tonight at 8:30" is in the evening. "Tomorrow morning at 7", "day after tomorrow", "12/03 9am" (in the order Windows writes dates) and a year ("12 march 2028") are understood. "March 5 miles" and "gym every monday" no longer get a wrong time; repeating reminders don't exist yet.
- **The time in Vancouver, Calgary and Winnipeg** was an hour behind since they stopped changing their clocks in autumn 2026.
- When an AI limit starts over was an hour off if the clocks change before that, and its warning could come again for the same limit.
- Giving a file in Downloads another name no longer says "Downloaded".
- "cal" in Start's search is a small calorie: 1 cal is 4.184 J. "kcal" and "calories" are as before.
- **Some tray icons needed a second click.** For apps that only Windows knows how to click, Windows' own box of hidden icons came up at the bottom of the screen and slid away again, and a click while it was still there only closed it. It's used out of sight now, a double click arrives as two clicks, and the keyboard goes back to where it was if the app opens nothing.
- Between the top bar and an open menu the pointer reached the window below, and lit up or clicked its title bar.
- **Hiding AI usage under Settings > Pages** left Claude's limits on the closed notch, and it went on asking for them. The AI tab asked you to sign in to tools you had switched off.
- **NVIDIA's overlay** took parts of OpenNotch for games that start, over and over, while Acrylic was on. Acrylic no longer brings a graphics driver along, so there's nothing for it to find.
- Windows' screenshot tool (Windows+Shift+S) always lies over the notch, bar and dock, whichever version Windows has.
- **Switching the look flickered**: the notch, bar, dock and Settings went half see-through, each at a time of its own, until the new material was there. What you had now stays until the new one is ready everywhere, and dissolves into it.
- With Acrylic the top bar's pieces were near black beside a grey notch and dock. All are of the same now.
- The marker under the dock's active app could stay in a colour between two accents.
- **Acrylic** had a light line along their curves over bright wallpapers and windows.

## R1.08

### New
- **A fraction of the memory.** With Black it takes about 10 MB after a while of use, where it was 47; with Acrylic or Liquid glass about 35 instead of 109, and that goes once the glass is off. What's needed is loaded as it's needed and let go of after: the drawing itself while nothing moves, the app list and its icons once Start has closed, the counters when you leave the System page, a song's lyrics with the song. What Windows would keep in memory for good runs beside OpenNotch for a moment instead, so you may see it more than once in Task Manager.
- **Setup.** `OpenNotch-Setup.exe` drops from the top of the screen as a notch, installs OpenNotch for you alone (no administrator rights), and shrinks into it. It puts OpenNotch in Start and on Windows' list of installed apps, where it can be removed again; your settings are kept if you like.
- **It clears up after older versions.** Until now you downloaded the whole project to get the exe in it. Setup asks whether you've used OpenNotch before; if so it looks in Downloads, Desktop and Documents, shows you every old copy it finds, and puts them in the Recycle Bin if you say so, with shortcuts to them. Your settings, and starting with Windows, carry over. Only versions published here are recognised, by their fingerprint. A folder with anything of yours in it stays, only the old exe goes, and a git clone isn't touched at all.
- **Go back to any earlier version.** Setup has every version since 1.00: step through them and choose Go back. Setup stays installed beside OpenNotch, so Modify in Windows' list of apps opens it again. Each one is downloaded from GitHub and checked before it's used. An earlier version doesn't keep settings it doesn't know.
- **Updates, when you want them** (Settings > About). Click Check for updates; if there's a newer version, one more click downloads it, checks that it's the one that was published, and restarts OpenNotch as that version. Nothing is looked up unless you click.
- **Notifications pop up in the notch** instead of in Windows' corner (new look; Settings > General > Replace Windows pop-ups). The notch grows to hold one: who it's from with their picture, what it says, its buttons, and a box to answer in right there. Point at it to read all of a long message; it stays as long as you do. Calls stay until they're answered, downloads show how far they are, and one that comes while the card is open is a box on it. Windows still decides what pops up, so its do not disturb and each app's own switch work as before, and a click does what a click on Windows' would. In full screen they come out over a film and wait behind the bell over a game. They're only read, never saved or sent.
- **To-do**, a new page (new look): type a task, with its time if it has one ("call mum tomorrow 5pm"), and tick it off. At its time it pops up in the notch and stays until you press Done, or Later for ten more minutes. Home shows what's next.
- **Answers in search** (Redesigned desktop): sums and percentages (18% of 240), units (5 miles in km), the time elsewhere (3pm London in Tokyo) and days until a date. Enter copies the answer. Currency too, once you turn on Currency rates in Settings > Extras.
- **A better Clipboard page** (new look): pin what should stay, search, and copied pictures are kept too. **Windows+V** opens it anywhere: arrow keys and Enter put the chosen one where you were typing.
- **Copy text from the screen** and **Pick colour** (new look; Controls): drag a box over any picture, video or window and the text in it is copied, read by Windows on this PC; or copy the colour of a single pixel, seen through a magnifier.
- **Mirror** (new look; Controls): see yourself before a call. The camera is only on while you look.
- **Window layouts** (new look; Controls): keep which windows are open and where, and put them back with one click. Apps that aren't open are started.
- **Shortcut keys** (new look; Settings > Shortcuts, each can be switched off): Windows+Alt with Space opens the notch (arrow keys, Enter and Esc work in it), T adds a task, C copies text from the screen, P picks a colour, M turns the microphone on or off.
- **Weather on Home** (new look; Settings > Extras, off until you turn it on): now, today's highest and lowest, and rain, for the city you type.
- **Screen time** on the System page (new look; off until you turn it on): how long you use each app, today and this week. It stops while you're away, but films and calls count.
- **Batteries** (new look) of Bluetooth devices that tell Windows, on the Network page, with a pop-up at 20% and 10%. Low-energy mice, keyboards and controllers are listed as well.
- **More AI tools' limits** (new look; Settings > AI): Codex with a ChatGPT plan, GitHub Copilot and Google Antigravity (through Google's own agy tool), beside Claude. A tab for each or all on one. They use the sign-in those tools have on this PC, are off until you turn them on, and say so once when a limit is 90% used.
- **The window itself from the dock**: rest on a window's picture and the whole window shows where it is, with the rest darker (Settings > Dock).
- **Pin to the dock** from its own menu and from Start, and unpin. Windows' menu no longer opens for that, and Windows' own taskbar stays as it is.
- **More to do with an app in Start**: under the best match are its own tasks and recent files, run as administrator, open file location, pin and uninstall (which asks for a second click). A right click on any app shows the same.
- **One layout for notch and pill** (new look). A row of tabs that stays where it is, with a name on the page you're on, takes the place of the dots and the arrows at the sides. Everything on a page is in boxes whose corners follow the card's own, so nothing is cut off or squeezed against an edge in either shape. The closed pill has round album art in its round end. Camera and microphone in use show on every page.
- **Materials** (new look; Settings > Appearance): Black as before, **Mica** (your wallpaper, blurred), **Acrylic** (a live, strong blur of what's behind) and **Liquid** glass: lightly blurred, bent and folded over at its edges like a thick piece of glass. For the notch, the bar, the dock, Start, menus and Settings. It works whether Windows' own Transparency effects are on or off, holds bright pages back so the words can be read, and rests while nothing moves behind it.
- **Pill shape** (new look; Settings > Appearance > Shape), in every material, Black too: the notch, the bar's two pieces and the dock float clear of the screen's edge, round all the way. On every edge of the screen, and the pointer still finds them at the very edge.
- **Accent colour** (new look; Settings > Appearance): the album's while music is loaded, as before, the one you picked in **Windows**, or always the page's own.
- **Everything moves like one liquid** (new look). Menus pour out of the button you clicked, hang from the bar by the notch's own curves, let go, and are drunk up again as they close. Start and Settings unfold from a line. The notch, the bar and the dock flow in as OpenNotch starts and back out as it quits. A new song's title comes from below as the last one leaves; so do pop-ups, the app's name in the bar and the clock's digits. The bell rings, the gear turns, the arrow flips, icons give when pressed, and apps that close shrink out of the dock. Lists rise row by row and switches slide.
- **Timer**, a new page: a tap on the minutes starts it, and the closed notch counts down beside the clock or the song until it says time's up, with Windows' alarm sound. Click the time to type your own, to the second (130 is 1:30), or turn the wheel over the minutes or seconds. Pause it, add a minute or stop it.
- **Middle click closes** an app in the dock, or one window in its preview (Settings > Dock). Shift+click opens another. This takes the place of following Windhawk's mods.
- **Notifications** in the top bar (Redesigned desktop): a bell that rings and gets a dot when something new came. It lists what's waiting in Windows' notification centre, one stack per app; click a stack to spread it, one to open just what it's about, or remove one, a stack or all of them. Windows+N opens it. They're only read, never saved or sent. You can take the bell out in Settings > Top bar.
- **Tidier looks** (new look): no more coloured light along the edges, percentages inside their sliders, plain headings instead of capitals, your account picture in Start, and tray names that open their own space.
- **Settings are regrouped** (new look): General, Appearance, Opening, Music, Pages, Top bar, Dock, AI, Extras, Shortcuts and About.

### Fixed
- Setup and OpenNotch only load Windows' own files from Windows' own folder. A harmful one placed beside the setup in Downloads could have been run with it.
- It starts on PCs without Microsoft's C++ runtime too.
- The System page opens without the numbers of your last visit.
- With a window in front that runs as administrator, like Optimize Drives, the Windows key opened Windows' own Start. OpenNotch's opens there now too, for Ctrl+Esc as well, and its search for Windows+Q.
- Some programs crashed as they started while OpenNotch's redesigned desktop was on, OMEN Gaming Hub among them, and scripts couldn't minimise all windows or open Run. They took OpenNotch's hidden taskbar window for the real one; it now has and does all that they look for.
- With the dock hidden automatically, it now comes out over an empty desktop, when everything is closed or minimised, and goes again when a window opens.
- The closed notch could stay as wide as a song's lyrics after the music had paused, until you pointed at it.
- OpenNotch could get stuck as it closed, with the redesigned desktop on, and then wouldn't start again.
- A dock or bar sliding in no longer lifts off the screen's edge for a moment.
- Windows' own notifications no longer show over full-screen apps while Replace Windows pop-ups is on. Windows holds most back there by itself; for one that it lets through, the notch comes out over a film. Over a game nothing does. They all wait behind the bell.
- NVIDIA's overlay, and others made to lie over everything, are no longer covered by the notch, the bar and the dock.
- The words on a Controls button that's switched on can be read all the while it fills.
- A right click on an app in Start no longer pins or unpins it at once.
- Icons in the dock, the tray icons' list, Start and the menus are sharp instead of jagged, on larger display scales too.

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
