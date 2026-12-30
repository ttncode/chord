//! Hint labels for clickable elements (Vimium style): short, home-row first, and prefix-free,
//! so typing a full label never also completes a shorter one.

pub const ALPHABET: &str = "sadfjklewcmpgh";

/// The rows a list shows below its header, `count` of them left from the first one on screen.
pub fn list_rows(list: Rect, header_bottom: i32, row_height: i32, count: i32) -> Vec<Rect> {
    if row_height <= 0 {
        return vec![];
    }
    (0..count)
        .map(|i| header_bottom + i * row_height)
        .take_while(|&top| top < list.3)
        .map(|top| (list.0, top, list.2, (top + row_height).min(list.3)))
        .collect()
}

/// Screen rectangle: left, top, right, bottom.
pub type Rect = (i32, i32, i32, i32);

/// More labels than this are unreadable; mousemaster caps similarly. Counted after filtering, since
/// big web apps report thousands of covered or scrolled-away elements first.
const MAX_LABELS: usize = 300;

/// Element rectangles closer than this (pixels) on every edge are the same target.
const SAME: i32 = 6;

/// Elements thinner than this (pixels) are resize bars (Electron's sashes), not things to click.
const MIN_SIDE: i32 = 6;

/// A generic box at most this thick (pixels) and `STRIP_LENGTH` times as long is an edge or a resize bar
/// too, not a thing to click.
const STRIP_SIDE: i32 = 16;
const STRIP_LENGTH: i32 = 40;

/// An item row is cut to this many times its height from its left edge before its middle is clicked.
const ITEM_WIDTH_PER_HEIGHT: i32 = 4;

/// Space between a toast and its labels, and between those labels, in pixels.
const TOAST_GAP: i32 = 4;

/// An element cut off by the window's edge needs this much (pixels) on screen for a label.
const MIN_SHOWN: i32 = 16;

/// Smallest scroll area side worth a label, in pixels.
const MIN_AREA: i32 = 80;

/// Areas showing at least this percentage of their content barely scroll.
const MAX_SHOWN: f64 = 95.0;

/// The "shown" percentage `uia::scrollable_rects` gives a page's main landmark.
pub const MAIN: f64 = -1.0;

/// The "shown" percentage `uia::scrollable_rects` gives a navigation landmark.
pub const NAVIGATION: f64 = 0.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Clickable, but no known control type (custom, text, image).
    Generic,
    /// File row, tab…
    Control,
    /// A link: like `Control`, but labelled on its tallest text when that sits below its top edge.
    Link,
    /// Plain text, never labelled: only tells where a link's title is.
    Text,
    /// A button: one inside another control (a tab's close button) still gets a label.
    Button,
    /// A menu entry; one holding others is only a row around them (Chrome's zoom buttons).
    MenuItem,
    /// A scroll bar: neither it nor its arrows get a label, as the scroll chords do its job.
    ScrollBar,
    /// A button with a second half that opens a menu, reported as one element (Windows Terminal's new tab).
    SplitButton,
    /// Tree or list item: an open one's box also covers the items nested in it.
    Item,
    /// Table row or cell (web pages report both as data items). A row holding cells gets one label,
    /// on its first cell with no real control in it: Odoo opens a record from its title cell, not
    /// from the checkbox cell before it; Drive's name cell still counts with its share icon.
    Cell,
}

/// The rectangles worth a label, top-left first. Containers (lists, panes) are already left out by
/// type. Anything inside a real control is a part of it (a file row's cells, a button's text) and
/// gets no label, except buttons (a tab's close button), links in an item whose own click misses them
/// (GitHub's issue titles) and items nested in an open item (a folder's files), which keep theirs while
/// the open item is cut down to its own row above them. A generic box holding other clickable
/// things gives way to them (Vimium's rule for web pages). Near-duplicates and mostly overlapping
/// ones get one. Scroll bars and their parts get none. Cells hold no parts: a checkbox or a button in
/// a row keeps its label, and the row's label moves onto its first plain cell (see `Kind::Cell`), or
/// stays on the row when it has none. `elements` come in tree order, which tells a layer drawn over the
/// page from the parts of what it covers.
pub fn targets(elements: Vec<(Rect, Kind)>) -> Vec<Rect> {
    targets_with_element(elements).into_iter().map(|(r, _)| r).collect()
}

/// As `targets`, each with the box of the element it stands for: a link's label can sit on its title.
fn targets_with_element(elements: Vec<(Rect, Kind)>) -> Vec<(Rect, Rect)> {
    let same = |a: Rect, b: Rect| {
        (a.0 - b.0).abs() <= SAME && (a.1 - b.1).abs() <= SAME && (a.2 - b.2).abs() <= SAME && (a.3 - b.3).abs() <= SAME
    };
    let contains = |a: Rect, b: Rect| a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3 && !same(a, b);
    // Explorer's last column runs a few pixels past the end of its row.
    let grown = |r: Rect| (r.0 - SAME, r.1 - SAME, r.2 + SAME, r.3 + SAME);
    let (texts, elements): (Vec<(Rect, Kind)>, Vec<(Rect, Kind)>) = elements.into_iter().partition(|&(_, k)| k == Kind::Text);
    let elements = split_buttons_in_halves(elements);
    let elements: Vec<(Rect, Kind)> = elements.into_iter().filter(|(r, _)| r.2 - r.0 >= MIN_SIDE && r.3 - r.1 >= MIN_SIDE).collect();
    let strip = |r: Rect| {
        let (w, h) = (r.2 - r.0, r.3 - r.1);
        w.min(h) <= STRIP_SIDE && w.max(h) >= STRIP_LENGTH * w.min(h)
    };
    let elements: Vec<(Rect, Kind)> = elements.into_iter().filter(|&(r, k)| k != Kind::Generic || !strip(r)).collect();
    let in_scroll_bar = |r: Rect| elements.iter().any(|&(bar, k)| k == Kind::ScrollBar && (same(bar, r) || contains(bar, r)));
    let elements: Vec<(Rect, Kind)> = elements.iter().copied().filter(|&(r, _)| !in_scroll_bar(r)).collect();
    let apart = |i: usize, j: usize| apart(&elements, i, j);
    // An open item is cut down to its own row. The click goes to the middle: keep it on the name, as a row
    // can run past the visible columns (Explorer's details view) or far beyond its text.
    let item_row = |r: Rect| {
        let nested_top = elements.iter().filter(|&&(inner, k)| k == Kind::Item && contains(r, inner) && inner.1 > r.1).map(|(inner, _)| inner.1).min();
        let bottom = nested_top.unwrap_or(r.3);
        (r.0, r.1, r.2.min(r.0 + ITEM_WIDTH_PER_HEIGHT * (bottom - r.1)), bottom)
    };
    let clicked_by = |item: Rect, link: Rect| {
        let row = item_row(item);
        let (x, y) = ((row.0 + row.2) / 2, (row.1 + row.3) / 2);
        (link.0..link.2).contains(&x) && (link.1..link.3).contains(&y)
    };
    let mut kept: Vec<(Rect, Kind, usize)> = Vec::new();
    let holds_control = |r: Rect| elements.iter().any(|&(inner, k)| k != Kind::Generic && contains(r, inner));
    let cells_in = |r: Rect| elements.iter().filter(move |&&(c, k)| k == Kind::Cell && contains(r, c)).map(|&(c, _)| c);
    for (i, &(mut r, kind)) in elements.iter().enumerate() {
        let row = kind == Kind::Cell && cells_in(r).next().is_some();
        if row {
            // No plain cell (Roundcube's one cell holds the subject link): the row keeps its own box.
            if let Some(first_plain) = cells_in(r).filter(|&c| !holds_control(c)).min_by_key(|c| (c.1, c.0)) {
                r = first_plain;
            }
        } else if kind == Kind::Cell && elements.iter().any(|&(row, k)| k == Kind::Cell && contains(row, r)) {
            continue;
        }
        let holds_menu_items = kind == Kind::MenuItem && elements.iter().any(|&(inner, k)| k == Kind::MenuItem && contains(r, inner));
        if holds_menu_items {
            continue;
        }
        let part_of_a_control = kind != Kind::Button
            && elements.iter().enumerate().any(|(j, &(outer, k))| {
                !matches!(k, Kind::Generic | Kind::Cell)
                    && !(k == Kind::Item && kind == Kind::Item)
                    && !(k == Kind::MenuItem && kind == Kind::MenuItem)
                    && (contains(outer, r) || k == Kind::Item && kind == Kind::Control && contains(grown(outer), r))
                    && !(k == Kind::Item && kind == Kind::Link && !clicked_by(outer, r))
                    && !apart(i, j)
            });
        // A row holding links and icons (Roundcube's mail row) keeps its label: clicking it selects the row.
        let box_around_others = kind == Kind::Generic && elements.iter().enumerate().any(|(j, &(inner, _))| contains(r, inner) && !apart(i, j));
        if kind == Kind::Item {
            r = item_row(r);
        }
        if kind == Kind::Link {
            let title = texts.iter().map(|&(t, _)| t).filter(|&t| contains(r, t)).max_by_key(|t| (t.3 - t.1, t.1));
            if let Some(title) = title.filter(|t| t.1 - r.1 > SAME) {
                r = title;
            }
        }
        // A button on the edge of an item (Discord's Remove on an attachment card) is not a part of it,
        // nor is a link that got past `part_of_a_control`.
        let overlaps = |k: Rect, k_kind: Kind, j: usize| {
            let on_an_item = matches!(kind, Kind::Button | Kind::Link) && matches!(k_kind, Kind::Item | Kind::Cell);
            mostly_overlap(k, r) && !contains(k, r) && !contains(r, k) && !on_an_item && !apart(i, j)
        };
        if !part_of_a_control && !box_around_others && !kept.iter().any(|&(k, k_kind, j)| same(k, r) || overlaps(k, k_kind, j)) {
            kept.push((r, kind, i));
        }
    }
    let mut kept: Vec<(Rect, Rect)> = kept.into_iter().map(|(r, _, i)| (r, elements[i].0)).collect();
    kept.sort_by_key(|(r, _)| (r.1, r.0));
    kept.truncate(MAX_LABELS);
    kept
}

/// A wide split button that reports no parts of its own becomes two buttons: its middle is the border
/// between the two, and one label could never reach both.
fn split_buttons_in_halves(elements: Vec<(Rect, Kind)>) -> Vec<(Rect, Kind)> {
    let halves = |r: Rect| {
        let middle = (r.0 + r.2) / 2;
        [((r.0, r.1, middle, r.3), Kind::Button), ((middle, r.1, r.2, r.3), Kind::Button)]
    };
    let reports_parts = |r: Rect| elements.iter().any(|&(part, _)| part != r && cut(part, r) == part);
    let is_wide = |r: Rect| r.2 - r.0 >= 2 * (r.3 - r.1);
    elements
        .iter()
        .flat_map(|&(r, kind)| match kind {
            Kind::SplitButton if is_wide(r) && !reports_parts(r) => halves(r).to_vec(),
            Kind::SplitButton => vec![(r, Kind::Button)],
            _ => vec![(r, kind)],
        })
        .collect()
}

/// In tree order an element's parts follow it directly. One elsewhere on the screen in between means
/// the two only share a spot: Zalo's image viewer over its chat, which no property gives away (it is
/// no dialog, and Chromium's hit test can answer with what lies underneath).
fn apart(elements: &[(Rect, Kind)], i: usize, j: usize) -> bool {
    let (a, b) = (elements[i].0, elements[j].0);
    elements[i.min(j) + 1..i.max(j)].iter().any(|&(between, _)| !cross(between, a) && !cross(between, b))
}

fn cross(a: Rect, b: Rect) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Indexes of the clickable `elements` (in tree order) that share a spot with one that is no part of
/// them: a popup over a page's links, links scrolled under a fixed header. Either may be the hidden one.
pub fn overlapping(elements: &[(Rect, Kind)]) -> Vec<usize> {
    let shares_a_spot = |i: usize| (0..elements.len()).any(|j| j != i && cross(elements[i].0, elements[j].0) && apart(elements, i, j));
    (0..elements.len()).filter(|&i| !matches!(elements[i].1, Kind::Text | Kind::ScrollBar) && shares_a_spot(i)).collect()
}

/// Labels to check while they are on screen: their elements overlap others, so the page may draw
/// something over them. A covered element can also have kept the box around it from getting a label.
pub struct Overlaps {
    elements: Vec<(Rect, Kind)>,
    /// What `targets` gives for `elements`, each with its element's box.
    targets: Vec<(Rect, Rect)>,
    /// Targets that need no check, or had theirs.
    settled: Vec<Rect>,
}

impl Overlaps {
    /// `in_page`: whether an element is part of a web page. Only there can one cover another unnoticed.
    pub fn new(elements: Vec<(Rect, Kind)>, in_page: impl Fn(Rect) -> bool) -> Self {
        let suspects: Vec<Rect> = overlapping(&elements).into_iter().map(|i| elements[i].0).filter(|&r| in_page(r)).collect();
        let targets = targets_with_element(elements.clone());
        let settled = targets.iter().filter(|(_, element)| !suspects.contains(element)).map(|&(target, _)| target).collect();
        Self { elements, targets, settled }
    }

    /// The next target to check, with its element's box.
    pub fn next(&mut self) -> Option<(Rect, Rect)> {
        let next = *self.targets.iter().find(|(target, _)| !self.settled.contains(target))?;
        self.settled.push(next.0);
        Some(next)
    }

    /// Takes out a covered element. Targets it held back come up in `next`.
    pub fn remove(&mut self, element: Rect) {
        self.elements.retain(|&(r, _)| r != element);
        self.targets = targets_with_element(self.elements.clone());
    }
}

/// Files and links to copy from, top-left first.
pub fn to_copy<T>(mut found: Vec<(Rect, T)>) -> Vec<(Rect, T)> {
    found.retain(|(r, _)| r.2 - r.0 >= MIN_SIDE && r.3 - r.1 >= MIN_SIDE);
    found.sort_by_key(|(r, _)| (r.1, r.0));
    found.dedup_by_key(|(r, _)| *r);
    found.truncate(MAX_LABELS);
    found
}

/// Where the labels of `rects` (in label order), of the size in `sizes`, go: on each one's top-left
/// corner. A label that would cover an earlier one there while their elements overlap too is dropped when
/// one element holds the other (parts of one thing reported twice), else it moves beside the earlier
/// label. Labels that touch on neighbouring buttons stay.
pub fn place_labels(rects: &[Rect], sizes: &[(i32, i32)]) -> Vec<(Rect, (i32, i32))> {
    let holds = |a: Rect, b: Rect| a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3;
    let mut placed: Vec<(Rect, Rect)> = Vec::new();
    for (&r, &(width, height)) in rects.iter().zip(sizes) {
        let label_at = |x: i32| (x, r.1, x + width, r.1 + height);
        let covered = |label: Rect| placed.iter().find(|&&(other, other_label)| cross(other, r) && cross(other_label, label)).copied();
        let Some((other, other_label)) = covered(label_at(r.0)) else {
            placed.push((r, label_at(r.0)));
            continue;
        };
        if holds(other, r) || holds(r, other) {
            continue;
        }

        let free = |label: &Rect| !placed.iter().any(|&(_, other_label)| cross(other_label, *label));
        let right = Some(label_at(other_label.2)).filter(|label| label.2 <= r.2);
        let left = Some(label_at(other_label.0 - width));
        placed.push((r, right.filter(free).or(left.filter(free)).unwrap_or(label_at(r.0))));
    }
    placed.into_iter().map(|(r, label)| (r, (label.0, label.1))).collect()
}

/// Where labels of `sizes` go around a `toast`: above their button for its top row (settings, close),
/// left of the toast for the rows below. Labels of one row keep the order of their buttons.
pub fn around_toast(rects: &[Rect], sizes: &[(i32, i32)], toast: Rect) -> Vec<(i32, i32)> {
    let same_row = |a: Rect, b: Rect| a.1 < b.3 && b.1 < a.3;
    let top_button = rects.iter().copied().min_by_key(|r| r.1);
    let mut spots = vec![(0, 0); rects.len()];
    let mut right_to_left: Vec<usize> = (0..rects.len()).collect();
    right_to_left.sort_by_key(|&i| std::cmp::Reverse(rects[i].0));

    let mut above_edge = i32::MAX;
    for i in right_to_left {
        let (r, (width, height)) = (rects[i], sizes[i]);
        if top_button.is_some_and(|top| same_row(r, top)) {
            let x = ((r.0 + r.2 - width) / 2).min(above_edge - width);
            above_edge = x - TOAST_GAP;
            spots[i] = (x, toast.1 - height - TOAST_GAP);
        } else {
            let from_here_on = rects.iter().zip(sizes).filter(|&(&other, _)| same_row(r, other) && other.0 >= r.0);
            spots[i] = (toast.0 - from_here_on.map(|(_, (width, _))| width + TOAST_GAP).sum::<i32>(), r.1);
        }
    }
    spots
}

/// Half or more of the smaller one lies inside the other: an icon spilling out of its button, a badge
/// on an avatar. Their labels would sit on top of each other, and clicking either hits the same thing.
fn mostly_overlap(a: Rect, b: Rect) -> bool {
    let area = |r: Rect| (r.2 - r.0) as i64 * (r.3 - r.1) as i64;
    let (w, h) = (a.2.min(b.2) - a.0.max(b.0), a.3.min(b.3) - a.1.max(b.1));
    w > 0 && h > 0 && 2 * w as i64 * h as i64 >= area(a).min(area(b))
}

/// Scroll areas worth a label, top-left first, from rectangles with the percentage of their content
/// on view. Chromium calls anything that overflows by a pixel scrollable (a prompt box, a table, a
/// clipped line), so only areas big enough to aim at and hiding a real part of their content count.
/// Unlike `targets`, nested ones all stay: a page and the panel scrolling inside it are both choices.
/// Near-duplicates get one. A main landmark (`MAIN`) counts only where no real scroll area overlaps it:
/// ChatGPT reports its chat scroller as a 2×1 pixel stub, but the wheel over its main landmark scrolls it.
/// A navigation landmark (`NAVIGATION`) gives way to a scroll area filling at least half of it.
pub fn areas(rects: Vec<(Rect, f64)>) -> Vec<Rect> {
    let same = |a: Rect, b: Rect| {
        (a.0 - b.0).abs() <= SAME && (a.1 - b.1).abs() <= SAME && (a.2 - b.2).abs() <= SAME && (a.3 - b.3).abs() <= SAME
    };
    let mut kept: Vec<Rect> = Vec::new();
    let worth = |&(r, shown): &(Rect, f64)| r.2 - r.0 >= MIN_AREA && r.3 - r.1 >= MIN_AREA && shown < MAX_SHOWN;
    let rects: Vec<(Rect, f64)> = rects.into_iter().filter(worth).collect();
    let cross = |a: Rect, b: Rect| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
    let scrolls_inside = |m: Rect| rects.iter().any(|&(r, shown)| shown > 0.0 && cross(r, m));
    let area = |r: Rect| i64::from(r.2 - r.0) * i64::from(r.3 - r.1);
    let scroll_box_reported = |n: Rect| {
        rects.iter().any(|&(r, shown)| shown > 0.0 && cut(r, n) == r && 2 * area(r) >= area(n))
    };
    for &(r, shown) in &rects {
        if shown == MAIN && scrolls_inside(r) || shown == NAVIGATION && scroll_box_reported(r) {
            continue;
        }
        if !kept.iter().any(|&k| same(k, r)) {
            kept.push(r);
        }
    }
    kept.sort_by_key(|r| (r.1, r.0));
    kept.truncate(MAX_LABELS);
    kept
}

/// Where to put the pointer so the wheel scrolls something: None when it already rests on a scroll
/// area, else the centre of the biggest one. `rects` as `uia::scrollable_rects` gives them; navigation
/// landmarks (0) don't count, as they may not scroll at all; main landmarks (`MAIN`) do, as `areas`
/// keeps them.
pub fn aim(rects: Vec<(Rect, f64)>, pointer: (i32, i32)) -> Option<(i32, i32)> {
    let areas = areas(rects.into_iter().filter(|&(_, shown)| shown != NAVIGATION).collect());
    let inside = |r: &Rect| (r.0..r.2).contains(&pointer.0) && (r.1..r.3).contains(&pointer.1);
    if areas.iter().any(inside) {
        return None;
    }
    let r = areas.iter().max_by_key(|r| (r.2 - r.0) * (r.3 - r.1))?;
    Some(((r.0 + r.2) / 2, (r.1 + r.3) / 2))
}

/// Where to put the pointer so the wheel scrolls `area` itself: its centre, unless an area nested in
/// it (one of `all`) covers that, then the uncovered point nearest the centre.
pub fn spot(area: Rect, all: &[Rect]) -> (i32, i32) {
    let inner: Vec<Rect> = all.iter().copied().filter(|&r| r != area && area.0 <= r.0 && area.1 <= r.1 && area.2 >= r.2 && area.3 >= r.3).collect();
    let (w, h) = (area.2 - area.0, area.3 - area.1);
    let centre = (area.0 + w / 2, area.1 + h / 2);
    let free = |&(x, y): &(i32, i32)| !inner.iter().any(|r| (r.0..r.2).contains(&x) && (r.1..r.3).contains(&y));
    const STEPS: i32 = 20;
    (1..STEPS)
        .flat_map(|i| (1..STEPS).map(move |j| (area.0 + w * i / STEPS, area.1 + h * j / STEPS)))
        .chain([centre])
        .filter(free)
        .min_by_key(|&(x, y)| (x - centre.0).pow(2) + (y - centre.1).pow(2))
        .unwrap_or(centre)
}

/// The part of an element's box that `window` shows, to label and click: a card running on past the bottom
/// of the page has its middle off screen. None when too little of it shows to hold a label.
pub fn shown_part(element: Rect, window: Rect) -> Option<Rect> {
    let part = cut(element, window);
    if part == element {
        return Some(element);
    }
    let holds_label = |from: i32, to: i32| to - from >= MIN_SHOWN;
    (holds_label(part.0, part.2) && holds_label(part.1, part.3)).then_some(part)
}

/// The part of `rect` inside `window`; empty when there is none.
pub fn cut(rect: Rect, window: Rect) -> Rect {
    let inside = |x: i32, y: i32| (x.clamp(window.0, window.2), y.clamp(window.1, window.3));
    let ((left, top), (right, bottom)) = (inside(rect.0, rect.1), inside(rect.2, rect.3));
    (left, top, right, bottom)
}

pub fn labels(count: usize) -> Vec<String> {
    if count == 0 {
        return vec![];
    }
    // Vimium's hintStrings: breadth-first, consuming a label each time it is extended, so no label
    // stays that is a prefix of another; reversing spreads shared first letters across the screen.
    let mut hints = vec![String::new()];
    let mut offset = 0;
    while hints.len() - offset < count || hints.len() == 1 {
        let hint = hints[offset].clone();
        offset += 1;
        hints.extend(ALPHABET.chars().map(|c| format!("{c}{hint}")));
    }
    let mut chosen = hints[offset..offset + count].to_vec();
    chosen.sort();
    chosen.into_iter().map(|l| l.chars().rev().collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(r: Rect) -> (Rect, Kind) {
        (r, Kind::Control)
    }
    fn generic(r: Rect) -> (Rect, Kind) {
        (r, Kind::Generic)
    }
    fn item(r: Rect) -> (Rect, Kind) {
        (r, Kind::Item)
    }
    fn button(r: Rect) -> (Rect, Kind) {
        (r, Kind::Button)
    }
    fn scroll_bar(r: Rect) -> (Rect, Kind) {
        (r, Kind::ScrollBar)
    }

    #[test]
    fn links_under_a_popup_or_a_fixed_header_overlap_it() {
        // YouTube: the "Save to..." popup over the video list, an ad's button scrolled under the header.
        let bell = button((1791, 97, 1831, 133));
        let hidden_ad_button = button((1791, 77, 1831, 117));
        let shown_title = ((1706, 705, 1890, 770), Kind::Link);
        let hidden_title = ((1706, 896, 1855, 938), Kind::Link);
        let more = button((1860, 896, 1890, 932));
        let watch_later = button((1441, 895, 1841, 950));
        let watch_later_text = ((1525, 903, 1596, 921), Kind::Text);
        let page = [bell, shown_title, hidden_ad_button, hidden_title, more, watch_later, watch_later_text];
        assert_eq!(overlapping(&page), vec![0, 2, 3, 5]);
    }

    #[test]
    fn a_box_gets_its_turn_once_the_covered_link_in_it_is_out() {
        // The card gives way to its link, but something the page draws on top covers the link.
        let (card, link) = ((0, 0, 400, 200), (150, 80, 250, 120));
        let (elsewhere, popup) = ((600, 600, 640, 640), (140, 70, 260, 130));
        let mut overlaps = Overlaps::new(vec![generic(card), (link, Kind::Link), button(elsewhere), button(popup)], |_| true);

        assert_eq!(overlaps.next(), Some((popup, popup)));
        assert_eq!(overlaps.next(), Some((link, link)));
        assert_eq!(overlaps.next(), None);
        overlaps.remove(link);
        assert_eq!(overlaps.next(), Some((card, card)));
        assert_eq!(overlaps.next(), None);
    }

    #[test]
    fn elements_outside_web_pages_need_no_check() {
        let page = vec![button((0, 0, 40, 40)), button((600, 600, 640, 640)), button((20, 0, 80, 40))];
        assert_eq!(Overlaps::new(page, |_| false).next(), None);
    }

    #[test]
    fn parts_of_an_element_do_not_overlap_it() {
        let card = generic((0, 0, 400, 100));
        let (title, title_text, menu) = (((10, 10, 200, 30), Kind::Link), ((10, 10, 200, 30), Kind::Text), button((360, 10, 390, 40)));
        let next_card = generic((0, 110, 400, 210));
        assert_eq!(overlapping(&[card, title, title_text, menu, next_card]), Vec::<usize>::new());
    }

    #[test]
    fn a_button_inside_a_tab_or_row_keeps_its_own_label() {
        // Windows Terminal: each tab holds its close button.
        let (tab, close) = ((649, 9, 889, 41), (852, 13, 884, 37));
        assert_eq!(targets(vec![control(tab), button(close)]), vec![tab, close]);
    }

    #[test]
    fn scroll_bars_and_their_parts_get_no_label_and_do_not_hide_the_pane() {
        // Windows Terminal: the text area holds the scroll bar's arrows and track.
        let pane = (641, 41, 1919, 1039);
        let bar = (1903, 41, 1919, 1039);
        let (up, track, down) = ((1903, 41, 1919, 57), (1903, 57, 1919, 1023), (1903, 1023, 1919, 1039));
        let got = targets(vec![generic(pane), scroll_bar(bar), button(up), button(track), button(down)]);
        assert_eq!(got, vec![pane]);
    }

    #[test]
    fn resize_bars_get_no_label_and_do_not_take_the_first_tabs() {
        // Antigravity: the sash left of the editor starts 2 px before the first tab.
        let (sash, tab) = ((356, 85, 360, 1008), (358, 85, 603, 115));
        assert_eq!(targets(vec![generic(sash), control(tab), generic((358, 1006, 1890, 1010))]), vec![tab]);
    }

    #[test]
    fn long_empty_strips_get_no_label_and_do_not_take_a_buttons() {
        // Google Translate: a focusable strip along the page's top edge covers the corner of its menu button.
        let (strip, menu) = ((0, 121, 1905, 131), (12, 129, 60, 177));
        assert_eq!(targets(vec![button(menu), generic(strip)]), vec![menu]);
        // ChatGPT: the bar that resizes the sidebar.
        assert_eq!(targets(vec![generic((334, 69, 350, 1040))]), vec![]);
        // A clickable line of text is no strip, nor is a real control of that shape.
        let (line, address) = ((400, 300, 900, 316), (0, 10, 1905, 26));
        assert_eq!(targets(vec![control(address), generic(line)]), vec![address, line]);
    }

    #[test]
    fn the_pointer_for_a_scroll_area_avoids_the_areas_nested_in_it() {
        // claude.ai: the artifact pane's centre sits on its table of contents.
        let (artifact, toc, chat) = ((826, 128, 1905, 995), (935, 520, 1795, 995), (290, 85, 820, 995));
        let (x, y) = spot(artifact, &[artifact, toc, chat]);
        assert!((artifact.0..artifact.2).contains(&x) && (artifact.1..artifact.3).contains(&y));
        assert!(!(toc.0..toc.2).contains(&x) || !(toc.1..toc.3).contains(&y), "({x}, {y}) is on the TOC");
        assert_eq!(spot(toc, &[artifact, toc, chat]), (1365, 757));
        assert_eq!(spot(chat, &[artifact, toc, chat]), (555, 540));
    }

    #[test]
    fn the_wheel_aims_at_the_biggest_scroll_area_unless_the_pointer_is_on_one() {
        let rects = vec![((0, 0, 200, 900), 0.0), ((200, 100, 1000, 900), 40.0), ((1000, 100, 1300, 900), 60.0)];
        assert_eq!(aim(rects.clone(), (1100, 500)), None);
        assert_eq!(aim(rects.clone(), (500, 50)), Some((600, 500)));
        assert_eq!(aim(rects.clone(), (100, 500)), Some((600, 500)));
        assert_eq!(aim(vec![], (100, 500)), None);
    }

    #[test]
    fn the_wheel_stays_on_a_picked_main_landmark() {
        // ChatGPT: a sidebar list and the chat, which only its main landmark stands for.
        let rects = vec![((0, 230, 340, 900), 50.0), ((340, 90, 1900, 1000), MAIN)];
        assert_eq!(aim(rects, (1137, 557)), None);
    }

    #[test]
    fn the_wheel_moves_to_the_focused_terminal_pane() {
        // Windows Terminal split in two; the right pane has the focus.
        let focused = vec![((869, 91, 1889, 1011), MAIN)];
        assert_eq!(aim(focused.clone(), (400, 500)), Some((1379, 551)));
        assert_eq!(aim(focused, (1000, 200)), None);
    }

    #[test]
    fn few_labels_are_single_letters() {
        assert_eq!(labels(3), vec!["a", "d", "s"]);
    }

    #[test]
    fn labels_are_unique_and_prefix_free() {
        for count in [1, 14, 15, 100, 300] {
            let all = labels(count);
            assert_eq!(all.len(), count);
            for (i, a) in all.iter().enumerate() {
                for (j, b) in all.iter().enumerate() {
                    if i != j {
                        assert!(!b.starts_with(a.as_str()), "{a} is a prefix of {b} (count {count})");
                    }
                }
            }
        }
    }

    #[test]
    fn labels_use_only_the_alphabet() {
        assert!(labels(200).iter().all(|l| l.chars().all(|c| ALPHABET.contains(c))));
    }

    #[test]
    fn nested_targets_keep_only_the_outer_one() {
        // A file row and its cells: one label for the row, not one per cell.
        let row = (0, 0, 500, 20);
        let (name, date) = ((20, 0, 200, 20), (200, 0, 350, 20));
        let other_row = (0, 20, 500, 40);
        assert_eq!(targets(vec![generic(name), control(row), generic(date), control(other_row)]), vec![row, other_row]);
    }

    #[test]
    fn a_table_row_gets_its_label_on_its_first_plain_cell_and_keeps_its_controls() {
        // Odoo's task list: every row and cell is clickable; the title cell opens the task.
        let cell = |r: Rect| (r, Kind::Cell);
        let row = (0, 233, 1905, 275);
        let (selector, checkbox) = ((0, 233, 41, 275), (16, 246, 30, 261));
        let (title, size) = ((40, 233, 990, 275), (989, 233, 1092, 275));
        let (stage, stage_button) = ((1754, 233, 1784, 275), (1759, 242, 1776, 265));
        let got = targets(vec![
            cell(row), cell(selector), control(checkbox), cell(title), cell(size), cell(stage), button(stage_button),
        ]);
        assert_eq!(got, vec![title, stage_button, checkbox]);
        // Drive: an icon in the name cell keeps its label, and the row's goes on the name cell.
        let (name, icon) = ((278, 790, 1109, 838), (484, 805, 501, 822));
        assert_eq!(targets(vec![cell((277, 790, 1844, 838)), cell(name), generic(icon), cell((1340, 790, 1555, 838))]), vec![name, icon]);
        // A lone cell (a column header) keeps its own label.
        assert_eq!(targets(vec![cell(size)]), vec![size]);
        // Roundcube: a mail row holds a status icon and the subject link, sometimes inside one cell;
        // the row keeps its own label, and so do they.
        let (mail, status, subject) = ((413, 181, 901, 236), (422, 206, 442, 235), (441, 211, 719, 229));
        let link = |r: Rect| (r, Kind::Link);
        assert_eq!(targets(vec![cell(mail), generic(status), link(subject)]), vec![mail, status, subject]);
        let (mail, only_cell) = ((413, 289, 901, 344), (413, 289, 866, 344));
        let (status, subject) = ((422, 314, 442, 343), (441, 319, 677, 337));
        assert_eq!(targets(vec![cell(mail), cell(only_cell), generic(status), link(subject)]), vec![mail, status, subject]);
    }

    #[test]
    fn a_link_whose_title_sits_below_its_top_is_labelled_on_the_title() {
        // Google: a result's link starts at the favicon and holds the site name, the URL and the title.
        let text = |r: Rect| (r, Kind::Text);
        let (link, title, about) = ((252, 236, 788, 301), (252, 270, 788, 301), (421, 252, 453, 271));
        let site = (252, 240, 330, 256);
        assert_eq!(targets(vec![(link, Kind::Link), text(site), text(title), button(about)]), vec![about, title]);
        // A link whose text starts at its top keeps its own box, and text never gets a label.
        let (plain, words) = ((253, 372, 343, 393), (253, 371, 785, 395));
        assert_eq!(targets(vec![(plain, Kind::Link), text(words)]), vec![plain]);
        // Text does not make a generic box around it give way.
        let card = (0, 0, 200, 30);
        assert_eq!(targets(vec![generic(card), text((10, 5, 100, 25))]), vec![card]);
    }

    #[test]
    fn a_generic_box_around_buttons_gives_way_to_them() {
        // Web apps wrap buttons in clickable boxes: label New and Import, not the box.
        let toolbar = (0, 0, 200, 30);
        let (new, import) = ((10, 5, 60, 25), (70, 5, 130, 25));
        assert_eq!(targets(vec![generic(toolbar), control(new), control(import)]), vec![new, import]);
    }

    #[test]
    fn overlapping_targets_that_are_not_nested_get_one_label() {
        // Mattermost: an avatar button and its status badge poking out of it; labels stacked unreadably.
        let (avatar, badge) = ((1300, 90, 1332, 122), (1316, 106, 1336, 126));
        assert_eq!(targets(vec![control(avatar), control(badge)]), vec![avatar]);
        // Discord: Remove sticks out of the attachment card it belongs to; both keep a label.
        let (card, remove) = ((397, 745, 615, 963), (598, 746, 630, 778));
        assert_eq!(targets(vec![item(card), button(remove)]), vec![card, remove]);
        // Rows that only touch keep both.
        let (a, b) = ((0, 0, 300, 20), (0, 20, 300, 40));
        assert_eq!(targets(vec![control(a), control(b)]), vec![a, b]);
    }

    #[test]
    fn a_label_that_would_cover_another_on_the_same_thing_is_dropped() {
        // Excel's title bar: the maximize button and a part of it 17 px off its corner.
        let (maximize, part) = ((1770, 5, 1816, 35), (1787, 10, 1810, 30));
        assert_eq!(place_labels(&[maximize, part], &[(22, 15), (22, 15)]), vec![(maximize, (1770, 5))]);
        // Bold and Italic sit 20 px apart: the labels touch, but they're different buttons.
        let (bold, italic) = ((160, 100, 180, 120), (180, 100, 200, 120));
        assert_eq!(place_labels(&[bold, italic], &[(22, 15), (22, 15)]), vec![(bold, (160, 100)), (italic, (180, 100))]);
    }

    #[test]
    fn a_card_cut_off_by_the_window_is_labelled_on_the_part_it_shows() {
        // YouTube Shorts: the middle of the card is below the window.
        let window = (0, 0, 1920, 1020);
        assert_eq!(shown_part((264, 746, 575, 1299), window), Some((264, 746, 575, 1020)));
        assert_eq!(shown_part((264, 100, 575, 300), window), Some((264, 100, 575, 300)));
        assert_eq!(shown_part((264, 1010, 575, 1299), window), None);
        assert_eq!(shown_part((264, 1100, 575, 1299), window), None);
    }

    #[test]
    fn a_long_list_gives_only_the_rows_on_screen() {
        // Everything: 696,569 files.
        let list = (509, 202, 1613, 270);
        let rows = vec![(509, 226, 1613, 245), (509, 245, 1613, 264), (509, 264, 1613, 270)];
        assert_eq!(list_rows(list, 226, 19, 696_569), rows);
        assert_eq!(list_rows(list, 226, 19, 1), rows[..1]);
        assert_eq!(list_rows(list, 226, 0, 5), vec![]);
    }

    #[test]
    fn a_split_button_without_parts_gets_a_label_on_each_half() {
        // Windows Terminal: "+" opens a tab, the arrow beside it a menu.
        let new_tab = (541, 13, 604, 37);
        assert_eq!(targets(vec![(new_tab, Kind::SplitButton)]), vec![(541, 13, 572, 37), (572, 13, 604, 37)]);
        // Office reports the arrow itself.
        let (paste, arrow) = ((10, 10, 110, 40), (80, 10, 110, 40));
        assert_eq!(targets(vec![(paste, Kind::SplitButton), button(arrow)]), vec![paste, arrow]);
    }

    #[test]
    fn a_cell_sticking_out_of_its_file_row_gets_no_label() {
        // Explorer's details view: the size column ends 4 px past the row.
        let (row, size) = ((603, 317, 1201, 339), (1125, 317, 1205, 339));
        assert_eq!(targets(vec![item(row), control(size)]), vec![(603, 317, 691, 339)]);
    }

    #[test]
    fn a_label_moves_beside_the_one_it_would_cover_on_a_neighbour() {
        // Windows Terminal: the window's icon overlaps the first tab.
        let (icon, tab) = ((47, 8, 69, 30), (55, 9, 295, 41));
        assert_eq!(place_labels(&[icon, tab], &[(14, 15), (14, 15)]), vec![(icon, (47, 8)), (tab, (61, 9))]);
        // Hacker News: a vote arrow too small for its label, its box a pixel into the title's.
        let (title, arrow) = ((186, 131, 640, 148), (174, 133, 187, 143));
        assert_eq!(place_labels(&[title, arrow], &[(22, 15), (22, 15)]), vec![(title, (186, 131)), (arrow, (164, 133))]);
    }

    #[test]
    fn a_layer_over_the_page_keeps_its_labels_whatever_lies_underneath() {
        // Zalo's image viewer is no dialog, so the chat it covers is scanned too, before it: the message
        // box spans the viewer's toolbar, and the chat's photos and icons lie under its thumbnails.
        let (message_box, photo, icon) = ((424, 1003, 1750, 1040), (1792, 592, 1900, 700), (1862, 450, 1890, 478));
        let (close, download, zoom) = ((1886, 92, 1910, 116), (880, 998, 908, 1026), (1012, 998, 1040, 1026));
        let (over_icon, over_photo) = ((1816, 408, 1904, 497), (1816, 616, 1904, 704));
        let got = targets(vec![
            control(message_box), generic(photo), generic(icon),
            generic(close), generic(over_icon), generic(over_photo), generic(download), generic(zoom),
        ]);
        for shown in [close, over_icon, over_photo, download, zoom] {
            assert!(got.contains(&shown), "{shown:?} has no label");
        }
    }

    #[test]
    fn a_generic_box_with_nothing_inside_keeps_its_label() {
        let card = (0, 0, 200, 30);
        assert_eq!(targets(vec![generic(card)]), vec![card]);
    }

    #[test]
    fn text_inside_a_button_gets_no_label_of_its_own() {
        let (button, text) = ((0, 0, 100, 30), (20, 8, 80, 22));
        assert_eq!(targets(vec![control(button), generic(text)]), vec![button]);
    }

    #[test]
    fn items_nested_in_an_open_tree_item_get_labels_and_the_parent_keeps_its_own_row() {
        // GitHub's file tree: an open folder's box covers its children.
        let folder = (0, 0, 300, 90);
        let (child, grandchild_folder, grandchild) = ((20, 30, 300, 60), (20, 60, 300, 90), (40, 60, 300, 90));
        let got = targets(vec![item(folder), item(child), item(grandchild_folder), generic(grandchild)]);
        assert_eq!(got, vec![(0, 0, 120, 30), (20, 30, 140, 60), (20, 60, 140, 90)]);
    }

    #[test]
    fn a_link_in_an_item_keeps_its_label_unless_the_items_click_lands_on_it() {
        // GitHub's pull requests: the row's click falls between the title and the author.
        let link = |r: Rect| (r, Kind::Link);
        let (row, title, author) = ((465, 545, 1696, 612), (505, 554, 962, 575), (562, 583, 607, 599));
        assert_eq!(targets(vec![item(row), link(title), link(author)]), vec![(465, 545, 733, 612), title, author]);
        // A menu entry that is all link needs one label.
        let (entry, whole) = ((8, 240, 240, 270), (16, 245, 230, 265));
        assert_eq!(targets(vec![item(entry), link(whole)]), vec![(8, 240, 128, 270)]);
    }

    #[test]
    fn menu_items_in_a_row_get_labels_instead_of_the_row() {
        // Chrome's menu: New tab, New window and Incognito share one entry; History is a plain one.
        let menu_item = |r: Rect| (r, Kind::MenuItem);
        let (row, new_tab) = ((1578, 92, 1920, 156), (1590, 92, 1691, 148));
        let (new_window, incognito) = ((1699, 92, 1799, 148), (1807, 92, 1908, 148));
        let history = (1578, 279, 1920, 311);
        let got = targets(vec![menu_item(row), menu_item(new_tab), menu_item(new_window), menu_item(incognito), menu_item(history), generic((1614, 285, 1700, 305))]);
        assert_eq!(got, vec![new_tab, new_window, incognito, history]);
    }

    #[test]
    fn a_wide_item_row_is_clicked_near_its_name_not_its_middle() {
        // Explorer's details rows run past the visible columns: their middle can be off screen.
        let row = (313, 241, 3000, 262);
        assert_eq!(targets(vec![item(row)]), vec![(313, 241, 313 + 4 * 21, 262)]);
    }

    #[test]
    fn near_duplicates_get_one_target() {
        let button = (10, 10, 50, 30);
        let inner = (12, 11, 49, 29);
        assert_eq!(targets(vec![control(button), control(inner)]).len(), 1);
    }

    #[test]
    fn targets_are_sorted_top_left_first() {
        let (a, b, c) = ((300, 10, 340, 30), (10, 10, 50, 30), (10, 50, 50, 70));
        assert_eq!(targets(vec![control(c), control(a), control(b)]), vec![b, a, c]);
    }

    #[test]
    fn the_cap_applies_after_filtering() {
        // 400 nested pairs: 800 rectangles in, 400 targets, 300 labels.
        let rects =
            (0..400).flat_map(|i| [control((0, i * 30, 100, i * 30 + 20)), generic((10, i * 30 + 2, 50, i * 30 + 18))]).collect();
        assert_eq!(targets(rects).len(), MAX_LABELS);
    }

    #[test]
    fn empty_rectangles_are_dropped() {
        assert!(targets(vec![control((10, 10, 10, 30))]).is_empty());
    }

    #[test]
    fn scroll_areas_keep_nested_ones_and_drop_duplicates_and_empties() {
        let page = (0, 0, 800, 600);
        let panel = (500, 100, 780, 580);
        let got = areas(vec![(panel, 40.0), (page, 20.0), ((2, 1, 801, 600), 20.0), ((10, 10, 10, 50), 20.0)]);
        assert_eq!(got, vec![page, panel]);
    }

    #[test]
    fn an_area_is_cut_to_the_part_the_window_shows() {
        // YouTube: the sidebar landmark runs on below the window, past the box that scrolls in it.
        let (window, sidebar, scroller) = ((0, 0, 1920, 1040), (0, 165, 192, 1136), (0, 165, 192, 1040));
        assert_eq!(cut(sidebar, window), scroller);
        assert_eq!(cut(scroller, window), scroller);
        // Nothing of it on screen: empty, not inside out.
        assert_eq!(cut((0, 1100, 192, 1200), window), (0, 1040, 192, 1040));
    }

    #[test]
    fn a_main_landmark_counts_only_where_nothing_inside_it_reports_scrolling() {
        // ChatGPT: sidebar navigation and list, a main landmark, a 2x1 stub for the chat scroller.
        let (nav, list, main, stub) = ((0, 173, 340, 1040), (0, 252, 340, 976), (340, 121, 1920, 1040), (746, 964, 748, 965));
        let got = areas(vec![(nav, 0.0), (list, 75.0), (main, MAIN), (stub, 4.0)]);
        assert_eq!(got, vec![main, list]);
        // A small scroll area leaves the rest of the sidebar to its landmark.
        assert_eq!(areas(vec![(nav, NAVIGATION), ((0, 300, 340, 500), 50.0)]), vec![nav, (0, 300, 340, 500)]);
        // GitHub: the page scrolls, so its main landmark is not a second choice.
        let (page, main) = ((0, 75, 1905, 995), (0, 140, 1905, 995));
        assert_eq!(areas(vec![(page, 60.0), (main, MAIN)]), vec![page]);
    }

    #[test]
    fn landmarks_side_by_side_each_get_a_label() {
        // Mattermost: no scroll patterns; the channel (main) and the thread panel (custom) both scroll.
        let (header, channel, thread) = ((618, 225, 1187, 281), (618, 281, 1187, 809), (1187, 225, 1587, 931));
        assert_eq!(areas(vec![(header, MAIN), (channel, MAIN), (thread, MAIN)]), vec![thread, channel]);
    }

    #[test]
    fn mattermost_threads_view_labels_its_application_and_tabpanel_panes() {
        // Threads view: banner and team sidebar landmarks, the channel sidebar and thread panel as
        // role application, the thread list as role tabpanel.
        let (banner, teams, teams_list) = ((30, 126, 1890, 170), (30, 170, 95, 1030), (30, 170, 95, 474));
        let (sidebar, thread_list, thread_panel) = ((96, 297, 360, 1025), (360, 227, 855, 1025), (860, 227, 1845, 903));
        let got = areas(vec![(banner, MAIN), (teams, 0.0), (teams_list, MAIN), (sidebar, MAIN), (thread_list, MAIN), (thread_panel, MAIN)]);
        assert_eq!(got, vec![thread_list, thread_panel, sidebar]);
    }

    #[test]
    fn small_areas_and_areas_with_almost_nothing_hidden_get_no_label() {
        let prompt_box = (700, 900, 1500, 960);
        let table = (700, 800, 1500, 1000);
        let chat = (340, 130, 1900, 990);
        assert_eq!(areas(vec![(prompt_box, 50.0), (table, 98.0), (chat, 10.0)]), vec![chat]);
    }

    #[test]
    fn toast_labels_stand_above_its_top_buttons_and_left_of_its_action_buttons() {
        // Windows 10 toast: settings and dismiss side by side, two action buttons below.
        let toast = (1540, 868, 1904, 1027);
        let (settings, dismiss) = ((1844, 884, 1864, 904), (1866, 884, 1886, 904));
        let (one, two) = ((1556, 979, 1720, 1011), (1724, 979, 1888, 1011));
        let sizes = [(24, 16), (16, 16), (16, 16), (24, 16)];
        assert_eq!(around_toast(&[dismiss, settings, one, two], &sizes, toast), vec![(1864, 848), (1844, 848), (1492, 979), (1512, 979)]);
    }

    #[test]
    fn toast_labels_above_close_buttons_never_overlap() {
        let (settings, dismiss) = ((1844, 884, 1864, 904), (1866, 884, 1886, 904));
        assert_eq!(around_toast(&[settings, dismiss], &[(28, 16), (28, 16)], (1540, 868, 1904, 1027)), vec![(1830, 848), (1862, 848)]);
    }

    #[test]
    fn zero_is_empty() {
        assert!(labels(0).is_empty());
    }
}
