<img src="assets/chord.png" alt="chord icon: a dark key with a white command symbol" width="96" align="right">

# chord

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6.svg)](#install)
[![Release](https://img.shields.io/github/v/release/ttncode/chord?include_prereleases)](https://github.com/ttncode/chord/releases)

Keyboard chords for Windows. Hold **Caps Lock**, hold **Space**, type a few letters, release Space: the matching action runs in the app in front. Chords live in plain TOML files, per app.

- **Shortcuts you don't have to remember:** a small pill shows what the typed keys run; `//` lists every chord for the app in front and searches them by description.
- **Mouse-free:** switch apps, snap windows, scroll, and click any button through Vimium-style labels.
- **Small and fast:** one native Rust program, no runtime, no background service.

Inspired by [KeyChord/Chord](https://github.com/KeyChord/Chord) for macOS. This is an independent implementation; no code is shared. Early version: Windows only, tested on Windows 10 22H2.

## Install

1. Download `chord-setup-<version>.exe` from [Releases](https://github.com/ttncode/chord/releases/latest) and run it. It installs for your user only (no admin prompt) into `%LOCALAPPDATA%\Programs\chord`.
2. Keep **Start chord when I sign in to Windows** ticked, and finish with **Launch chord now**. A ⌘ icon appears in the notification area of the taskbar; there is no window.
3. The [default chords](#default-chords) are built in. Your own go in `%APPDATA%\chord\chords`: the first start puts an example file there; tray icon → **Open chords folder** opens it.

Windows may show a SmartScreen warning, because the installer isn't signed: choose **More info → Run anyway**.

Quit with `Ctrl + Space + Esc` or the tray menu. Only one copy runs at a time. Installing a newer version closes the running one, keeps your chord files and brings its new default chords; tray icon → **Check for updates** downloads and installs the newest release for you. Uninstall from **Settings → Apps**; your chord files stay in `%APPDATA%\chord`.

**Portable:** `chord-v<version>-windows-x64.zip` holds `chord.exe` and a `chords` folder. Unzip it anywhere and run `chord.exe`; a `chords` folder in the folder it starts from wins over `%APPDATA%\chord\chords`.

## Quick start

Hold Caps Lock, then hold Space, type `/e`, release Space: a File Explorer window opens. Then try `;` in that window: blue labels appear on its buttons; type a label's letters and it's clicked.

Inside chord mode:

| Key | Does |
|---|---|
| `Backspace` / `Shift+Backspace` | Delete the last letter / all letters. `\` does the same, for keyboards that can't send `Backspace` while Caps Lock and Space are held |
| `Esc` | Clear the letters |
| `Caps Lock` | Run the typed chord and stay in chord mode; with nothing typed, run the last chord again (`/mj⇪⇪` scrolls down three times) |
| `Shift` + letter | Run the typed letters plus this letter, keep the typed letters (`t` then `Shift`+`t`,`s`,`p` runs `tt`, `ts`, `tp`) |
| `j` `k` `h` `l` (nothing typed) | Scroll down / up / left / right. Tap again to scroll again (`j j j k`), or hold to glide. If the pointer isn't on a scrolling area of the window in front, it first moves to the biggest one. In Windows Terminal it moves to the split pane with the focus |
| Arrow keys | Move the mouse pointer: a tap nudges it, holding glides it slowly, then faster. Two arrows go diagonal. Then click with `/mc`, `/mr`, `/md` |
| Ctrl / Alt / Win + key | Passed to the app as a normal shortcut |
| `//` or `Tab` | Search chords by description or keys when you forgot one. Let go of Caps Lock and Space and type words (`downloads` finds "Open Downloads folder"). `Down` / `Up` pick, `Enter` runs, `Esc` closes. Label chords (`;`) only show their keys here. Search closes when another window comes in front or after 15 s without a key |

Caps Lock alone still toggles Caps Lock. Space alone still types a space.

## Chord files

Every `*.toml` file in the chords folder (see [Install](#install)) is loaded on top of the default chords. A chord in your files wins over a default with the same keys, in every app; `"/tx" = false` turns a default off (in a file with `app`, only in that app). A default that acts on its last letter (labels, `repeat`) also gives way when a longer chord of yours starts with it. Files are read again each time a chord fires, so a saved change applies to the next chord, without restarting.

```toml
name = "Antigravity"
app = "antigravity ide.exe"   # process name; leave out for chords that work in every app
# title = "nvim"              # optional: the window title must contain this

[chords]
gd = { name = "Go to definition", shortcut = "f12" }
ca = { name = "Collapse folders", palette = "Collapse Folders in Explorer" }
"/t" = { name = "Open Windows Terminal", shell = "wt" }
```

Each chord has a `name` and exactly one action. Add `repeat = true` to run it as soon as its last letter is pressed and keep running it while that letter is held (scrolling glides in small steps; other actions repeat 10 times a second); tapping its last letter again runs it again, and tapping another letter swaps the last letter (`/vk` then `j` runs `/vj`), and a letter that fits neither starts a new chord (`jj;` scrolls, then shows labels); releasing Space afterwards doesn't run it again. `window` chords with `repeat = true` run once per tap: holding the letter doesn't run them again.

| Action | What it does | Example |
|---|---|---|
| `shortcut` | Presses keys. Combos joined with `+`; several combos separated by spaces run one after another | `"ctrl+shift+p"`, `"ctrl+k ctrl+0"`, `"space f f"`. Media keys: `volumeup`, `volumedown`, `volumemute`, `playpause`, `nexttrack`, `prevtrack`, `printscreen` |
| `palette` | Opens the command palette (`Ctrl+Shift+P`), waits 0.4 s, types the text, presses Enter. If the palette opens slower, the text lands in your file: use a `shortcut` where one exists | `"Collapse Folders in Explorer"` |
| `focus` | Brings the app's window to the front (its next window when it's already in front). Optional `launch` runs when it isn't open | `focus = "windowsterminal.exe", launch = "wt"` |
| `mouse` | `click`, `right-click`, `double-click`, `triple-click`, `middle-click`, `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right`, `back`, `forward` at the pointer. `drag` holds the left button down; run it again to let go. While it holds the button, the arrow keys move the pointer even with Space let go. To drag a file, or a window by its title bar: point at it, run `/mg`, move with the arrow keys, press `Enter` (or run `/mg` again) to drop, or `Esc` to cancel | `mouse = "click"` |
| `hints` | Blue labels on every clickable element of the window; type a label and it's clicked (`click`, `right-click`, `double-click`, `middle-click`: opens a link in a new tab; the pointer goes back to where it was after the click; `scroll`: labels the scrollable areas and moves the pointer to the picked one, so `j` `k` scroll it — apps that report no scroll areas get labels on clickable elements instead; `drag`: the first pick presses the left button on that element, the next pick slides it to another label and lets go. `=` then a label, `Caps Lock`, a second label, release Space drags a file into a folder. Between the picks, the arrow keys move the pointer, `Enter` drops it right there and `Esc` cancels; `hover`: moves the pointer onto the picked element without clicking, so it shows its hover state or tooltip; `copy-path`, `copy-relative-path`, `copy-name`: label only files and links, and copy that part of the picked one). Add `on = "taskbar"` to label the taskbar and any notification toast instead | `hints = "click"`, `hints = "right-click", on = "taskbar"` |
| `window` | Moves and resizes the window in front on its monitor, without the taskbar's area and with no gaps between snapped windows. `left` `right` `top` `bottom` (half; run again for 2/3, then 1/3), `maximize` (again: restore), `center` (70% × 80%), `padded` (gaps of 50 px top, 30 px sides, 10 px bottom), `top-left` `top-right` `bottom-left` `bottom-right` (quarters), `left-third` `middle-third` `right-third`, `narrow-left` `wide-center` `narrow-right` (25% · 50% · 25% columns), `left-master` `right-master` (half; run again for the 25% columns), `previous-desktop` `next-desktop` (takes the window to that virtual desktop: it hides while you tap through desktops and shows up on the last one when you release Space; admin windows don't move), `move` (Windows' own Move: the arrow keys move the window, `Enter` drops it, `Esc` puts it back), `from-tab` (takes the current tab out into a window of its own; Chrome in English only). Running again steps on only while the window stays where the last run put it | `window = "left"` |
| `copy` | `path`: copies the full paths of the files selected in File Explorer, one per line. |
| `shell` | Runs the command exactly as written (`cmd /S /C "…"`), without a console window | `'start "" "C:\path\app.exe"'` |

Key names: `ctrl shift alt win`, `a`–`z`, `0`–`9`, `f1`–`f24`, `left right up down home end pageup pagedown insert delete`, `backspace enter esc tab space`, and `` ` - = [ ] \ ; ' , . / ``. Write `+` as `plus`.

Chord letters: `a`–`z`, `0`–`9` and `` ; = , - . / [ ] ' ``. Start global chords with a symbol (`/e`) so they never clash with app chords.

**Groups:** an optional `[groups]` table names chord prefixes, e.g. `"/w" = "Window"`. Search (`//`) lists the groups that start with your letters on its last line, right of "N more". A group in an app's file beats a global one with the same prefix.

**Regex chords:** parts in `( )` are a regular expression, the rest is literal; `$1`…`$9` in `name`, `shell` and `palette` are filled from the match. Example: `'/o(\d+)' = { name = "Open port $1", shell = 'start http://localhost:$1' }`, then type `/o3000`. An exact chord beats a pattern.

**Which chord wins** when several files define it: a file matching the app *and* window title, then the app only, then a global file with a title, then a plain global file. If two files tie, the one whose file name sorts first wins and the console prints a warning.

**Adding your own app:** right-click chord's tray icon, pick "Open chords folder", and save this as `my-apps.toml` there. `focus` is the app's process name (Task Manager, Details tab), `launch` starts it from its full path when it isn't running. Then hold Caps Lock + Space, type `/gh`, release Space:

```toml
name = "My apps"

[chords]
"/gh" = { name = "Open Ghost Downloader", focus = "ghost-downloader-3.exe", launch = 'start "" "%LOCALAPPDATA%\Programs\Ghost Downloader\Ghost-Downloader-3.exe"' }
```

**Finding an app's name:** run a chord that doesn't exist (e.g. `zz`) in that app. The console prints `no chord 'zz' for <process name> "<window title>"`.

**Mistakes** in a file are printed at startup and with each chord: a bad chord is skipped, a file that isn't valid TOML is skipped, everything else keeps working.

## Default chords

Built into `chord.exe` from the files in [`chords/`](chords), so an update brings new ones.

| File | Chords |
|---|---|
| `global.toml` | Copy from a labelled file or link: `cpa` full path or address · `cpr` path in the project or site · `cpf` name. Apps: `/a` Antigravity · `/t` Terminal · `/c` Chrome · `/f` Firefox · `/p` Postman · `/b` Bruno · `/dbx` DBX · `/m` Mattermost · `/n` Notelet · `/ft` Boost Focus Timer · `/o` Outlook · `/g` Everything · `/=` Notepad++ · `/x` Excel · `/w` Word · `/e` new File Explorer · `/ed` Downloads. Window: `/wh` `/wl` `/wk` `/wj` halves (tap the last letter again for 2/3, then 1/3) · `/wf` maximize · `/wc` center · `/wp` padded focus · `/wu` `/wi` `/wm` `/w,` quarters · `/w1` `/w2` `/w3` thirds · `/w4` `/w5` `/w6` 25/50/25 columns · `/w[` `/w]` left / right master · `/wn` minimize · `/wq` / `/wx` close · `/wg` move with the arrow keys. Desktops: `/dh` `/dl` move the window in front to the previous / next desktop and follow it (switch with Windows' own `Win+Ctrl+Left/Right`) · `/dn` new · `/dx` close. System: `/ss` screenshot of an area · `/sf` screenshot of the full screen (saved in `Pictures\Screenshots`) · with [ShareX](https://getsharex.com) installed: `/sc` start / stop recording the current window, `/sa` the full screen (first set Task settings → Capture → Preconfigured region to your screen size), `/sq` stop either recording (on Windows 10, if `/sc` reports that the capture target changed size, turn off Task settings → Screen recorder → Use built-in screen recorder), `/sp` scrolling screenshot of a page · `/sv` clipboard · `/se` emoji · `/sl` lock · `/st` Task Manager · `/si` `/sw` `/sb` `/sd` `/sk` Settings pages · `/sn` notifications · `/sr` Run · `/sx` power menu · `/r` DeepL. Media: `/vj` `/vk` volume · `/vm` mute · `/vp` play · `/vh` `/vl` tracks. Mouse: `/mc` `/mr` `/md` `/m3` `/mm` clicks (`/m3` triple-click) · `/mh` `/mj` `/mk` `/ml` scroll · `/mp` `/mn` back / forward · `/mt` `/mb` top / bottom · `/ms` pick the area `j` `k` scroll · `/mg` hold / drop the left button (drag). Labels: `;` click · `'` right-click · `[` middle-click (new tab) · `]` double-click (open a file in Explorer) · `=` drag (pick up, then drop) · `/mo` hover |
| `antigravity.toml` | `mf` `me` `ms` `mv` `mg` `mr` `mt` `mh` menus (File, Edit, Selection, View, Go, Run, Terminal, Help) · `gd` go to definition · `gf` / `ff` find a file · `cp` command palette · `fe` focus Explorer · `ts` toggle sidebar · `ca` collapse folders · `tt` toggle terminal · `fs` search in files · `fg` source control · `fd` focus editor · `/tj` `/tk` `/tn` `/tr` tabs |
| `windows-terminal.toml` | `nt` new tab · `cx` close pane · `sv` / `sh` split right / down · `/tj` `/tk` next / previous tab (set the tab switcher to "In order") · `/tn` `/tx` `/td` `/tr` new / close / duplicate / reopen closed tab |
| `chrome.toml`, `firefox.toml` | `/td` duplicate tab (loads the same address in a new tab, without its history) · `/tr` reopen closed tab · Chrome only: `/tw` move the tab to a new window |
| `explorer.toml` | `cp` copy the selected file's path; `;`, a file's label and `cp` in one hold |
| `excel.toml` | `tn` / `tp` next / previous sheet (Excel doesn't report where its sheet tabs are, so labels can't reach them) · `/tj` `/tk` the same, `/tn` new sheet |
| `lazyvim.toml` | `fe` explorer · `ff` find files · `fs` search in files · `fg` source control (needs lazygit) · `bd` delete buffer (Normal mode) |

LazyVim chords need Neovim to put "nvim" in the window title. Add this to your Neovim config (e.g. `lua/config/options.lua`):

```lua
vim.opt.title = true
```

## Hint labels

Type `;` in chord mode (keep Space held): blue labels appear on the buttons, links, tabs and fields of the window in front. Type a label's letters (the list narrows as you type): the last one clicks that element. `Backspace` past the `;` hides the labels.

Keep Space held to go on: the next letters are a new chord (`;aj;sk` clicks two things, `/msajjj` picks a pane and scrolls it), and a `Caps Lock` tap brings fresh labels at once. Holding `Shift` on a label's last letter clicks it and shows fresh labels too.

- Works through Windows UI Automation, so it covers most apps (Explorer, Settings, Antigravity, Chrome, Office). Custom-drawn apps and games may show few or no labels.
- In Chrome, Vimium's `f` is faster and more complete for web pages.
- Electron apps (Antigravity, Postman, Slack) build their accessibility tree only when first asked, so chord reads twice when the first read is empty.
- When a modal dialog is open, only its contents get labels.

If a button gets no label, run chord with `--debug-hints`, press `;` there, and read `hints-debug.txt` (in the folder chord runs from): it lists every element Windows reported, with its type, position and name. For `/ms` it lists every element that reports scrolling, with how much of it is on view.

## Options

| Option | Does |
|---|---|
| `--chords <folder>` | Load chord files from this folder (default: `chords` in the current folder if there is one, else `%APPDATA%\chord\chords`) |
| `--background` | Don't print to the terminal chord was started from (used by Start with Windows) |
| `--debug-hints` | Each label scan writes what Windows reported to `hints-debug.txt` |

## Look

While you hold Caps Lock + Space, a small pill at the bottom of the screen shows the keys typed and what they run. Type `//` to list and search them all by description.

The panel and labels follow macOS: rounded corners, a soft shadow, Apple's system colours, keycaps for the keys, short spring animations (the pill grows into the search panel, the highlight glides from row to row). They follow Windows' light or dark mode, and the animations turn off when Windows' "Animation effects" setting is off.

## Known limits

- Chords do nothing while an app running as administrator is in front, and nothing works on the lock screen or UAC prompts.
- While a Remote Desktop or VM window is in front, chord on this PC leaves Caps Lock to it: run chord on the remote PC for chords there.
- Custom-drawn apps and games may show few or no labels; Postman's ☰ menu and window buttons are among them.
- chord has no window of its own. Started from a terminal, it prints what each chord does there; don't select text in that terminal while chord runs, or Windows pauses its output (QuickEdit) until you press Esc.

## Build from source

Needs [Rust](https://rustup.rs) 1.85 or newer on Windows. Without Visual Studio Build Tools, the GNU toolchain works (`rustup override set stable-x86_64-pc-windows-gnu` in the project folder), but its `chord.exe` gets no icon: only the MSVC toolchain can embed it.

```powershell
git clone https://github.com/ttncode/chord
cd chord
cargo test            # logic tests, no keyboard needed
cargo run --release   # prints to this terminal; or: cargo run --release -- --chords D:\my-chords
```

Releases are built by [GitHub Actions](.github/workflows/release.yml) when a `v*` tag matching the version in `Cargo.toml` is pushed: tests, `chord.exe`, the installer ([Inno Setup](installer/chord.iss)), the portable zip and `SHA256SUMS.txt`.

<details>
<summary>Manual test checklist (run on a real machine; the automated tests can't press real keys)</summary>

Chords from files:
- [ ] In Antigravity: `mf` opens the File menu, `fe` focuses the Explorer, `ts` hides/shows the sidebar, `ca` collapses all folders.
- [ ] In Windows Terminal: `nt` opens a new tab, `sv` splits the pane.
- [ ] Anywhere: `/wh` snaps the window left, `/dl` switches to the next desktop, `/t` opens Windows Terminal.
- [ ] In Neovim (with `vim.opt.title = true`): `fe` opens the LazyVim explorer.
- [ ] Change a chord's `shortcut` in a file, save, and run it again: the new shortcut is used without restarting.
- [ ] Write `shorcut` (typo) in one chord: the console names that chord, and the other chords still work.

Install:
- [ ] The installer runs without an admin prompt, adds "chord" to the Start menu, and "Launch chord now" starts it with no window.
- [ ] With "Start chord when I sign in" ticked, chord is running after a sign-out and sign-in.
- [ ] Running the installer again while chord runs closes it, installs, and keeps the files in `%APPDATA%\chord\chords`.
- [ ] Updating with an older, full `chords` folder in place: its chords still work, and defaults it lacks work too.
- [ ] Uninstalling from Settings → Apps removes the program and the startup entry; `%APPDATA%\chord` stays.
- [ ] `cargo run --release` in a terminal still prints each chord there.

Panel and tray:
- [ ] Holding Caps Lock + Space and typing `//` grows the pill into the search panel near the top centre, without taking focus from the app; it stays after the keys are let go, typing a description narrows it, `Enter` runs the highlighted chord and `Esc` closes it.
- [ ] Holding Caps Lock + Space shows a pill at the bottom centre with the app, then the typed keys and the chord's name; it stays while `j` scrolls and hides while labels show; its width follows the text without the text shaking. Letting go and starting again at once turns it around mid-way, without a flash.
- [ ] `cpa` + a label copies the full path (File Explorer, Antigravity's file list) or the address of a link (browser); `cpr` the path in the project or site; `cpf` the name.
- [ ] Switching Windows between light and dark mode changes the panel, the tray icon (⌘) and the tray menu to match.
- [ ] Tray icon → "Open chords folder" opens the folder; "Start with Windows" toggles a check mark and survives a reboot; "Quit" exits.
- [ ] Tray icon → "Check for updates" says the version is the latest, or offers the newer one; accepting installs it silently and chord starts again on its own.
- [ ] Type `/` in chord mode: the last line lists `/d Desktop · /m Mouse · …` on the right, next to "N more"; typing `/w` hides it. `/th` and `/tl` move the tab in Chrome, Antigravity and Windows Terminal; `/tj` `/tk` switch tabs, `/tn` opens one, `/tx` closes it.
- [ ] With nothing typed, holding `j` scrolls smoothly until `j` is let go; releasing Space doesn't scroll once more. Holding the last letter of `/vk` keeps raising the volume. Typing `g` then `j` fast (rollover) still scrolls. Tapping `j j j k` scrolls down three times, then up once.
- [ ] `/ms` labels the scroll areas (Chrome: page and side panels); picking one moves the pointer there and `j` scrolls it. In Antigravity it labels the editor and the file list. In apps that report no scroll areas it labels clickable elements instead.
- [ ] With a notification toast up, `/;` also shows a label above each of its top buttons (settings, close), and labels left of it for action buttons, in their order; picking the close button's label closes it. After the toast has gone by itself, its label clicks nothing.
- [ ] `/;` labels the taskbar buttons and tray icons; a label clicks it. `/'` right-clicks, e.g. chord's tray icon opens its menu.
- [ ] With Smooth replacing the taskbar and another app in front, `/;` labels Smooth's bar on the main screen; quit Smooth and `/;` labels the Windows taskbar again.
- [ ] Starting a second copy prints "chord is already running".

Chord mode keys:
- [ ] In Antigravity: `ts` then `Caps` toggles the sidebar and stays in chord mode; `Caps` again toggles it back.
- [ ] In Windows Terminal with two split panes: with the pointer on the left one, `Alt+Right` then `j` / `k` scrolls the right one, and `Alt+Left` then `j` / `k` the left one again. After `/ms` picks the pane without the focus, `j` scrolls the picked one.
- [ ] In Windows Terminal: `s` then `Shift`+`v` splits the pane to the right while the panel still shows `s`. `/tr` brings back the tab closed last.

Windows and mouse:
- [ ] `/a` switches to Antigravity (starts it when closed); with two Antigravity windows, `/a` again switches to the other one.
- [ ] `/mc` clicks at the pointer, `/mj` scrolls down.

Hints:
- [ ] `;` in Everything with an empty search shows labels on the files on screen at once, and Everything keeps responding.
- [ ] `;` in Windows Terminal labels every tab, `+` and the arrow beside it.
- [ ] `;` in File Explorer shows labels on its buttons; typing one clicks it before Space is let go, and the pointer is back where it was.
- [ ] `'` on a file in File Explorer, and `/'` on a tray icon: the menu opens at the element, not at the old pointer spot.
- [ ] With every window minimized (`Win+D`, then click the desktop), `;` labels the desktop's icons; `]` + a label opens one.
- [ ] Labels sit on the right elements at 125%/150% display scaling.
- [ ] `;` + label clicks it, then `Caps Lock` shows fresh labels; another `Caps Lock` with nothing typed shows labels again.

Robustness:
- [ ] After Win+L and unlocking, and after sleep, chords still work without restarting.

Caps Lock:
- [ ] Tapping Caps Lock alone still turns it on and off.
- [ ] After any chord, the Caps Lock light and the actual state match what they were before.
- [ ] Tapping Caps Lock or running chords as fast as you can never stops chord (the loop breaker trips only at 30 in 2 seconds).
- [ ] With a Remote Desktop (`mstsc`) window in front, Caps Lock toggles once, the PC stays responsive, and chords reach the chord running on the remote PC.

Vietnamese Telex (switch to it with `Win + Space`):
- [ ] Outside chord mode, `Vieejt Nam` still becomes `Việt Nam`.
- [ ] Chord `dd` produces no `đ` in the app.

Normal typing:
- [ ] Holding Space alone types spaces as usual.
- [ ] `Ctrl + Space + Esc` always quits.
- [ ] Caps Lock + Space, hold `Right`: the pointer glides right and speeds up; let go and it stops; type `/mc`, release Space: it clicks there.
- [ ] Caps Lock + Space + `Tab`, release both, type `down`: the list shows matching chords; `Enter` runs the highlighted one, `Esc` closes, typing goes back to the app.

</details>

## License

MIT, see [LICENSE](LICENSE).
