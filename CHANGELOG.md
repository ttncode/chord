# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [0.15.0] - 2026-12-31

### Changed

- The panel moves on springs, inspired by [Smooth](https://github.com/fursonek/smooth): the pill rises into place, its width follows what you type, it grows into the search panel, and the highlight glides from row to row. Starting a chord while the panel is still leaving turns it around instead of flashing. Windows' "Animation effects" setting still turns all of it off.
- Animations draw one frame per screen refresh, so they are smoother on fast screens.
- The search panel answers a key about 5 times faster with a full list (54 ms to 9 ms), and 200 labels redraw about 3 times faster (30 ms to 10 ms).
- `chord.exe` is much smaller (6.1 MB to 1.9 MB in a local build).
- Shadows are softer, without a hard band under the panel.

## [0.14.0] - 2026-12-30

### Added

- `/tr` reopens the tab closed last in Chrome, Firefox, Antigravity and Windows Terminal.

### Fixed

- In Windows Terminal, `j` `k` `h` `l` (and `/mj` `/mk` `/mh` `/ml`) scroll the split pane with the focus. After `Alt` + arrow switched panes, they kept scrolling the one under the pointer. A pane picked with `/ms` still scrolls until the focus moves.
- Labels, `/ms` and the scroll chords no longer freeze apps with very long lists, such as Everything with 700,000 files. chord read every row; now it reads only those on screen.
- Every Windows Terminal tab gets a label; the first one lost its label to the window's icon. The arrow beside `+` gets its own.
- Cards and rows cut off by the edge of the window get a label on the part that shows (YouTube Shorts, Google Docs).
- A label that would cover a neighbour's moves beside it instead of going missing (Hacker News' vote arrows).
- On busy pages, buttons no longer lose their label because the page was slow to say what is on top (ChatGPT's search and sidebar buttons).
- Rows in File Explorer's details view get one label, not a second one on the last column.

### Changed

- Labels show faster on long pages and in File Explorer: chord asks apps only for what is on screen.
- `fg` in LazyVim opens source control (lazygit), as in Antigravity. `fs` still searches in files.

### Removed

- `tn` / `tp` in Windows Terminal: use `/tj` / `/tk`, as in every other app. They looked like `/tn`, which opens a tab.

## [0.13.3] - 2026-12-30

### Fixed

- `;` and the other label chords label the desktop's icons when Windows keeps them in a window of their own. They found nothing to label.

## [0.13.2] - 2026-12-30

### Fixed

- `/;` and `/'` label the bar of [Smooth](https://github.com/fursonek/smooth) when it replaces the Windows taskbar. They found nothing to label.

## [0.13.1] - 2026-12-28

### Fixed

- `/ms` also labels the file list in Antigravity and VS Code. These apps don't report it as scrollable, so only the editor got a label.

## [0.13.0] - 2026-12-28

### Added

- `/sf` saves a screenshot of the full screen in `Pictures\Screenshots`.
- `/sc` starts or stops a recording of the current window with [ShareX](https://getsharex.com). On Windows 10, if ShareX says the capture target changed size, turn off its Task settings → Screen recorder → Use built-in screen recorder.
- `/sa` starts or stops a recording of the full screen with ShareX. First set ShareX's Task settings → Capture → Preconfigured region to your screen size.
- `/sq` stops the `/sc` or `/sa` recording.
- `/sp` takes a scrolling screenshot of a page with ShareX.

### Changed

- `/;` puts the labels of a notification toast's settings and close buttons right above those buttons. They stood left of the toast, where it was hard to tell which was which. Labels of action buttons (such as "Reply") still stand left of it.

## [0.12.0] - 2026-12-28

### Added

- `;` also labels the names of Chrome's tab groups: pick one to collapse or expand the group.

## [0.11.0] - 2026-12-28

### Added

- `/;` also labels the buttons of a Windows notification toast, so you can close it from the keyboard. Its labels stand to the left of the toast, in the order of its buttons, because Windows draws toasts above everything else.

## [0.10.2] - 2026-12-26

### Fixed

- In Chrome and Electron apps, links and buttons hidden behind something the page draws on top lose their labels: videos behind YouTube's "Save to..." popup, buttons scrolled under a fixed header. Labels show as fast as before; those of hidden elements then disappear one by one (a YouTube page with popups open: up to a few seconds).

## [0.10.1] - 2026-12-24

### Changed

- `//` (or `/?`) opens search, like `Tab`: let go of the keys and type what the chord does (`copy`, `screenshot`, `email`) or its keys, then `Enter` runs it. It used to list chords by their first letters only. `//` in your own chords no longer works.
- Default chords have clearer descriptions in standard words, such as "Move tab to new window" and "Open Outlook (email)". Chords in your own files keep the names you gave them.

## [0.10.0] - 2026-12-24

### Added

- `cpa`, `cpr` and `cpf` label the files and links on view and copy the picked one's full path or address, its path inside the project (the folder with `.git`) or site, or its name. They work on files in File Explorer and in Antigravity's file list, and on links in browsers and other apps that report them. In File Explorer, releasing Space without a label copies the selected files. For your own chords: `hints = "copy-path"`, `"copy-relative-path"` or `"copy-name"`.

### Changed

- The small pill now always shows while you type a chord; `//` opens the full list for that hold, and search (`Tab`) still shows it. Tray menu → **Show chord list** is gone.

## [0.9.0] - 2026-12-24

### Added

- `/tw` moves the current Chrome tab into a new window, with its history and what you typed on the page. When it is the window's only tab, nothing happens. It reads Chrome's tab menu, so it needs Chrome in English.
- `/ed` opens File Explorer at Downloads.
- `cp` in File Explorer copies the selected file's path (a new action for your own chords too: `copy = "path"`). `;`, a file's label and `cp` do it in one hold.
- Tray menu → **Show chord list** turns the list off. A small pill at the bottom of the screen then shows the keys typed and what they run. `//` brings the list back for that hold, and search (`Tab`) always shows it.

### Fixed

- A program started by a chord opens in front instead of behind the window in use.
- Entries of a right-click menu get labels in Explorer and other classic Windows apps. Only the window behind the menu did.

## [0.8.2] - 2026-12-24

### Added

- `/td` duplicates the tab in Chrome, Firefox and Windows Terminal. In the browsers it opens the same address in a new tab, without its history.

## [0.8.1] - 2026-12-24

### Fixed

- After a `repeat` chord, a letter it can't use starts a new chord with Space still held: `jj;` scrolls and shows labels, `jj/tj` scrolls and switches tab, `/tj;` labels the new tab. Before, nothing happened until Space was let go. `Shift` + letter works the same way.
- `Caps Lock` after `jj` scrolls once more instead of looking for a chord `jj`.
- With labels up, another label chord takes over: `;` then `'` shows right-click labels.
- When a label chord finds nothing to label, the next letters start a new chord, so `/ms` then `j` still scrolls, and `Caps Lock` looks for labels again.
- After a chord run with `Caps Lock` or a `repeat` chord brings another app to the front, the next chord in the same hold uses that app's chords.

## [0.8.0] - 2026-12-23

### Added

- Tab chords: `/tj` `/tk` next / previous tab (tap again to keep going), `/tn` new, `/tx` close, in Chrome, Firefox, Antigravity and Windows Terminal; in Excel `/tj` `/tk` `/tn` work on sheets. `/wx` closes a window like `/wq`, so `x` closes in `/w`, `/t` and `/d` alike.
- `ff` finds files and `fs` searches in them in both Antigravity and LazyVim. The older `gf` and `fg` still work.
- `"/tx" = false` in a chord file turns a default chord off; in a file with `app`, only in that app.

### Changed

- The default chords are built into chord, so an update brings new ones at once: nothing to copy into your chords folder any more. A chord in your files still wins over a default with the same keys. A default you deleted from your files works again after this update; set it to `false` to turn it off.
- A new install starts with one example file, `my-chords.toml`, instead of a copy of every default, and so does the portable zip.
- A label is clicked as soon as its last letter is typed, without letting go of Space. The next letters start a new chord: `;aj;sk` clicks two elements, `/msajjj` picks a pane and scrolls it.
- Labels appear sooner: chord walks the window once instead of twice (a long Wikipedia page: 1.2 s → 0.7 s, Explorer: 0.7 s → 0.5 s) and labels no longer fade in.
- The first `j` `k` `h` `l` scrolls almost at once when the pointer is already on something that scrolls: chord asks about that spot (about 10 ms) instead of scanning the whole window (60 to 530 ms).

### Fixed

- `Caps Lock` or `Shift` picks on labels shown by an earlier `Caps Lock` tap click the label instead of looking for a chord with its letters.
- Issue and pull request titles on GitHub get their own labels, so they can be opened. The title link lies inside a focusable list row and counted as a part of it, and a click on the row's own label landed between the title and the author.
- Labels in Chrome's ⋮ menu for New window, Incognito, zoom, Settings and Help. They share a menu row, and only the row got a label.
- With a menu open (a bookmark folder, Notepad++'s menus), what lies hidden under it no longer gets labels, or takes them from the menu's entries.
- `j` `k` `h` `l` after `/ms` scroll the picked pane. A pick on a sidebar that reports no scroll box of its own (ChatGPT) was dropped: the next `j` moved the pointer back to the biggest pane.
- `/ms` gives a sidebar one label, not two for the landmark and the box that scrolls in it, and a label no longer sits below the window when a pane runs on past its edge (YouTube).
- Long empty strips (an invisible bar along the top of a page, ChatGPT's sidebar edge) get no label. One took the label of Google Translate's menu button.

## [0.7.12] - 2026-12-17

### Fixed

- Chrome pages no longer show stray labels on empty space. Chrome can keep reporting a background tab's page as visible, so its hidden buttons got labels on every other tab and took the place of real ones. Chord now scans only what Chrome has on screen, for `/ms` and `j` `k` too.

## [0.7.11] - 2026-12-16

### Changed

- Clicking with labels (`;` `'` `[` `]` `/;` `/'`) puts the pointer back where it was. `j` `k` then scroll what is under the pointer, not the pane just clicked; pick a pane with `/ms`. Hover, drag and `/ms` still leave the pointer on the picked element.

## [0.7.10] - 2026-12-16

### Added

- `Esc` cancels a drag started with `/mg` or `=`: the app puts the file or window back and chord lets go of the mouse button. Before, `Esc` reached the app but the button stayed down until `Enter`.

### Fixed

- Buttons and thumbnails in Zalo's image viewer get their labels. The viewer is not marked as a dialog, so the chat underneath is scanned too, and the viewer's toolbar counted as a part of the hidden message box. The chat underneath still gets labels of its own.
- Quitting with `Ctrl+Space+Esc` during a `/mg` or `=` drag cancels the drag. Before, the mouse button stayed down until the next real click.
- A `/mg` or `=` drag ended with the real mouse or a click chord is over for chord too. Before, chord took the arrow keys and `Enter` whenever the real left button was held afterwards.

## [0.7.9] - 2026-12-13

### Added

- `\` deletes the last typed letter in chord mode (`Shift+\` all letters), like `Backspace`. Some keyboards can't send `Backspace` while Caps Lock and Space are held, so a typo could only be deleted after letting go of Caps Lock.

## [0.7.8] - 2026-12-09

### Fixed

- `/ms` labels the thread list, the thread panel and the channel sidebar in Mattermost's Threads view. Mattermost marks these panes only with ARIA roles (application, tabpanel), with no scroll pattern or landmark, so the scan found nothing to label there. `--debug-hints` now lists large elements and their ARIA roles in the scroll scan.

## [0.7.7] - 2026-12-02

### Fixed

- Mail rows in Roundcube get a label at their top-left. A table row that held a link or an icon gave way to them and got none, so the only label on a row was its status icon's, which toggles read/unread instead of opening the mail.

## [0.7.6] - 2026-11-27

### Fixed

- Google result titles show their label on the title. A result's link starts at the favicon, so its label sat there, 40 px above the title, and looked like the favicon's. Now a link whose tallest text sits below its top edge gets its label, and its click, on that text.

## [0.7.5] - 2026-11-27

### Fixed

- Labels reach the page again when a cookie banner is open. A banner marked as a dialog (Smartsheet's sign-up page) counted as a modal, so only its buttons got labels. Now a dialog hides the page only when it is modal or holds the keyboard focus. `--debug-hints` lists every open dialog and whether it is modal.

## [0.7.4] - 2026-11-26

### Fixed

- Arrow keys in chord mode glide the mouse pointer again, and holding the last letter of a `repeat` chord (`j`, `k`) keeps scrolling again. Since 0.6.1 both stopped right away: chord asked Windows whether the key was still down, and Windows always says no for keys that chord swallows. Chord now stops them only when the keyboard goes silent for 1.5 seconds. A held key auto-repeats, so silence means its release was lost.

## [0.7.3] - 2026-11-25

### Fixed

- A window carried to another desktop and back in one chord (`/dl` then `/dh`) comes to the front at once. Since 0.7.2 it waited a second and was left without focus.

### Note

- `/dh` and `/dl` only switch desktops if your chord file predates 0.5.1: chord never updates the chord files in `%APPDATA%\chord\chords`. Replace those two lines with the ones in the current `chords\global.toml` (`window = "previous-desktop"` / `"next-desktop"`).

## [0.7.2] - 2026-11-25

### Fixed

- `/dh` and `/dl` on Windows 11, second try: chord waits until Windows has moved the window to the new desktop before bringing it to the front. Run from a terminal, chord says when it could not pick up the window in front or the window did not move.

## [0.7.1] - 2026-11-25

### Fixed

- `/dh` and `/dl` take the window in front along to the previous / next desktop on Windows 11. Before, only the desktop switched and the window stayed behind.

## [0.7.0] - 2026-11-25

### Added

- `/mo` hovers with labels (`hints = "hover"`): pick a label and the pointer moves onto that element without clicking, so its hover state, tooltip or hover menu shows.

## [0.6.1] - 2026-11-21

### Fixed

- A held `repeat` chord (`j` `k` `h` `l`) or a pointer glide with the arrow keys stops once its key is no longer down, even when the release never reached chord (Windows locked, an admin window in front). Before, it kept scrolling or moving the pointer until the next chord key.
- Start with Windows keeps a chords folder whose path ends in `\` (such as `D:\`). Before, chord started at sign-in with no chord files.

## [0.6.0] - 2026-11-21

### Added

- `=` drags with labels (`hints = "drag"`): pick a label to press the left button on it, then pick another to slide it there and let go. While chord holds the button, the arrow keys move the pointer without Space held, and `Enter` drops it where the pointer is.
- `/mg` (`mouse = "drag"`) holds the left button down at the pointer; run it again, or press `Enter`, to let go.
- `/wg` (`window = "move"`) starts Windows' own Move on the window in front: the arrow keys move it, `Enter` drops it, `Esc` puts it back.

### Fixed

- `j` `k` `h` `l` kept working only for 32 taps or holds; after that they did nothing until chord mode was entered again.
- The pointer no longer jumps away from a page's main area that `j` `k` already scroll (ChatGPT's chat).
- Table rows (Odoo's task list) get their label on the first plain cell, which opens the record, and their checkboxes and stars keep their own labels.
- A button sticking out of a list item keeps its label (Discord's Remove on an attachment).

## [0.5.9] - 2026-11-14

### Changed

- `j` `k` `h` `l` (and `/mj` `/mk` `/mh` `/ml`) scroll like the arrow keys in Chrome on a Mac. A tap scrolls about as far as one arrow press instead of three wheel notches. Holding the letter repeats that step every 30 ms after 225 ms, like a held arrow key, so it glides slower than before.

## [0.5.8] - 2026-11-10

### Fixed

- `;` labels the first editor tab in Antigravity and VS Code. The thin resize bar beside the editor took its label, so typing it clicked the bar and nothing happened. Elements thinner than 6 pixels no longer get a label.

## [0.5.7] - 2026-11-10

### Fixed

- `/ms` labels Mattermost's thread panel. Mattermost reports none of its panels as scrollable, and chord only took the main and navigation regions of a page, so only the centre column got a label. Large side panels of other web apps may now get a label too.

## [0.5.6] - 2026-11-09

### Fixed

- `focus` chords open apps minimized to the tray, such as Notelet and Boost Focus Timer. Chord took a Tauri app's invisible single-instance helper window for its main window, so nothing appeared and `launch` never ran.

## [0.5.5] - 2026-11-09

### Added

- `mouse = "triple-click"` and the `/m3` chord: three quick clicks at the pointer, which select a paragraph or line in most apps. To get `/m3` in an existing chords folder, add this line to your `global.toml`: `"/m3" = { name = "Mouse: triple-click", mouse = "triple-click" }`.

### Removed

- The tap-to-click-again `/mc` from 0.5.4. `/mc` is one click when you release Space. If you added `repeat = true` to your `/mc` line, remove it.

## [0.5.4] - 2026-11-09

### Changed

- `/mc` clicks as soon as you type `c`, and each further tap of `c` clicks again: `/mc c c` clicks three times, and tapped quickly it is a triple-click. Holding the letter doesn't keep clicking. To get this in an existing chords folder, add `repeat = true` to your `/mc` line in `global.toml`.

## [0.5.3] - 2026-11-09

### Added

- `global.toml`: `/n` Notelet and `/ft` Boost Focus Timer.

### Changed

- `global.toml`: Mattermost moves from `/k` to `/m`, and DBX from `/q` to `/dbx`. An existing chords folder is never overwritten: make these changes in your own `global.toml`.

## [0.5.2] - 2026-11-08

### Changed

- `/dh h h` carries the window across several desktops without a flicker or a 0.3 s stop at each one: it stays hidden while you tap and shows up on the last desktop when you release Space.

## [0.5.1] - 2026-11-08

### Added

- `window = "previous-desktop"` / `"next-desktop"`: takes the window in front to the previous / next virtual desktop, and you along with it. Works on Windows 10 and 11 without Windows' internal desktop API, which changes with every build: the window hides for 0.3 s while the desktop switches.

### Changed

- `global.toml`: `/dh` / `/dl` now move the window in front to the previous / next desktop (tap again to keep going). Switching desktops stays on Windows' `Win+Ctrl+Left/Right`. To get them in an existing chords folder, replace your `/dh` and `/dl` lines with the ones in the new `global.toml`.

## [0.5.0] - 2026-11-08

### Added

- `window` action: chord moves and resizes windows itself, so `window.ahk` (AutoHotkey) is no longer needed. Every layout it had is in: halves that step to 2/3 and 1/3, maximize, center, padded focus, quarters, thirds, 25/50/25 columns, and left / right master. Windows land on the monitor they are on, with no gaps between them; padded gaps scale with the monitor's DPI.
- `global.toml`: `/wp` padded focus, `/wu` `/wi` `/wm` `/w,` quarters, `/w4` `/w5` `/w6` columns, `/w[` `/w]` master layouts.

### Changed

- `/w` window chords run as soon as their last letter is typed. Tap it again for the next size (`/wh h h`: left 1/2, 2/3, 1/3), or tap another letter to switch layout (`/wh l`: right half). Holding the letter doesn't repeat. A layout steps on only while the window stays where it put it, so a window moved by hand starts over.
- An existing chords folder is never overwritten: copy the `# Window layout` section of `chords\global.toml` in the release zip into your `%APPDATA%\chord\chords\global.toml`.

## [0.4.15] - 2026-11-07

### Fixed

- `/ms` finds scroll areas Chrome leaves out of its default accessibility view, such as Discord's server list. Pages whose scroller Chrome hides entirely, such as ChatGPT's chat, get a label on their main area instead.
- `/ms` puts each label where the pointer will go. That spot avoids the areas nested inside, so picking claude.ai's artifact scrolls the artifact, not its table of contents.

## [0.4.14] - 2026-11-06

### Added

- `excel.toml`: `tn` / `tp` switch to the next / previous sheet. Excel reports every sheet tab with the whole sheet's area instead of the tab's spot, so labels can't point at them.

### Fixed

- `h`/`l` in Excel: 0.4.13 failed reading Excel's active window (a dispatch object windows-rs wouldn't convert), so nothing scrolled. Checked against a running Excel this time.

## [0.4.13] - 2026-11-06

### Fixed

- `h`/`l` really scroll Excel sideways now: 0.4.12's scroll messages turned out to be ignored too, so chord calls Excel's own SmallScroll.

## [0.4.12] - 2026-11-06

### Fixed

- Excel's sheet tabs (and their arrows) get labels: Excel 2016 reports them without any clickable pattern, so tabs and buttons now count as clickable by type.
- `h`/`l` (and `/mh`/`/ml`) scroll Excel sideways: Excel ignores the horizontal wheel, so its sheet grid gets scroll-bar line messages instead.

## [0.4.11] - 2026-11-05

### Added

- `/x` switches to Excel and `/w` to Word, starting them if they aren't running.

## [0.4.10] - 2026-11-05

### Fixed

- Labels no longer pile on top of each other where an app reports two overlapping parts of one thing (Excel's title bar and zoom slider, Discord's message bar): the first one keeps its label.

## [0.4.9] - 2026-11-05

### Fixed

- Windows Terminal labels: tab close buttons get labels, the terminal area gets one again, and the scroll bar's arrows and track no longer do (in any app).

## [0.4.8] - 2026-11-05

### Fixed

- Labels now show on the content of Windows Settings and other UWP apps, not only on their title bar buttons.
- Overlapping elements (an avatar and its status badge, an icon spilling out of its button) get one label instead of two stacked on top of each other.

## [0.4.7] - 2026-11-05

### Fixed

- The pointer could still stay hidden after chord moved it: the mouse move landed on the spot already set, and Windows ignores a move that goes nowhere. It now steps 1 px aside first.

## [0.4.6] - 2026-11-05

### Fixed

- Arrow glide hides the chord list, so it no longer covers the pointer.
- The pointer no longer stays invisible after chord moves it (arrow glide, label clicks, scroll aiming): the move is sent as real mouse input, which also triggers hover effects.

## [0.4.5] - 2026-11-05

### Added

- Arrow keys in chord mode move the mouse pointer: a tap nudges it, holding glides it slowly at first, then up to full speed. Click there with `/mc`.
- Antigravity starter chord `fr`: reveal the current file in the Explorer tree.

## [0.4.4] - 2026-11-05

### Fixed

- Scroll chords (`j` `k` `h` `l`, `/mj`…) scroll the page even when the pointer rests on a header, a sidebar or another window: the pointer first moves onto the biggest scrolling area of the window in front.

## [0.4.3] - 2026-11-05

### Added

- `Tab` in chord mode opens search: let go of Caps Lock and Space, type words to find a chord by name or keys, `Down` / `Up` to pick, `Enter` to run, `Esc` to close.

### Removed

- `Down` / `Up` in chord mode from 0.4.2. Search replaces it.

## [0.4.2] - 2026-11-04

### Added

- `Down` / `Up` in chord mode highlight a chord in the list and scroll past "N more"; releasing Space runs the highlighted chord. Finds a chord whose letters you forgot.

## [0.4.1] - 2026-11-03

### Changed

- `--debug-hints` prints where a picked label clicks and what Windows reports under that point.

## [0.4.0] - 2026-11-03

### Added

- Starter chord `]` double-clicks a label: opens a file in File Explorer, where `;` only selects it.

### Fixed

- Labels reach items inside an open folder of a tree (GitHub's file tree: a folder's files got none), and the open folder's own label clicks its row instead of the middle of everything under it.
- A label on a list or tree row clicks near the row's name, not its middle: File Explorer's rows run past the visible columns, so the click missed.

## [0.3.9] - 2026-11-03

### Fixed

- `/ms` also labels navigation areas, so web sidebars Chrome doesn't report as scrollable (ChatGPT's chat list) can be picked; `j` `k` then scroll them.

## [0.3.8] - 2026-11-03

### Fixed

- `/ms` labels only areas at least 80 px on each side that hide a real part of their content. Chrome calls anything that overflows by a pixel scrollable, so prompt boxes, tables and message blocks got labels too.
- `--debug-hints` also lists every element that reports a scroll pattern when `/ms` runs.

## [0.3.7] - 2026-11-03

### Added

- `hints = "scroll"` labels the scrollable areas of the window and moves the pointer to the picked one, so `j` `k` scroll that area. Apps that report no scroll areas (Electron editors, chat apps) get labels on their clickable elements instead. Starter chord: `/ms`.

## [0.3.6] - 2026-11-03

### Added

- `hints = "middle-click"` middle-clicks the chosen label, so a link opens in a new background tab. Starter chord: `[`.

## [0.3.5] - 2026-11-02

### Changed

- After a `repeat` chord runs, tapping its last letter again runs it again, and tapping another letter runs the chord with that letter instead: `j j j k` scrolls down three times, then up; `/vk k k j` raises the volume three times, then lowers it.

## [0.3.4] - 2026-11-02

### Added

- `repeat = true` on a chord runs it when its last letter is pressed and keeps running it while the letter is held. Scrolling glides in small steps; other actions repeat 10 times a second.
- With nothing typed, `j` `k` `h` `l` scroll down, up, left and right; hold to keep scrolling. Volume (`/vj` `/vk`), tab (`/th` `/tl`, Windows Terminal `tn` `tp`), desktop (`/dh` `/dl`) and mouse scroll (`/mj` …) chords repeat while held.

## [0.3.3] - 2026-11-02

### Added

- Starter chord `/sh` opens the hidden tray icons (the `^` by the clock): `Win+B`, then `Enter`.
- `on = "taskbar"` on a `hints` chord labels the taskbar (app buttons, tray icons, clock) instead of the window in front. Starter chords: `/;` clicks, `/'` right-clicks.

## [0.3.2] - 2026-11-02

### Changed

- The chord groups sit on the right of the panel's "N more" line instead of taking a line of their own.

## [0.3.1] - 2026-11-02

### Added

- `[groups]` in chord files names chord prefixes (`"/w" = "Window"`). The panel lists the groups that match what you typed on one small line, so you can find a chord without remembering its first letter.
- Starter chords `/th` and `/tl` move the current tab left and right in Chrome, Firefox, Antigravity and Windows Terminal.

## [0.3.0] - 2026-11-02

### Added

- Tray icon → **Check for updates**: finds the newest release on GitHub, and after you confirm, downloads its installer and installs it silently; chord starts again by itself.
- Loop breaker: if chord has to act 30 times within 2 seconds (Caps Lock sends or chord runs), another program is feeding its keys back to it. chord lets go of the keyboard at once, says which app was in front, and quits, instead of hanging the PC.

## [0.2.1] - 2026-11-02

### Fixed

- Pressing Caps Lock while a Remote Desktop window was in front could hang the PC for minutes (CPU at 100%, screen flickering): the Remote Desktop client re-sends Caps Lock to keep the light in sync, and chord treated each one as a new press. chord now ignores Caps Lock sent by other programs, and leaves Caps Lock alone while a Remote Desktop (`mstsc`, `msrdc`) or VM (Hyper-V, VMware, VirtualBox) window is in front, so chords reach the chord on the remote PC.

## [0.2.0] - 2026-11-01

### Added

- Installer (`chord-setup-<version>.exe`): per-user install to `%LOCALAPPDATA%\Programs\chord` without an admin prompt, Start menu shortcut, optional start at sign-in, upgrade in place, uninstall from Settings → Apps.
- App icon.
- Releases are built and published by GitHub Actions: installer, portable zip and `SHA256SUMS.txt`.

### Changed

- chord no longer opens a console window. Started from a terminal, it prints there; otherwise it lives only in the tray. A second copy shows a message instead of printing one.
- Chord files default to `%APPDATA%\chord\chords`, created from the built-in starter set on first start. A `chords` folder in the current folder (portable zip, development) still wins.

## [0.1.0] - 2026-11-01

First release. Windows x64; tested on Windows 10 22H2.

### Added

- Chord mode: hold Caps Lock, hold Space, type a chord, release Space. Caps Lock and Space keep working as usual on their own, and the Caps Lock light stays in sync.
- Chord files in TOML, per app (process name and optional window title), re-read on every chord. Actions: `shortcut` (including media keys), `shell`, `palette`, `focus` with `launch`, `mouse`, and `hints`. Regex chords with `$1`–`$9`.
- Chord mode keys: Caps Lock runs the typed chord and stays in chord mode (or repeats the last chord), Shift + letter runs and keeps the typed letters, Backspace and Esc edit the letters.
- Hint labels: `;` (click) and `'` (right-click) put Vimium-style labels on the clickable elements of the window in front, through UI Automation. Tested in File Explorer, Windows Terminal and Postman (an Electron app, including after a minimize); labels only the top open modal.
- Panel listing the chords for the app in front, narrowing as you type; macOS-style look with light and dark mode and fade animations that respect Windows' animation setting.
- Tray icon: open the chords folder, Start with Windows, Quit. Single instance.
- Recovery from lost key releases, lock/unlock and sleep; the keyboard hook is reinstalled every 5 minutes.
- Starter chords for Antigravity, Windows Terminal, LazyVim, and global chords for apps, window layout, desktops, system settings, media and the mouse.
- `--chords <folder>`, `--background` and `--debug-hints` options.

### Known limits

- Chords do nothing while an app running as administrator is in front.
- Elements an app draws without telling UI Automation (custom-drawn apps, Postman's ☰ and window buttons) get no label.
- `chord.exe` is not signed; Windows SmartScreen may warn on first run.

[0.4.15]: https://github.com/ttncode/chord/releases/tag/v0.4.15
[0.4.14]: https://github.com/ttncode/chord/releases/tag/v0.4.14
[0.4.13]: https://github.com/ttncode/chord/releases/tag/v0.4.13
[0.4.12]: https://github.com/ttncode/chord/releases/tag/v0.4.12
[0.4.11]: https://github.com/ttncode/chord/releases/tag/v0.4.11
[0.4.10]: https://github.com/ttncode/chord/releases/tag/v0.4.10
[0.4.9]: https://github.com/ttncode/chord/releases/tag/v0.4.9
[0.4.8]: https://github.com/ttncode/chord/releases/tag/v0.4.8
[0.4.7]: https://github.com/ttncode/chord/releases/tag/v0.4.7
[0.4.6]: https://github.com/ttncode/chord/releases/tag/v0.4.6
[0.4.5]: https://github.com/ttncode/chord/releases/tag/v0.4.5
[0.4.4]: https://github.com/ttncode/chord/releases/tag/v0.4.4
[0.4.3]: https://github.com/ttncode/chord/releases/tag/v0.4.3
[0.4.2]: https://github.com/ttncode/chord/releases/tag/v0.4.2
[0.4.1]: https://github.com/ttncode/chord/releases/tag/v0.4.1
[0.4.0]: https://github.com/ttncode/chord/releases/tag/v0.4.0
[0.3.9]: https://github.com/ttncode/chord/releases/tag/v0.3.9
[0.3.8]: https://github.com/ttncode/chord/releases/tag/v0.3.8
[0.3.7]: https://github.com/ttncode/chord/releases/tag/v0.3.7
[0.3.6]: https://github.com/ttncode/chord/releases/tag/v0.3.6
[0.3.5]: https://github.com/ttncode/chord/releases/tag/v0.3.5
[0.3.4]: https://github.com/ttncode/chord/releases/tag/v0.3.4
[0.3.3]: https://github.com/ttncode/chord/releases/tag/v0.3.3
[0.3.2]: https://github.com/ttncode/chord/releases/tag/v0.3.2
[0.3.1]: https://github.com/ttncode/chord/releases/tag/v0.3.1
[0.3.0]: https://github.com/ttncode/chord/releases/tag/v0.3.0
[0.2.1]: https://github.com/ttncode/chord/releases/tag/v0.2.1
[0.2.0]: https://github.com/ttncode/chord/releases/tag/v0.2.0
[0.1.0]: https://github.com/ttncode/chord/releases/tag/v0.1.0
