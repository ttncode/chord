# Flow: hint labels

Entrypoint: `src/win.rs:561`

```mermaid
sequenceDiagram
  participant L as effect loop (win.rs)
  participant P as panel.rs
  participant U as uia.rs
  participant A as App (UI Automation)
  participant T as hints.rs

  L->>P: hide_now (panel must not cover targets)
  L->>U: clickable_rects(foreground window)
  U->>A: WM_GETOBJECT to Chrome_RenderWidgetHostHWND (wake)
  U->>A: FindAll elements + modals once; a modal: FindAll inside the focused / uncovered one
  U->>A: FindAllBuildCache(clickable, not container)
  A-->>U: elements: rect, control type, name
  U->>A: empty? read the page window directly
  U-->>L: rects + is-real-control
  L->>T: targets() then labels()
  L->>P: show_hints(area, labels, typed)
  L->>L: letters filter labels, the last letter of one clicks its centre
```

| # | Step | Where |
| - | ---- | ----- |
| 1 | Typing exactly a hint chord (`;`, `'`) opens labels; Caps repeat and Shift reopen them after a click | `src/win.rs:434`, `src/win.rs:464`, `src/config.rs:216` |
| 2 | The panel is hidden synchronously before the scan | `src/win.rs:561`, `src/panel.rs:202` |
| 3 | Up to 3 reads (0, 300, 600 ms) while Electron rebuilds its tree | `src/win.rs:257` |
| 4 | Chromium page windows get a wake-up `WM_GETOBJECT` | `src/uia.rs:330` |
| 5 | One walk finds the elements and any modal; an open modal limits the scan: the focused one first, then one not covered at its centre | `src/uia.rs:163`, `src/uia.rs:372` |
| 6 | Elements whose centre is covered by another app's window are dropped (a child window of another process counts as the app's own: UWP content in ApplicationFrameHost). Under an open menu or dropdown of the app itself (`popup_at`), only elements found in that popup stay | `src/uia.rs:130` |
| 6b | A classic list (`SysListView32`) with more than 500 rows is never read through UI Automation, which lists every row and froze Everything: its rows on screen are worked out from the first visible row and the row height | `LongList`, `outside_lists` in `src/uia.rs` |
| 7 | An empty read falls back to the page window (Electron after a minimize) | `src/uia.rs:198` |
| 8 | Scroll bars and their arrows and track, and long thin generic strips, get no label. Parts of real controls and generic boxes around other clickables lose their label, except buttons (a tab's close button), links in an item whose own click misses them (GitHub's issue titles), menu items in a menu row (the row gives way) and items nested in an open tree/list item (which is cut to its own row); of targets overlapping by half the smaller one or more, only the first keeps a label; cap 300 after filtering | `src/hints.rs:48` |
| 8b | `hints = "scroll"` reads scroll areas instead, in the raw view (Chromium leaves unnamed scroll `<div>`s out of the Control view): scroll pattern, scrollable; plus navigation landmarks, as Chromium can leave a sidebar's scroll box out of the tree (one gives way to a scroll area filling half of it or more), and main landmarks where no real scroll area overlaps them (ChatGPT's chat). Only areas ≥ 80 px a side showing < 95 % of their content count (Chromium calls 1 px of overflow scrollable); nested ones all keep a label; none found falls back to the clickable read. Each label sits at its area's `spot`, the point nearest its centre outside the areas nested in it, and a pick moves the pointer there, where the next `j`/`k`/`h`/`l` leaves it. Areas are cut to the window's client area | `src/uia.rs:241`, `src/hints.rs:111`, `src/hints.rs:148` |
| 8d | `hints = "copy-…"` labels only links with an address, files in Explorer, and tree items in VS Code apps. A pick copies instead of clicking: a link's address as reported, an Explorer file's path once selected, an editor's file through its right-click menu | `copy_sources` in `src/uia.rs`, `Hints::copy` in `src/win.rs` |
| 8c | When a label would cover an earlier one's, it is dropped if one element contains the other (parts of one thing); otherwise it moves to the right inside its own element, else to the left, else stays | `place_labels` in `src/hints.rs` |
| 9 | Prefix-free labels from `sadfjklewcmpgh` | `src/hints.rs:162` |
| 10 | Labels drawn at each element's top-left on a click-through overlay | `src/panel.rs:730` |
| 11 | The last letter of a label (Space still held) moves the pointer to the element centre, clicks, and puts the pointer back (hover, scroll and drag leave it there). `Picked` keeps the used letters out of the next chord | `src/win.rs:580`, `src/win.rs:334` |

## Failure modes

| When | Result | Handled at |
| --- | --- | --- |
| UI Automation errors (e.g. `0x80040201` in Chrome) | `could not read this window's buttons`, after 3 tries | `src/win.rs:257` |
| Nothing clickable reported | `no clickable elements found`; Space up says `no labels on screen to pick from` | `src/win.rs:257`, `src/win.rs:536` |
| Element exists only as pixels (custom-drawn, Postman's ☰ and window buttons) | no label; nothing to read | — |
| Chrome keeps a background tab's page in the tree, marked as on screen | only `BrowserRootView`, which holds what Chrome shows, is searched | `src/uia.rs` `in_view` |
| A closed dialog lingers in the tree | ignored unless something in it is clickable | `src/uia.rs:163` |
