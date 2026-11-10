//! The page a recorded screen describes: UI-LM's first intermediate representation.
//!
//! A frame is a grid of styled cells — everything the terminal actually shows, and
//! nothing about what it *means*. This crate is the first step from the grid towards
//! meaning: it reads a frame and writes an A2UI v0.9.1 `createSurface` message whose
//! components come from the `moreweb.terminal/v1` catalogue (ADR 0002).
//!
//! ## What this first slice does
//!
//! It finds **blocks** — maximal runs of non-blank rows — and emits one `Block`
//! component per block: its row span, its lines of text, and a role. That is
//! deliberately the least interesting thing a page can be, and it is still the
//! first time a frame has been described rather than copied.
//!
//! ## What it does not do, and says so in the output
//!
//! - No `Table`, `Meter`, `ToolCall` or `Thought`: those need roles this slice
//!   cannot yet infer honestly.
//! - `Diff` is recognised from a block carrying both a `+` line and a `-` line, and
//!   that shape has not yet been seen on a real screen. Every recording so far ran
//!   with the application's auto-approval on, where an edit is reported in a
//!   sentence ("the first line of `notes.txt` now says …") and the diff card that
//!   would carry `+`/`-` lines is never drawn. So the component is tested against
//!   the shape, not against a captured screen; the corpus needs a run in a mode that
//!   asks before editing to prove it.
//! - No actions. Every keybinding is absent rather than guessed.
//! - No `guessed` or `carried` provenance: every component here is `seen`, because
//!   every character of it was on the screen. A later slice that reconstructs text
//!   from context must label that `guessed` and this crate gives it the vocabulary.
//!
//! ## Stable ids
//!
//! A component's id is derived from its own text, not from its position, because the
//! plan requires ids that survive a scroll (D15, and metric M5 is impossible
//! without them). A block that is still on screen after scrolling keeps its id.
//!
//! ## Scoring a page against another
//!
//! [`compare`] is the evaluation primitive: it scores one page against a reference and
//! reports what matched, separately for structure and for text. It exists so that a
//! future predictor has something to be measured with, and so that today's model has a
//! reference to score against — an identical page scores 1.0, and a page that splits a
//! block in two loses structural credit while keeping every character.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub mod labeled;
pub use labeled::page_from_labels;
use ui_lm_frames::{decode_grid, Color, Frame, Style, StyledCell};

/// The envelope version this crate writes.
///
/// Pinned independently of the catalogue version: A2UI is pre-1.0, and an envelope
/// bump must not silently move the terminal vocabulary (ADR 0002).
pub const ENVELOPE_VERSION: &str = "v0.9.1";

/// The catalogue the components this crate writes are drawn from.
pub const CATALOGUE_ID: &str = "moreweb.terminal/v1";

/// Every component name `moreweb.terminal/v1` defines so far.
///
/// A page naming anything else describes something no renderer of this catalogue can
/// draw, so it is a fault rather than an extension — an unknown component is what the
/// degradation rule in the spec handles at *render* time, and a page this crate emits
/// has no business relying on it.
pub const COMPONENTS: [&str; 8] = [
    "Column", "Block", "ToolCall", "Meter", "Diff", "Thought", "Frame", "Table",
];

/// What is wrong with a page, in terms of the promises the page model makes.
///
/// The same idea as the frame audit: the model claims its components are reachable
/// from the root, uniquely identified, inside the screen they describe, and drawn
/// from one catalogue. All of that is checkable from the page alone, and until this
/// existed it had only been asserted by the code that produces it.
pub fn audit(page: &Envelope) -> Vec<String> {
    let mut problems = Vec::new();
    let surface = &page.create_surface;
    if page.version != ENVELOPE_VERSION {
        problems.push(format!(
            "envelope version is {:?}, not {ENVELOPE_VERSION:?}",
            page.version
        ));
    }
    if surface.catalog_id != CATALOGUE_ID {
        problems.push(format!(
            "catalogue is {:?}, not {CATALOGUE_ID:?}",
            surface.catalog_id
        ));
    }

    let mut ids = HashSet::new();
    for component in &surface.components {
        if !ids.insert(component.id.as_str()) {
            problems.push(format!("two components share the id {:?}", component.id));
        }
        if !COMPONENTS.contains(&component.component.as_str()) {
            problems.push(format!(
                "component {:?} names {:?}, which the catalogue does not define",
                component.id, component.component
            ));
        }
        match &component.body {
            Body::Column { children } => {
                for child in children {
                    if !surface
                        .components
                        .iter()
                        .any(|component| &component.id == child)
                    {
                        problems.push(format!(
                            "component {:?} lists the child {child:?}, which is not in the page",
                            component.id
                        ));
                    }
                }
            }
            Body::Block {
                lines, spans, rows, ..
            } => {
                // A component must describe every row it claims. Splitting a row out of a panel left the panel
                // one line short of its span, and nothing noticed until the round trip lost the whole panel:
                // 320 lines on `freebuff-refusal`. This is the rule that would have said so first.
                check_filled(&mut problems, &component.id, rows, lines.len());
                if lines.len() != spans.len() {
                    problems.push(format!(
                        "component {:?} has {} line(s) and {} span list(s)",
                        component.id,
                        lines.len(),
                        spans.len()
                    ));
                }
                for (line, line_spans) in lines.iter().zip(spans) {
                    let width = line.chars().count();
                    for span in line_spans {
                        if span.start >= span.end || usize::from(span.end) > width {
                            problems.push(format!(
                                "component {:?} has a span {}..{} in a line of {width} \
                                 character(s)",
                                component.id, span.start, span.end
                            ));
                        }
                    }
                }
                check_rows(&mut problems, &component.id, rows);
            }
            Body::Diff { lines, rows } => {
                for line in lines {
                    let width = line.text.chars().count();
                    for span in &line.spans {
                        if span.start >= span.end || usize::from(span.end) > width {
                            problems.push(format!(
                                "component {:?} has a span {}..{} in a diff line of {width} \
                                 character(s)",
                                component.id, span.start, span.end
                            ));
                        }
                    }
                }
                check_rows(&mut problems, &component.id, rows);
            }
            Body::ToolCall { rows, calls, .. } => {
                check_rows(&mut problems, &component.id, rows);
                check_filled(&mut problems, &component.id, rows, calls.len());
            }
            Body::Meter { rows, .. } | Body::Thought { rows, .. } => {
                check_rows(&mut problems, &component.id, rows);
                check_filled(&mut problems, &component.id, rows, 1);
            }
            Body::Frame { rows, .. } => {
                check_rows(&mut problems, &component.id, rows);
            }
            Body::Table {
                rows,
                columns,
                cells,
                lines,
            } => {
                check_filled(&mut problems, &component.id, rows, lines.len());
                check_rows(&mut problems, &component.id, rows);
                if columns.len() < 2 {
                    problems.push(format!(
                        "component {:?} is a table with {} column(s), and a table has at least two",
                        component.id,
                        columns.len()
                    ));
                }
                if cells.len() != lines.len() {
                    problems.push(format!(
                        "component {:?} has {} row(s) of cells and {} line(s)",
                        component.id,
                        cells.len(),
                        lines.len()
                    ));
                }
            }
        }
    }

    // Two components may not claim the same row: a page describes one screen, and a row has one owner. Panes are
    // the deliberate exception, and the surface already says which components are panes — two components in
    // *different* panes share rows because they describe different columns of the same rows. Round 69 concluded
    // the page could not tell; that was wrong, and this is the field it needed.
    let mut pane_of: std::collections::HashMap<&str, usize> = Default::default();
    for (index, pane) in surface.panes.iter().enumerate() {
        for id in pane {
            pane_of.insert(id.as_str(), index);
        }
    }
    let mut claimed: Vec<(&str, [u16; 2], Option<usize>)> = Vec::new();
    for component in &surface.components {
        let rows = match &component.body {
            Body::Column { .. } => continue,
            Body::Block { rows, .. }
            | Body::Diff { rows, .. }
            | Body::ToolCall { rows, .. }
            | Body::Table { rows, .. }
            | Body::Meter { rows, .. }
            | Body::Thought { rows, .. }
            | Body::Frame { rows, .. } => *rows,
        };
        let pane = pane_of.get(component.id.as_str()).copied();
        for (id, taken, their_pane) in &claimed {
            let overlap = rows[0] < taken[1] && taken[0] < rows[1];
            let different_panes = match (pane, *their_pane) {
                (Some(left), Some(right)) => left != right,
                _ => false,
            };
            if overlap && !different_panes {
                problems.push(format!(
                    "component {id:?} and {:?} both claim row {}",
                    component.id,
                    rows[0].max(taken[0])
                ));
            }
        }
        claimed.push((component.id.as_str(), rows, pane));
    }

    if !surface.components.iter().any(|c| c.id == surface.root) {
        problems.push(format!(
            "the root {:?} is not one of the page's components",
            surface.root
        ));
    }
    problems
}

/// Records a component whose content does not fill the rows it claims.
///
/// A page describes a screen: every row a component names must have something said about it, or the page is
/// short and a renderer drawing it back will leave a hole. The check is cheap, and the defect it catches is not
/// hypothetical — removing one row from a panel silently shifted every row below it.
fn check_filled(problems: &mut Vec<String>, id: &str, rows: &[u16; 2], lines: usize) {
    let span = usize::from(rows[1]).saturating_sub(usize::from(rows[0]));
    if span != lines {
        problems.push(format!(
            "component {id:?} claims {span} row(s) and describes {lines}"
        ));
    }
}

/// Records a row range that covers nothing, which no component should describe.
fn check_rows(problems: &mut Vec<String>, id: &str, rows: &[u16; 2]) {
    if rows[0] >= rows[1] {
        problems.push(format!(
            "component {id:?} covers the empty row range {rows:?}"
        ));
    }
}

/// The screen text a page describes, one entry per row.
///
/// This is the inverse of describing a screen: a page is not a copy of the grid, so
/// the fact that it can be turned back into the same characters is the property that
/// says nothing was lost on the way. It is checked for every page the corpus produces
/// (see `audit_pages`), which makes it a test over real screens rather than a claim.
///
/// Blank rows carry an empty string. A row inside a component's span that component
/// does not name stays empty, which is what a blank row is.
/// The rows one component occupies, as `(row, text)` pairs.
fn place<'a>(component: &'a Component, placed: &mut Vec<(u16, &'a str)>) {
    match &component.body {
        Body::Block {
            rows: span, lines, ..
        } => {
            for (offset, line) in lines.iter().enumerate() {
                let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                placed.push((row, line.as_str()));
            }
        }
        Body::Table {
            rows: span, lines, ..
        } => {
            for (offset, line) in lines.iter().enumerate() {
                let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                placed.push((row, line.as_str()));
            }
        }
        Body::Frame {
            rows: span, lines, ..
        } => {
            for (offset, line) in lines.iter().enumerate() {
                let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                placed.push((row, line.as_str()));
            }
        }
        Body::Diff { rows: span, lines } => {
            for (offset, line) in lines.iter().enumerate() {
                let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                placed.push((row, line.text.as_str()));
            }
        }
        Body::ToolCall {
            rows: span, calls, ..
        } => {
            for (offset, call) in calls.iter().enumerate() {
                let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                placed.push((row, call.text.as_str()));
            }
        }
        Body::Meter {
            rows: span, text, ..
        }
        | Body::Thought {
            rows: span, text, ..
        } => placed.push((span[0], text.as_str())),
        Body::Column { .. } => {}
    }
}

pub fn render_text(page: &Envelope) -> Vec<String> {
    // A page of panes is drawn side by side. Placing every component by its row alone cannot do
    // that — two panes claim the same rows, so the second silently overwrites the first, and the
    // audit read that as a page that had lost a pane. It had: the renderer did.
    if page.create_surface.panes.len() == 2 {
        let side = |ids: &[String]| -> Vec<String> {
            let mut placed: Vec<(u16, &str)> = Vec::new();
            for id in ids {
                if let Some(component) = page
                    .create_surface
                    .components
                    .iter()
                    .find(|component| component.id == *id)
                {
                    place(component, &mut placed);
                }
            }
            placed.sort_by_key(|(row, _)| *row);
            let height = placed.last().map_or(0, |(row, _)| usize::from(*row) + 1);
            let mut lines = vec![String::new(); height];
            for (row, text) in placed {
                lines[usize::from(row)] = text.to_owned();
            }
            lines
        };
        let left = side(&page.create_surface.panes[0]);
        let right = side(&page.create_surface.panes[1]);
        return (0..left.len().max(right.len()))
            .map(|row| {
                let first = left.get(row).cloned().unwrap_or_default();
                let second = right.get(row).cloned().unwrap_or_default();
                format!("{first}{second}").trim_end().to_owned()
            })
            .collect();
    }
    let mut placed: Vec<(u16, &str)> = Vec::new();
    for component in &page.create_surface.components {
        match &component.body {
            Body::Block {
                rows: span, lines, ..
            }
            | Body::Frame {
                rows: span, lines, ..
            }
            | Body::Table {
                rows: span, lines, ..
            } => {
                for (offset, line) in lines.iter().enumerate() {
                    let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                    placed.push((row, line.as_str()));
                }
            }
            Body::Diff { rows: span, lines } => {
                for (offset, line) in lines.iter().enumerate() {
                    let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                    placed.push((row, line.text.as_str()));
                }
            }
            Body::ToolCall {
                rows: span, calls, ..
            } => {
                for (offset, call) in calls.iter().enumerate() {
                    let row = span[0].saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                    placed.push((row, call.text.as_str()));
                }
            }
            Body::Meter {
                rows: span, text, ..
            } => placed.push((span[0], text.as_str())),
            Body::Thought {
                rows: span, text, ..
            } => placed.push((span[0], text.as_str())),
            Body::Column { .. } => {}
        }
    }
    let height = placed
        .iter()
        .map(|(row, _)| *row)
        .max()
        .map_or(0, |last| usize::from(last) + 1);
    let mut screen = vec![String::new(); height];
    for (row, text) in placed {
        screen[usize::from(row)] = text.to_owned();
    }
    screen
}

/// How well one page describes the same screen as another.
///
/// Structure and text are scored apart on purpose: a predictor that reproduces every
/// character but puts it in the wrong component is a different failure from one that
/// gets the structure and loses a glyph, and a single number would hide which one
/// happened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Score {
    /// Components in the reference, excluding the root container.
    pub components: usize,
    /// Reference components the other page also has, by kind and content.
    pub matched: usize,
    /// Rows of text in the reference.
    pub rows: usize,
    /// Rows whose text is identical in both pages.
    pub rows_matched: usize,
    /// The tally for each component kind, so a rare kind cannot hide in an average.
    pub by_kind: Vec<KindScore>,
}

/// How one component kind was scored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindScore {
    /// The catalogue component, as the reference spells it.
    pub kind: String,
    /// How many the reference holds.
    pub total: usize,
    /// How many the other page reproduced.
    pub matched: usize,
}

impl KindScore {
    /// The share of this kind the other page reproduced.
    pub fn share(&self) -> f64 {
        ratio(self.matched, self.total)
    }
}

impl Score {
    /// The share of reference components the other page reproduced.
    pub fn structure(&self) -> f64 {
        ratio(self.matched, self.components)
    }

    /// The share of rows whose text is identical.
    pub fn text(&self) -> f64 {
        ratio(self.rows_matched, self.rows)
    }

    /// The share of reference components reproduced, weighting rare kinds above common
    /// ones.
    ///
    /// The plain structure score is dominated by whichever kind is most numerous — in a
    /// real page that is `Block`, and a converter that makes everything a block scores
    /// highly while understanding nothing. Here each kind's share is weighted by how rare
    /// it is in the reference, so missing the only `Meter` costs more than missing one of
    /// thirty blocks. With a single kind present the weights are all equal and this equals
    /// [`structure`](Self::structure).
    pub fn weighted_structure(&self) -> f64 {
        if self.by_kind.is_empty() {
            return ratio(self.matched, self.components);
        }
        let mut weighted = 0.0;
        let mut weights = 0.0;
        for kind in &self.by_kind {
            let weight = 1.0 / f64::from(u32::try_from(kind.total).unwrap_or(u32::MAX));
            weighted += weight * kind.share();
            weights += weight;
        }
        if weights == 0.0 {
            return 0.0;
        }
        weighted / weights
    }

    /// A page that reproduced everything.
    pub fn is_perfect(&self) -> bool {
        self.matched == self.components && self.rows_matched == self.rows
    }
}

/// A share, with an empty reference counted as fully matched.
///
/// Nothing to reproduce is not a failure to reproduce it: a blank screen scored against
/// a blank screen is a perfect answer, and treating 0/0 as zero would punish a
/// predictor for being right.
fn ratio(matched: usize, total: usize) -> f64 {
    if total == 0 {
        1.0
    } else {
        matched as f64 / total as f64
    }
}

/// Scores `page` against `reference`, which describes the same screen.
///
/// A component matches when the other page has one of the same kind whose text is the
/// same — ids are derived from text, so this is the same test stated without depending
/// on ids matching exactly. Every reference component can be matched at most once, so
/// repeating a component does not earn credit twice.
pub fn compare(reference: &Envelope, page: &Envelope) -> Score {
    let reference_text = render_text(reference);
    let page_text = render_text(page);
    let mut score = Score {
        components: reference
            .create_surface
            .components
            .iter()
            .filter(|component| component.component != "Column")
            .count(),
        rows: reference_text.len(),
        ..Score::default()
    };

    let mut used = vec![false; page.create_surface.components.len()];
    for wanted in &reference.create_surface.components {
        if wanted.component == "Column" {
            continue;
        }
        // Every reference component is counted by kind, so a page can be judged on the
        // components that are hard to get right rather than only in aggregate — where a
        // sea of paragraphs hides a missed meter.
        if !score
            .by_kind
            .iter()
            .any(|kind| kind.kind == wanted.component)
        {
            score.by_kind.push(KindScore {
                kind: wanted.component.clone(),
                total: 0,
                matched: 0,
            });
        }
        let slot = score
            .by_kind
            .iter_mut()
            .find(|kind| kind.kind == wanted.component)
            .expect("the kind was just ensured");
        slot.total += 1;

        let wanted_text = component_text(&wanted.body);
        for (index, candidate) in page.create_surface.components.iter().enumerate() {
            if used[index] || candidate.component != wanted.component {
                continue;
            }
            if component_text(&candidate.body) == wanted_text {
                used[index] = true;
                score.matched += 1;
                slot.matched += 1;
                break;
            }
        }
    }

    for (row, wanted) in reference_text.iter().enumerate() {
        if page_text.get(row) == Some(wanted) {
            score.rows_matched += 1;
        }
    }
    score
}

/// The text a component carries, whatever kind it is.
pub fn component_text(body: &Body) -> Vec<String> {
    match body {
        Body::Column { .. } => Vec::new(),
        Body::Block { lines, .. } => lines.clone(),
        Body::Frame { lines, .. } => lines.clone(),
        Body::Diff { lines, .. } => lines.iter().map(|line| line.text.clone()).collect(),
        Body::Table { lines, .. } => lines.clone(),
        Body::ToolCall { calls, .. } => calls
            .iter()
            .map(|call| call.text.clone())
            .collect::<Vec<_>>(),
        Body::Meter { text, .. } => vec![text.clone()],
        Body::Thought { text, .. } => vec![text.clone()],
    }
}

/// Where a component's content came from.
///
/// Only `Seen` is produced today. The other variants exist so that a slice which
/// reconstructs or carries content has the word to say so, rather than quietly
/// presenting a guess as an observation (D5, D15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Every character came from the recorded cells.
    Seen,
    /// On screen now, unchanged from an earlier frame.
    Carried,
    /// Reconstructed from context rather than read.
    Guessed,
}

/// An A2UI message carrying one surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    /// The A2UI version this envelope is written to.
    pub version: String,
    /// The surface itself.
    pub create_surface: Surface,
}

/// One surface: its root, its catalogue, and every component in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Surface {
    /// Identifies this surface within a conversation.
    pub surface_id: String,
    /// The vocabulary the components use.
    pub catalog_id: String,
    /// The id of the component to render first.
    pub root: String,
    /// Every component, as an adjacency list reachable from `root`.
    pub components: Vec<Component>,
    /// Groups of component ids that share the screen side by side.
    ///
    /// A split application draws two panes at once, and a flat list cannot say which
    /// components belong together. Each inner list is one pane, in screen order. Empty
    /// until the reader splits before it segments (ADR 0004).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<Vec<String>>,
    /// Which model assembled this page, when a model assembled it.
    ///
    /// A page the reader built and a page the label path built look identical, and three rounds of measurement
    /// (109 to 112) kept comparing them without being able to say which was which. This is the model's digest, so
    /// a page carries the answer the way a binary carries its build stamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// One component in the `moreweb.terminal/v1` catalogue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// Stable across scrolling: derived from the component's own content.
    pub id: String,
    /// Which catalogue component this is.
    pub component: String,
    /// Where the content came from.
    pub source: Provenance,
    /// The rest of the component, whose shape the catalogue component defines.
    #[serde(flatten)]
    pub body: Body,
}

/// The parts of a component that vary by kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Body {
    /// A container: its children, by id.
    Column {
        /// Ids of the components inside this one.
        children: Vec<String>,
    },
    /// A run of rows that read as one thing.
    Block {
        /// What kind of thing the block appears to be.
        role: String,
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// Its text, one entry per row, right-trimmed.
        lines: Vec<String>,
        /// The styling of each line, parallel to `lines`.
        ///
        /// Only cells drawn differently from the default appear here, so a plain
        /// line contributes an empty list. The plan calls per-span attributes the
        /// largest gap in every surveyed standard, and they are what a `Diff` or an
        /// inline emphasis will be built from.
        spans: Vec<Vec<InlineSpan>>,
        /// The names along a panel's tab strip, when the block is one.
        ///
        /// Read off a recorded overlay: `Context usage  Usage limit  Session info`
        /// above a full-width rule, which is a tab strip rather than a table's column
        /// headers — the words name views, and nothing lines up beneath them. It
        /// belongs to the `Block` because the spec calls a block a generic container
        /// with a role, and inventing a seventh catalogue component for it would
        /// version the vocabulary on the strength of one screen.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tabs: Vec<String>,
        /// Label-and-key rows the block holds, when it draws a shortcut list.
        ///
        /// Read off the application's startup card, where three rows share a right
        /// edge: `Resume session … ctrl+r`, `New worktree … ctrl+w`, `Quit … ctrl+q`.
        /// A runtime can render those as real command buttons, and a model reading
        /// them learns a binding rather than a line of text. Kept on the `Block`
        /// because the card also holds prose, so the block is not itself a table.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        shortcuts: Vec<Shortcut>,
        /// Named values the block reports, when it draws an information panel.
        ///
        /// Read off a recorded `/session-info` overlay: `Shell version:` with `1.0.70`
        /// beneath it, and `Model: Grok 4.7` on one line. A runtime renders those as
        /// fields rather than as prose, and a model reading the page learns that
        /// `Model` has the value `Grok 4.7` instead of learning a line of text.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        properties: Vec<Property>,
    },
    /// A block that reads as an edit to a file.
    ///
    /// This is the component ADR 0002 calls the thing no surveyed standard can
    /// express: a diff needs a per-line kind *and* per-span attributes on the same
    /// line, and no standard has both. It is recognised from the text alone — a
    /// `+` line and a `-` line in the same block — because the prefixes are what the
    /// application draws regardless of theme, while the colours it uses to reinforce
    /// them are not something to depend on.
    Diff {
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// The lines of the edit, in order.
        lines: Vec<DiffLine>,
    },
    /// Rows of numbers in columns: what a person calls a table.
    ///
    /// ADR 0008: a table is **values**, not padding. `df` pads with single spaces and `Format-Table` with many, so the
    /// question is whether two vertical strips hold digits - not whether the cells line up. The run must also be a block
    /// of its own: a matching streak inside an agent's prose is not a table.
    Table {
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// Where each column starts, in characters.
        columns: Vec<u16>,
        /// One entry per row, each holding one cell per column.
        cells: Vec<Vec<String>>,
        /// The rows as drawn, for a renderer that wants them verbatim.
        lines: Vec<String>,
    },
    /// A run of tool lines: what the application read, ran or edited.
    ToolCall {
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// One entry per line, in the order drawn.
        calls: Vec<ToolCallLine>,
    },
    /// A block of reasoning the application collapsed to a summary line.
    ///
    /// Read off a recorded screen with reasoning raised: `♦ Thought for 3.0s`. The
    /// reasoning itself is not on the page — collapsed, not merely styled — so it is not
    /// in the page either. That is the spec's folding rule applied honestly: a folded
    /// block's hidden content is not in the IR, and a page that invented it would be
    /// describing a screen nobody saw.
    Thought {
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// The summary line as drawn.
        text: String,
        /// How long the reasoning took, in seconds, when the line reports it.
        #[serde(skip_serializing_if = "Option::is_none")]
        seconds: Option<f64>,
    },

    /// A floating window: a box drawn over the base layer, not beside it.
    ///
    /// vim's `popup_create` draws one with heavy rules. Until ADR 0006 the page described it as part of
    /// whatever block it landed in — a dialog was indistinguishable from the buffer behind it. `lines` holds
    /// the rows as drawn, box art included, so the round trip places them back onto the screen unchanged.
    Frame {
        /// The words on the top border, between its corners.
        title: String,
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// Its rows as drawn, right-trimmed.
        lines: Vec<String>,
    },
    /// A line reporting a quantity against a limit: usage, a quota, a budget.
    ///
    /// Read off a real frame: `1.3K / 500K │ [Dashboard]`. The drawn strings are kept
    /// verbatim with the fraction computed beside them, so a renderer that wants a bar
    /// and a reader that wants the number do not have to parse the screen for either.
    Meter {
        /// The rows it covers, as a half-open `[first, end)`.
        rows: [u16; 2],
        /// How much has been used, as drawn.
        used: String,
        /// What it is measured against, as drawn.
        limit: String,
        /// `used / limit`, when both sides are numbers.
        #[serde(skip_serializing_if = "Option::is_none")]
        fraction: Option<f64>,
        /// What the meter is about, when the line names it.
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// The whole line as drawn.
        text: String,
    },
}

/// One line of a diff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    /// `add`, `remove` or `context`.
    pub kind: String,
    /// The line's text, right-trimmed, including its `+` or `-` prefix.
    pub text: String,
    /// The styling of the line, as a block's lines carry it.
    pub spans: Vec<InlineSpan>,
}

/// The glyph the application puts in front of a tool line.
///
/// Read off recorded screens: `♦ Read notes.txt`, `♦ Edited notes.txt, explored 1
/// file +1 -1`. A glyph is a rendering choice and this one could change, so the
/// only thing it is used for is *splitting* a transcript — anything it does not
/// match stays an ordinary block, which is a smaller mistake than mislabelling prose.
const TOOL_GLYPH: char = '♦';
const TOOL_GLYPH_TEXT: &str = "♦";
/// Freebuff marks a tool row with a bullet instead of a diamond.
const TOOL_BULLET: char = '•';
const TOOL_BULLET_TEXT: &str = "•";

/// A run of tool lines inside a transcript block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallLine {
    /// Lifecycle state. `done` for every line this slice can see, because the glyph
    /// marks a call the application has finished drawing.
    pub status: String,
    /// The tool the application named, e.g. `Read` or `Edited`.
    pub tool: String,
    /// What it was applied to, when the line names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Lines added, for an edit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    /// Lines removed, for an edit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    /// The line as drawn, for a renderer that wants to show it verbatim.
    pub text: String,
}

/// A run of cells inside one line that shares a non-default style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineSpan {
    /// First column of the run, counting from the line's left edge.
    pub start: u16,
    /// One past the last column of the run.
    pub end: u16,
    /// How those cells were drawn.
    pub style: Emphasis,
}

/// The attributes of a styled run, in terms a renderer can act on.
///
/// Colour is a string rather than an enum because the catalogue's consumers are
/// renderers of several languages, and `indexed:4` / `rgb:12,34,56` needs no shared
/// type to be read. It is omitted when the terminal's default was in force, which is
/// the common case and the one worth keeping out of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emphasis {
    /// Bold or increased intensity.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Foreground and background swapped.
    pub reverse: bool,
    /// Foreground colour, when it was not the terminal's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    /// Background colour, when it was not the terminal's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
}

/// The id of the surface's root container.
const ROOT_ID: &str = "root";

/// Builds the page a frame describes, with every block marked `seen`.
///
/// `surface_id` names the surface within a conversation; a recording usually uses
/// its session name, so two captures of the same application stay distinguishable.
///
/// This is the single-frame view, where nothing can be `carried` yet because there
/// is no earlier frame to carry from. Use [`pages`] to describe a whole session and
/// get the provenance the vocabulary exists for.
pub fn page_from_frame(frame: &Frame, surface_id: &str) -> Envelope {
    let mut appeared = HashSet::new();
    let mut page = page_with(frame, surface_id, &mut appeared);
    // The shaping rules apply to a single frame too: without this, `page --seq 0` served a table as prose while
    // `page --all` served a `Table` for the same screen (round 20, found by a test rather than by a check).
    promote_tables(&mut page.create_surface.components);
    page
}

/// Builds one page per frame, in order, carrying provenance across them.
///
/// A block whose text has appeared in an earlier frame of the same session is marked
/// `carried`: it is on screen now, unchanged, not newly drawn. Everything else is
/// `seen`, because every character of it was read from the cells.
///
/// The distinction is the point of describing a sequence rather than a screen. A
/// consumer replaying these pages can tell what actually changed between two
/// moments without diffing the JSON, and the plan's provenance rule (D5) is
/// satisfied by observation rather than by assertion.
pub fn pages(frames: &[Frame], surface_id: &str) -> Vec<Envelope> {
    let mut appeared: HashSet<String> = HashSet::new();
    let mut described = Vec::with_capacity(frames.len());
    for frame in frames {
        // The memory is written by **intent** inside `page_with`: a block is remembered when it is considered, and
        // then the rules may merge it, decline the split that would have shown it, or fold it into a neighbour. A page
        // therefore marked `carried` components that had never been on screen — forty-eight of them, thirteen rounds
        // to find (round 228). So the memory is restored to what the last frame actually emitted, and the sources are
        // recomputed from that, once per frame.
        let before = appeared.clone();
        let mut page = page_with(frame, surface_id, &mut appeared);
        appeared = before.clone();
        for component in page.create_surface.components.iter_mut() {
            if component.component == "Column" {
                continue;
            }
            // A page prints a unique id (`block-<hash>-2`) so it stays well-formed; the memory holds the base.
            let base = match component.id.rsplit_once('-') {
                Some((head, tail))
                    if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) =>
                {
                    head.to_owned()
                }
                _ => component.id.clone(),
            };
            // The decision comes from the memory **as it was before this frame**, not from the set this loop is
            // filling: two identical blocks in one frame are both `seen`, because neither was on screen earlier.
            // Testing the set the loop mutates made the second look like a repeat of the first, which is the one
            // contradiction pinned in `two-agents-one-screen` (rounds 229-230).
            let carried = before.contains(&base);
            appeared.insert(base);
            component.source = if carried {
                Provenance::Carried
            } else {
                Provenance::Seen
            };
        }
        if std::env::var("UI_LM_DEBUG_APPEARED").is_ok() {
            eprintln!(
                "appeared: {} carried over, {} component(s) marked, {} now",
                before.len(),
                page.create_surface.components.len().saturating_sub(1),
                appeared.len()
            );
        }
        promote_tables(&mut page.create_surface.components);
        described.push(page);
    }
    described
}

/// Builds the page a frame describes.
fn page_with(frame: &Frame, surface_id: &str, appeared: &mut HashSet<String>) -> Envelope {
    let grid = decode_grid(&frame.runs, frame.rows, frame.cols);
    let lines: Vec<String> = grid
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| cell.ch)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect();
    // Styling is read over the same width the text was trimmed to, so a span can
    // never point past the end of the line it belongs to.
    let spans: Vec<Vec<InlineSpan>> = grid
        .iter()
        .zip(&lines)
        .map(|(row, line)| spans_of(row, line.chars().count()))
        .collect();
    page_from_lines(lines, spans, surface_id, appeared, true)
}

/// Builds a page from lines and their styling, re-reading a split screen one pane at a time.
///
/// The re-read applies only when a pane holds **something structured** — a meter, a tool call, a
/// reasoning line, a diff. Panes of plain text are already right, and re-reading them moved every
/// row of four vim and tmux recordings out of place. The condition is chosen from the measured
/// component counts of every split recording on this machine.
fn page_from_lines(
    lines: Vec<String>,
    spans: Vec<Vec<InlineSpan>>,
    surface_id: &str,
    appeared: &mut HashSet<String>,
    allow_split: bool,
) -> Envelope {
    let mut components = vec![Component {
        id: ROOT_ID.to_owned(),
        component: "Column".to_owned(),
        source: Provenance::Seen,
        body: Body::Column {
            children: Vec::new(),
        },
    }];
    let mut children = Vec::new();
    // Every id on the page must be unique, because a consumer keys by id.
    let mut taken: std::collections::HashSet<String> = Default::default();
    // Which children share the screen side by side. Filled only when the screen is split, so a
    // consumer never has to infer panes from two components that happen to claim every row.
    let mut panes: Vec<Vec<String>> = Vec::new();
    for (first, last) in blocks(&lines) {
        // A transcript block mixes prose with tool lines, so the block is split at
        // the tool lines: a run of tool lines is one `ToolCall`, and a run of
        // anything else is one `Block`. Keeping them together would leave the tool
        // calls buried inside a paragraph, which is the opposite of the structure a
        // page is for.
        for segment in segments(&lines, first, last) {
            let text = &lines[segment.first..segment.last];
            let segment_spans = spans[segment.first..segment.last].to_vec();
            let rows = [
                u16::try_from(segment.first).unwrap_or(u16::MAX),
                u16::try_from(segment.last).unwrap_or(u16::MAX),
            ];
            // Provenance is tracked by the *base* id: a suffix exists only because two blocks on the
            // same page read alike, and whether that happens can change between frames. Tracking the
            // suffixed id made a block look new whenever the page's shape shifted — three carried
            // components became contradictions the moment ids were made unique.
            let base = block_id(text);
            let id = unique_id(base.clone(), &mut taken);
            children.push(id.clone());
            // `insert` is the whole provenance rule: the first frame to show this
            // content read it from the cells, every later one carried it forward.
            let first_time = appeared.insert(base.clone());
            let source = if first_time {
                Provenance::Seen
            } else {
                Provenance::Carried
            };
            // Why a component is `carried` is a question the caller cannot answer from the page: the answer is this
            // set, and what it remembered. Printed only when asked, because the checker spent two rounds guessing at
            // the observer instead of looking here (rounds 181 and 182).
            if std::env::var("UI_LM_DEBUG_CARRIED").is_ok() && !first_time {
                let head: String = text.join("\n").chars().take(56).collect();
                eprintln!("carried {base} rows {rows:?}: {:?}", head);
            }
            let (component, body) = if segment.tool {
                let calls = tool_calls(text);
                // A collapsed reasoning line is the catalogue's `Thought`, not a tool
                // call: the application says `♦ Thought for 3.0s` and nothing else.
                match calls.as_slice() {
                    [only] if is_thought_word(&only.tool) => (
                        "Thought".to_owned(),
                        Body::Thought {
                            rows,
                            text: only.text.trim_end().to_owned(),
                            seconds: thought_seconds(&only.text),
                        },
                    ),
                    _ => ("ToolCall".to_owned(), Body::ToolCall { rows, calls }),
                }
            } else if let Some(meter) = as_meter(text) {
                (
                    "Meter".to_owned(),
                    Body::Meter {
                        rows,
                        used: meter.used,
                        limit: meter.limit,
                        fraction: meter.fraction,
                        label: meter.label,
                        text: meter.text,
                    },
                )
            } else if let Some(diff) = as_diff(text, &segment_spans) {
                ("Diff".to_owned(), Body::Diff { rows, lines: diff })
            } else if let Some((columns, cells)) = as_table_disabled(text) {
                (
                    "Table".to_owned(),
                    Body::Table {
                        rows,
                        columns,
                        cells,
                        lines: text.to_vec(),
                    },
                )
            } else if let Some(title) = as_frame(text, (segment.first, segment.last), lines.len()) {
                // A floating window, ADR 0006. Its lines are the rows as drawn, so the round trip places
                // them back onto the screen without a renderer of its own.
                (
                    "Frame".to_owned(),
                    Body::Frame {
                        title,
                        rows,
                        lines: text.to_vec(),
                    },
                )
            } else {
                (
                    "Block".to_owned(),
                    Body::Block {
                        role: role_of(text).to_owned(),
                        rows,
                        lines: text.to_vec(),
                        spans: segment_spans,
                        tabs: tabs_of(text),
                        shortcuts: shortcuts_of(text),
                        properties: properties_of(text),
                    },
                )
            };
            components.push(Component {
                id,
                component,
                source,
                body,
            });
        }
    }
    // The root's children are only known once every block has been walked.
    if let Some(Body::Column {
        children: root_children,
    }) = components.first_mut().map(|component| &mut component.body)
    {
        *root_children = children;
    }

    // A full-screen application that splits its window is one opaque block to everything
    // above: `vim` with two panes read as a single block of thirty rows — a wall of text
    // rather than a description of two panes. When the screen is exactly that (one block, no
    // box borders, a column of `|` or `│` down most of it), it is split into panes instead.
    //
    // Narrow on purpose: a drawing with box borders is left alone, because every panel this
    // project already describes carries two such columns and would be torn in half. That is
    // the tree-branch mistake, refused this time before it cost a hundred frames.
    if std::env::var_os("UI_LM_TRACE").is_some() {
        eprintln!(
            "trace: reader {} line(s), {} component(s) before the split branch, divider={}",
            lines.len(),
            components.len(),
            as_panes(&lines).is_some()
        );
    }
    if components.len() == 2 {
        if let Some((left, right, column)) = as_panes(&lines) {
            let first_id = block_id(&left);
            let second_id = block_id(&right);
            if first_id != second_id {
                // Panes carry provenance like every other component. Building them with
                // `Seen` unconditionally made three identical frames of a split screen claim
                // they had each been read from the cells — two contradictions in one
                // session, found by `provenance`, invisible in the score.
                let first_source = if appeared.insert(first_id.clone()) {
                    Provenance::Seen
                } else {
                    Provenance::Carried
                };
                let second_source = if appeared.insert(second_id.clone()) {
                    Provenance::Seen
                } else {
                    Provenance::Carried
                };
                let left_spans: Vec<Vec<InlineSpan>> = spans
                    .iter()
                    .map(|row| pane_spans(row, 0, column + 1))
                    .collect();
                let right_spans: Vec<Vec<InlineSpan>> = spans
                    .iter()
                    .map(|row| pane_spans(row, column + 1, usize::MAX))
                    .collect();
                let pane = |id: String,
                            lines: Vec<String>,
                            source: Provenance,
                            spans: Vec<Vec<InlineSpan>>| Component {
                    id,
                    component: "Block".to_owned(),
                    source,
                    body: Body::Block {
                        role: "pane".to_owned(),
                        rows: [0, u16::try_from(lines.len()).unwrap_or(u16::MAX)],
                        tabs: Vec::new(),
                        shortcuts: Vec::new(),
                        properties: Vec::new(),
                        spans,
                        lines,
                    },
                };
                components = vec![
                    Component {
                        id: ROOT_ID.to_owned(),
                        component: "Column".to_owned(),
                        source: Provenance::Seen,
                        body: Body::Column {
                            children: vec![first_id.clone(), second_id.clone()],
                        },
                    },
                    pane(first_id, left, first_source, left_spans),
                    pane(second_id, right, second_source, right_spans),
                ];
                panes = vec![
                    vec![components[1].id.clone()],
                    vec![components[2].id.clone()],
                ];
            }
        }
    }

    // A split screen whose panes hold something structured is read one pane at a time: reading it
    // as one flow puts an agent's meter and tool calls in the same list as the shell beside it.
    // Panes of plain text are already handled above and must not be re-read.
    // The decision is the **line-based** gate, the same function the label path calls, so the two
    // cannot disagree about which screens are split. Keying it on this path's own components
    // instead (`any kind that is not Block`) meant the reader split screens the label path did not,
    // on exactly the frames where one found a tool line the other did not.
    if allow_split && panes_hold_structure(&lines) {
        if let Some((left, right, column)) = as_panes(&lines) {
            let left_spans: Vec<Vec<InlineSpan>> = spans
                .iter()
                .map(|row| pane_spans(row, 0, column + 1))
                .collect();
            let right_spans: Vec<Vec<InlineSpan>> = spans
                .iter()
                .map(|row| pane_spans(row, column + 1, usize::MAX))
                .collect();
            let left_page = page_from_lines(left, left_spans, surface_id, appeared, false);
            let right_page = page_from_lines(right, right_spans, surface_id, appeared, false);
            let mut left_parts: Vec<Component> = left_page.create_surface.components;
            let mut right_parts: Vec<Component> = right_page.create_surface.components;
            left_parts.remove(0);
            right_parts.remove(0);
            if !left_parts.is_empty() && !right_parts.is_empty() {
                let left_ids: Vec<String> = left_parts.iter().map(|part| part.id.clone()).collect();
                // Two panes can hold components with identical text, and an id comes from that text — so the
                // merge was the one place ids could still collide, on both builders. The audit found it the
                // moment it was pointed at model pages: three ids repeated twice on one recording.
                let mut taken_ids: std::collections::HashSet<String> =
                    left_parts.iter().map(|part| part.id.clone()).collect();
                for part in &mut right_parts {
                    part.id = crate::unique_id(part.id.clone(), &mut taken_ids);
                }
                let right_ids: Vec<String> =
                    right_parts.iter().map(|part| part.id.clone()).collect();
                let all: Vec<String> = left_ids.iter().chain(&right_ids).cloned().collect();
                let mut merged = vec![Component {
                    id: ROOT_ID.to_owned(),
                    component: "Column".to_owned(),
                    source: Provenance::Seen,
                    body: Body::Column { children: all },
                }];
                merged.extend(left_parts);
                merged.extend(right_parts);
                return Envelope {
                    version: ENVELOPE_VERSION.to_owned(),
                    create_surface: Surface {
                        model: None,
                        surface_id: surface_id.to_owned(),
                        catalog_id: CATALOGUE_ID.to_owned(),
                        root: ROOT_ID.to_owned(),
                        components: merged,
                        panes: vec![left_ids, right_ids],
                    },
                };
            }
        }
    }

    Envelope {
        version: ENVELOPE_VERSION.to_owned(),
        create_surface: Surface {
            model: None,
            surface_id: surface_id.to_owned(),
            catalog_id: CATALOGUE_ID.to_owned(),
            root: ROOT_ID.to_owned(),
            components,
            panes,
        },
    }
}

/// Two panes of a split screen, when the screen is one.
///
/// A pane boundary is a column of `|` or `│` that most rows share and that is neither the
/// first nor the last thing on the row. A drawing with box borders is refused outright: the
/// panels this project already describes are drawn with two such columns, and splitting them
/// would undo work already measured.
/// The part of a row's styling that falls inside one pane.
fn pane_spans(row: &[InlineSpan], from: usize, to: usize) -> Vec<InlineSpan> {
    row.iter()
        .filter_map(|span| {
            let start = usize::from(span.start).max(from);
            let end = usize::from(span.end).min(to);
            (start < end).then(|| InlineSpan {
                start: u16::try_from(start - from).unwrap_or(u16::MAX),
                end: u16::try_from(end - from).unwrap_or(u16::MAX),
                style: span.style.clone(),
            })
        })
        .collect()
}
/// Whether either side of a split screen holds a meter or a diff.
///
/// Measured on every split recording here: **no plain vim or tmux split holds a single meter or
/// diff row**, while the agent-in-a-pane screen holds fifteen meters. Tool calls are deliberately
/// not part of the test — the detector that finds them also fires on a pane of text, which split
/// four recordings that were already correct.
pub fn panes_hold_structure(lines: &[String]) -> bool {
    let Some((left, right, _column)) = as_panes(lines) else {
        return false;
    };
    let structured = |pane: &[String]| -> bool {
        let unstyled = vec![Vec::new(); pane.len()];
        as_diff(pane, &unstyled).is_some()
            || pane
                .iter()
                .any(|line| as_meter(std::slice::from_ref(line)).is_some())
    };
    structured(&left) || structured(&right)
}

/// The two sides of a split screen, for a caller that has to feed them to something one at a time.
///
/// A model labels one row at a time, and on a split screen **a row holds two panes**: the same row
/// can be a meter on the left and a path on the right. One label per row cannot describe that, which
/// is why a paned screen has to be judged pane by pane.
pub fn split_panes(lines: &[String]) -> Option<(Vec<String>, Vec<String>)> {
    as_panes(lines).map(|(left, right, _column)| (left, right))
}
/// An id nothing else on this page has taken.
///
/// Ids come from a component's own text, so two blocks that read alike — the same table header
/// repeated, the same line in two panes — collide, and a consumer keyed by id silently loses one.
/// The audit found exactly that on one recording: two components sharing `block-ed7f9f15d27bb56a`.
fn unique_id(base: String, taken: &mut std::collections::HashSet<String>) -> String {
    if taken.insert(base.clone()) {
        return base;
    }
    for n in 2.. {
        let candidate = format!("{base}-{n}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("the loop above returns on the first free suffix")
}

pub(crate) fn as_panes(lines: &[String]) -> Option<(Vec<String>, Vec<String>, usize)> {
    if lines.len() < 8 {
        return None;
    }
    // A framed panel used to be refused outright, because its border can be the column with the
    // most hits. The measured table for an agent running in one pane of a split says otherwise:
    // the real divider held 29 of 30 rows and every box border held one, so the corner rule was
    // refusing a screen whose split was never ambiguous. The panel case is left to the hit
    // threshold, and the guard tests that came with it.
    let width = lines.iter().map(|line| line.chars().count()).max()?;
    let mut best: Option<(usize, usize)> = None;
    for column in 1..width.saturating_sub(1) {
        let hits = lines
            .iter()
            .filter(|line| {
                line.chars().nth(column) == Some('|') || line.chars().nth(column) == Some('│')
            })
            .count();
        // A divider separates two things; a box border belongs to the box. The hit count alone cannot tell
        // them apart — a centred whiptail dialog draws a bar down both sides of one box, and its left border was
        // taken for a divider, cutting the dialog in half.
        //
        // What distinguishes them is whether the bar is **matched**: the rows holding a bar at this column also
        // hold a bar further right on the same row, which is a box. A divider's rows hold nothing else. Two earlier
        // attempts are recorded here because both looked right and each broke a real screen: requiring content on
        // both sides declined the tmux fixture (a split of two empty prompts is still a split), and refusing a
        // column that holds a corner declined `grok-help-frame6` (a corner can sit in a divider's column).
        let bar_rows: Vec<&String> = lines
            .iter()
            .filter(|line| matches!(line.chars().nth(column), Some('|') | Some('\u{2502}')))
            .collect();
        let matched = bar_rows
            .iter()
            .filter(|line| {
                line.chars()
                    .skip(column + 1)
                    .any(|glyph| glyph == '|' || glyph == '\u{2502}')
            })
            .count();
        let is_a_box_border = matched * 10 >= bar_rows.len() * 8;
        if hits * 10 >= lines.len() * 6
            && !is_a_box_border
            && best.is_none_or(|(_, most)| hits > most)
        {
            best = Some((column, hits));
        }
    }
    let (column, _) = best?;
    // The left pane keeps its width, padding included. Trimming it is what broke the round
    // trip on split screens: the content all came back, every row shifted left, and the
    // measurement fell from 100% to 32.6% — the pane's width is part of what it says.
    let left: Vec<String> = lines
        .iter()
        .map(|line| {
            let mut pane: String = line.chars().take(column + 1).collect();
            let width = pane.chars().count();
            if width < column + 1 {
                pane.push_str(&" ".repeat(column + 1 - width));
            }
            pane
        })
        .collect();
    let right: Vec<String> = lines
        .iter()
        .map(|line| line.chars().skip(column + 1).collect::<String>())
        .collect();
    Some((left, right, column))
}
/// Copies the styling a reader observed onto a page that was judged somewhere else.
///
/// The division this project states everywhere — judgement from the model, construction from
/// the code that watched the screen — breaks if the styling does not travel with it. A model
/// page carried no spans at all: measured over a training batch, 6,303 from the reader
/// against 0 from the model, so everything the model described would have rendered in one
/// colour. This function is in the page crate because every path that judges a page needs it:
/// the CLI, the HTML renderer and the live viewer.
pub fn graft_spans(page: &mut Envelope, reader: &Envelope) {
    // Styling is copied by **text** first, because text is the one thing the two pages agree on:
    // they are built from the same screen and, where they agree at all, they agree on the words.
    // Copies keyed by row or by id failed inside panes — rows count from a pane's top, and a pane
    // that holds components gets ids from content the two paths can derive differently — and the
    // cost was a handful of spans on the wrong component.
    let mut matched: std::collections::HashSet<String> = Default::default();
    for component in &mut page.create_surface.components {
        let text = component_text(&component.body);
        if text.is_empty() {
            continue;
        }
        let Some(theirs) = reader
            .create_surface
            .components
            .iter()
            .find(|candidate| component_text(&candidate.body) == text)
        else {
            continue;
        };
        match (&theirs.body, &mut component.body) {
            (Body::Block { spans: from, .. }, Body::Block { spans: to, .. }) => {
                *to = from.clone();
            }
            (Body::Diff { lines: from, .. }, Body::Diff { lines: to, .. }) => {
                for (mine, their) in to.iter_mut().zip(from) {
                    mine.spans = their.spans.clone();
                }
            }
            _ => continue,
        }
        matched.insert(component.id.clone());
    }
    let mut by_row: std::collections::HashMap<usize, Vec<InlineSpan>> = Default::default();
    for component in &reader.create_surface.components {
        let (rows, spans) = match &component.body {
            Body::Block { rows, spans, .. } => (*rows, spans.clone()),
            Body::Diff { rows, lines } => (
                *rows,
                lines
                    .iter()
                    .map(|line| line.spans.clone())
                    .collect::<Vec<_>>(),
            ),
            _ => continue,
        };
        for (offset, line_spans) in spans.into_iter().enumerate() {
            by_row.insert(rows[0] as usize + offset, line_spans);
        }
    }
    // Two panes claim the same rows, so the row-keyed copy below cannot tell them apart — it gave
    // one pane the other's styling. Panes share ids with their reader counterparts because both
    // pages derive the id from the pane's own text, so they are copied by id and skipped below.
    for component in &mut page.create_surface.components {
        let pane_id = match &component.body {
            Body::Block { role, .. } if role == "pane" => component.id.clone(),
            _ => continue,
        };
        let theirs = reader
            .create_surface
            .components
            .iter()
            .find(|candidate| candidate.id == pane_id)
            .and_then(|candidate| match &candidate.body {
                Body::Block { spans, .. } => Some(spans.clone()),
                _ => None,
            });
        if let (Some(theirs), Body::Block { spans, .. }) = (theirs, &mut component.body) {
            *spans = theirs;
        }
    }
    for component in &mut page.create_surface.components {
        if let Body::Diff { rows, lines, .. } = &mut component.body {
            let first = rows[0] as usize;
            for (offset, line) in lines.iter_mut().enumerate() {
                line.spans = by_row.get(&(first + offset)).cloned().unwrap_or_default();
            }
            continue;
        }
        if let Body::Block {
            role,
            rows,
            spans,
            lines,
            ..
        } = &mut component.body
        {
            // Text matching above already styled whatever both pages describe the same way. The row
            // map is keyed by the screen's rows, which inside a pane count from that pane's top, so
            // it can only put styling where it does not belong.
            if role == "pane"
                || !page.create_surface.panes.is_empty()
                || matched.contains(&component.id)
            {
                continue;
            }
            let first = rows[0] as usize;
            *spans = (0..lines.len())
                .map(|offset| by_row.get(&(first + offset)).cloned().unwrap_or_default())
                .collect();
        }
    }
}
/// The lines of a block read as a diff, or `None` when the block is not one.
///
/// A diff is recognised by carrying **both** a `+` line and a `-` line: those are
/// the prefixes the application draws for an addition and a deletion, whatever
/// theme it is running. Requiring the pair is what keeps a bulleted list — which has
/// `-` lines and no `+` lines — from being described as an edit that removes content
/// nobody removed. A diff that only adds lines is therefore reported as a `Block`,
/// which is the conservative direction: a plain block is never wrong, only less
/// specific.
fn as_diff(lines: &[String], spans: &[Vec<InlineSpan>]) -> Option<Vec<DiffLine>> {
    let kinds: Vec<&str> = lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with('+') {
                "add"
            } else if trimmed.starts_with('-') {
                "remove"
            } else {
                "context"
            }
        })
        .collect();
    let adds = kinds.iter().filter(|kind| **kind == "add").count();
    let removes = kinds.iter().filter(|kind| **kind == "remove").count();
    if adds == 0 || removes == 0 {
        return None;
    }
    Some(
        lines
            .iter()
            .zip(spans)
            .zip(&kinds)
            .map(|((text, spans), kind)| DiffLine {
                kind: (*kind).to_owned(),
                text: text.clone(),
                spans: spans.clone(),
            })
            .collect(),
    )
}

/// A stretch of a transcript block that is one thing.
struct Segment {
    /// First row of the stretch.
    first: usize,
    /// One past its last row.
    last: usize,
    /// True when every line in it is a tool line.
    tool: bool,
    /// True when the stretch is a bordered box: a panel, or the composer.
    boxed: bool,
}

/// Splits one block into the things it holds.
///
/// A block is a run of non-blank rows, and a run of non-blank rows can hold several
/// things: prose, tool lines, and a bordered box. A recorded `/help` overlay made this
/// concrete — the panel and the composer beneath it touch, so they arrived as one block
/// of thirty-three lines and the whole thing was described as a composer. Splitting at
/// the borders is what makes the panel a panel and the composer a composer.
fn segments(lines: &[String], first: usize, last: usize) -> Vec<Segment> {
    if first >= last {
        return Vec::new();
    }
    let mut found: Vec<Segment> = Vec::new();
    let mut inside_box = false;
    // A meter is one row and ends there: without this the rows below it join its
    // stretch, and the page claims seven rows for a meter that fills one — which is
    // what the audit reported 151 times on one recording.
    let mut last_was_meter = false;
    for (row, line) in lines.iter().enumerate().take(last).skip(first) {
        let was_meter = last_was_meter;
        last_was_meter = false;
        let opens = opens_box(line);
        let closes = closes_box(line);
        let tool = is_tool_line(line);
        // A row that is a use-and-limit is its own thing, even inside a paragraph. The model
        // called one a `Meter` while the reader kept it inside the seven rows around it, and that
        // single boundary was two points on the only recording with a meter in a pane.
        if !tool && as_meter(std::slice::from_ref(line)).is_some() {
            found.push(Segment {
                first: row,
                last: row + 1,
                tool: false,
                boxed: false,
            });
            last_was_meter = true;
            continue;
        }

        // A box that opens ends whatever stretch was running, and the box takes its own
        // first line; a box that closes ends its own stretch after the line.
        // Any newly opening box starts its own stretch, even when one is already open:
        // an overlay drawn over a panel can have its bottom border scrolled off, and the
        // composer below it is a different thing regardless. A recorded `/help` screen
        // is exactly that case.
        if opens {
            inside_box = true;
            found.push(Segment {
                first: row,
                last: row + 1,
                tool: false,
                boxed: true,
            });
            continue;
        }
        if inside_box {
            if let Some(current) = found.last_mut() {
                current.last = row + 1;
            }
            if closes {
                inside_box = false;
            }
            continue;
        }
        if closes && !inside_box {
            // A closing border whose opening is above the frame still belongs to the panel above it:
            // that row is drawn as part of the same panel (`│ … │`), and splitting it off gave Freebuff's
            // status panel a block of its own — 22 components on one recording, and a page that said a
            // border was content. Grok's panels always show their top border, so nothing here ever
            // asked the question before.
            if let Some(current) = found.last_mut() {
                let above_is_panel = lines
                    .get(row.saturating_sub(1))
                    .is_some_and(|previous| previous.trim_start().starts_with('│'));
                // A tree branch also starts with `└` — `└── crates/` — and joining those to the row
                // above cost `cargo-tree` 6.7 points. A border closes with a corner and carries no
                // text after it; a branch carries a name.
                let is_border = line.trim_end().ends_with(['┘', '╯']);
                if current.last == row && above_is_panel && is_border {
                    current.last = row + 1;
                    current.boxed = true;
                    continue;
                }
            }
            // A closing border with no opening: its own stretch, so the shape is kept.
            found.push(Segment {
                first: row,
                last: row + 1,
                tool: false,
                boxed: true,
            });
            continue;
        }
        // Outside any box: extend the last stretch when it is the same kind, else start
        // a new one.
        match found.last_mut() {
            Some(current) if !current.boxed && current.tool == tool && !was_meter => {
                current.last = row + 1
            }
            _ => found.push(Segment {
                first: row,
                last: row + 1,
                tool,
                boxed: false,
            }),
        }
    }
    found
}

/// Whether a line opens a bordered box.
pub(crate) fn opens_box(line: &str) -> bool {
    // ╔ counts anywhere on the line: vim's popup_create draws its window over the buffer, so the
    // border sits at the window's left edge rather than the screen's. ADR 0006, and the corpus draws
    // that glyph in exactly one recording.
    line.trim_start().starts_with(['╭', '┌']) || line.contains('╔')
}

/// Whether a line closes a bordered box.
pub(crate) fn closes_box(line: &str) -> bool {
    let trimmed = undecorated(line).trim_start();
    // A tree branch starts the same way and closes nothing, so a border must also end in a corner —
    // after the scrollbar column is stripped, or a panel that ends `╯  █` stops being a panel.
    trimmed.starts_with(['╰', '└']) && trimmed.ends_with(['╯', '┘', '╝']) || line.contains('╚')
}

/// The line without the block glyphs a terminal draws in its last column.
///
/// A border arrives as `╰────╯  █` and a heading as `• Thinking … ▄`. Decoration is not speech: both rules
/// strip it before deciding. The first version of the border rule forgot, and an advertisement panel with a
/// scrollbar stopped being a panel — the reader swallowed the rest of the screen into one block.
pub(crate) fn undecorated(line: &str) -> &str {
    line.trim_end_matches(|glyph: char| {
        glyph.is_whitespace()
            || matches!(
                glyph,
                '▄' | '█' | '▀' | '░' | '▒' | '▓' | '│' | '┃' | '▏' | '▕'
            )
    })
}

/// Whether a tool word names reasoning rather than an action.
///
/// Grok writes `♦ Thought for 3.0s`; Freebuff writes `• Thinking`. Both are the catalogue's `Thought`,
/// and the reader and the label path must agree about that — they did not, and three Freebuff
/// recordings produced no thought at all while the label path recognised them.
pub(crate) fn is_thought_word(tool: &str) -> bool {
    tool.eq_ignore_ascii_case("thought") || tool.eq_ignore_ascii_case("thinking")
}
/// The words measured after a bullet when the row is a tool call.
///
/// Freebuff's 371 bullet rows spell exactly six verbs; Codex adds five more. Every other bullet the corpus holds
/// is prose - `The first line is`, `I'm switching`, `Working (7s ...)`, `Bash shell failed` - and a capital letter
/// cannot tell them apart. The diamond is not in this list because it is unconditional: Grok marks a tool with
/// `♦` and prose with nothing (ADR 0011).
const TOOL_VERBS: [&str; 11] = [
    "Read", "Edit", "List", "Create", "Search", "Glob", "Ran", "Explored", "Exited", "Edited",
    "Added",
];

/// Whether a line is a tool line.
///
/// The diamond always is. A bullet is one only when the word after it is a measured tool verb, or names
/// reasoning (`• Thinking`, which the Thought rule takes next). The reader and the label path ask this one
/// function, so a row cannot be a tool call in one builder and prose in the other.
pub(crate) fn is_tool_line(line: &str) -> bool {
    let Some((marker, rest)) = tool_marker(line) else {
        return false;
    };
    if marker == TOOL_GLYPH_TEXT {
        return true;
    }
    let word: String = rest
        .trim_start()
        .chars()
        .take_while(|character| character.is_alphabetic())
        .collect();
    TOOL_VERBS.contains(&word.as_str()) || is_thought_word(&word)
}

/// The glyph that marks a tool row, and the text after it — for either application seen so far.
///
/// Grok draws `♦ Read notes.txt`. Freebuff draws `• Read notes.txt`, and the same bullet introduces a
/// reasoning row: `• Thinking`. The glyph alone is not enough to decide, because prose also uses a
/// bullet — so a bullet counts only when the word after it starts with a capital letter, which is how
/// both applications spell a tool name and how neither spells a list item.
pub(crate) fn tool_marker(line: &str) -> Option<(&'static str, &str)> {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix(TOOL_GLYPH) {
        return Some((TOOL_GLYPH_TEXT, rest));
    }
    let rest = trimmed.strip_prefix(TOOL_BULLET)?;
    let after = rest.trim_start();
    let first = after.chars().next()?;
    first.is_uppercase().then_some((TOOL_BULLET_TEXT, rest))
}

/// The tool calls a run of tool lines describes.
fn tool_calls(lines: &[String]) -> Vec<ToolCallLine> {
    lines.iter().map(|line| parse_tool_line(line)).collect()
}

/// Reads one tool line: `♦ Edited notes.txt, explored 1 file +1 -1`.
///
/// The shape is taken from recorded screens rather than from documentation, so it is
/// read leniently: a line with no tool word, or no counts, still becomes a call with
/// whatever was there.
///
/// `text` keeps the line exactly as drawn, leading indent included: rendering a page
/// back to a screen has to put the glyph where the application put it, and trimming
/// here would silently move it to the margin.
fn parse_tool_line(line: &str) -> ToolCallLine {
    // The marker is whatever `tool_marker` recognises, so the parse cannot know one glyph while the
    // decision knows two: stripping only the diamond made Freebuff's `• Thinking` a tool named `•`.
    let body = match tool_marker(line) {
        Some((_, rest)) => rest.trim_start(),
        None => line.trim_start(),
    };
    let (tool, rest) = match body.find(' ') {
        Some(space) => (&body[..space], body[space + 1..].trim_start()),
        None => (body, ""),
    };
    let target = target_of(rest);
    ToolCallLine {
        status: "done".to_owned(),
        tool: tool.to_owned(),
        target: (!target.is_empty()).then(|| target.to_owned()),
        added: count_after(rest, '+'),
        removed: count_after(rest, '-'),
        text: line.to_owned(),
    }
}

/// The target a tool line names: `notes.txt` out of `notes.txt, explored 1 file`.
///
/// A terminal row runs to the edge of the screen, so the rest of a tool line holds
/// padding and whatever the application draws in its gutter — a scrollbar, a
/// timestamp. Two or more spaces separate one column from another and a comma
/// separates the target from the sentence after it, so the target ends at whichever
/// comes first. Without this a real frame yields `notes.txt` followed by forty spaces
/// and the scrollbar glyph, which was the first thing a captured screen proved.
fn target_of(rest: &str) -> &str {
    let mut end = rest.len();
    let mut spaces = 0;
    for (index, character) in rest.char_indices() {
        if character == ',' {
            end = end.min(index);
            break;
        }
        if character == ' ' {
            spaces += 1;
            if spaces == 2 {
                end = end.min(index.saturating_sub(1));
                break;
            }
        } else {
            spaces = 0;
        }
    }
    rest[..end].trim()
}

/// The number in `<sign><digits>`, when the text holds one.
///
/// The sign must not follow a word character, so `explored 1 file` cannot contribute
/// a negative count and `a-b` is not read as `-b`.
fn count_after(text: &str, sign: char) -> Option<u32> {
    let characters: Vec<char> = text.chars().collect();
    for index in 0..characters.len().saturating_sub(1) {
        if characters[index] != sign || !characters[index + 1].is_ascii_digit() {
            continue;
        }
        if index > 0 && characters[index - 1].is_alphanumeric() {
            continue;
        }
        let digits: String = characters[index + 1..]
            .iter()
            .take_while(|character| character.is_ascii_digit())
            .collect();
        if let Ok(count) = digits.parse() {
            return Some(count);
        }
    }
    None
}

/// The parts of a meter, before it is placed on rows.
struct MeterParts {
    /// How much has been used, as drawn.
    used: String,
    /// What it is measured against, as drawn.
    limit: String,
    /// `used / limit`, when both sides are numbers.
    fraction: Option<f64>,
    /// What the meter is about, when the line names it.
    label: Option<String>,
    /// The whole line as drawn.
    text: String,
}

/// Reads a line as a quantity against a limit, or `None` when it is not one.
///
/// The shape is `<number> / <number>` among the line's whitespace-separated words,
/// which is what a real frame draws: `1.3K / 500K │ [Dashboard]`. Requiring both
/// neighbours of the `/` to be numbers is what keeps prose and paths out — a path
/// containing a slash has a word, not a number, on each side of it.
/// The title of a floating window, when a run is drawn as one.
///
/// ADR 0006: a box drawn with heavy rules — `╔` on its first row, `╚` and `╝` on its last — is a window over
/// the page rather than beside it. The corpus draws those glyphs in exactly one recording, and a rule written
/// wider than the shape it was learnt from has cost this project points four times running.
fn as_frame(lines: &[String], at: (usize, usize), total: usize) -> Option<String> {
    // A window has content between its rules: a two-row top-and-bottom is a divider drawing, not a box.
    if lines.len() < 3 {
        return None;
    }
    let first = lines.first()?;
    let bottom = lines.last()?;
    // Shape one, from vim: a box ruled with heavy lines, whose border sits at the window's own left edge.
    if let (Some(start), Some(end)) = (first.find('╔'), first.find('╗')) {
        if end > start && bottom.contains('╚') && bottom.contains('╝') {
            let title = first[start + '╔'.len_utf8()..end].trim_matches('═').trim();
            return Some(title.to_owned());
        }
    }
    // Shape two, from whiptail: a centred box ruled with single lines and its title set into the top border.
    // Narrow on purpose — it must be indented, must not reach the last column, and must carry a title. A
    // full-width sheet (Freebuff's survey, docked at the bottom) fails the first test, and an indented panel
    // with no title fails the last.
    let open = first.find('┌')?;
    if open == 0 {
        return None;
    }
    // Columns are counted in characters, not bytes: the border is three bytes wide in UTF-8, and two rows whose
    // prefixes hold different multibyte text would compare unequal even when their borders line up on the screen.
    let open_column = first[..open].chars().count();
    let close = open + first[open..].find('┐')?;
    let close_column = first[..close].chars().count();
    // "Centred" is measured by alignment, not by width: a row is right-trimmed, so "does it reach the last
    // column" cannot be asked of it. The box's bottom must start in the same column its top does, and that
    // column must not be zero — which is what tells a floating window from a panel docked to the edge.
    let foot = bottom.find('└')?;
    let foot_column = bottom[..foot].chars().count();
    if foot_column != open_column || !bottom.contains('┘') {
        return None;
    }
    // The corners are not part of the border text: start after `┌` and end before `┐`.
    let border = &first[open + '┌'.len_utf8()..close];
    if let (Some(title_start), Some(title_end)) = (border.find('┤'), border.find('├')) {
        if title_end > title_start {
            let title = border[title_start + '┤'.len_utf8()..title_end].trim();
            if !title.is_empty() {
                return Some(title.to_owned());
            }
        }
    }
    // A box whose top border carries an internal column - `┌────┬────┐` - is a table drawn inside a border, not a
    // window over the page. `unseen-listing` draws one, and the caption rule's first version read the `┬` as a title.
    if border.contains('┬') || border.contains('┼') {
        return None;
    }
    // A title drawn into the border without whiptail's delimiters: tmux writes `┌─Title Here────┐`, where the caption
    // is the run between the rules. Every box-drawing character is border, not text; a border that is all drawing
    // leaves nothing, which is the untitled shape below.
    let caption: String = border
        .chars()
        .filter(|c| !(0x2500..=0x257F).contains(&(*c as u32)))
        .collect();
    let caption = caption.trim();
    if !caption.is_empty() {
        return Some(caption.to_owned());
    }
    // The measured rule asks for a *box*, not a pair of horizontal rules: every row between the top and bottom
    // carries the two vertical borders in the same columns. Columns are counted in characters, not bytes, because the
    // border itself is three bytes wide in UTF-8.
    for row in &lines[1..lines.len().saturating_sub(1)] {
        let chars: Vec<char> = row.chars().collect();
        if chars.get(open_column) != Some(&'│') || chars.get(close_column) != Some(&'│') {
            return None;
        }
    }
    // Shape three, ADR 0006 extended: an untitled light box **centred in the screen**. tmux's `display-popup`
    // draws one, and with no title in the border shapes one and two both refuse it.
    //
    // The title used to be the whole discriminator against Freebuff's boxed panels inside transcripts. Dropping it
    // and keeping only the box geometry promoted 642 blocks in 24 sessions, all of them panels. Centring is the
    // measured difference: over the corpus, **8 boxes are centred within two rows of the screen's middle, and every
    // one is a floating window** - vim and tmux popups, whiptail dialogs - while none of the 642 panels is (rounds
    // 175-176, `scripts/measure-frame-centring.py`). The screen's height is all the rule needs, so both builders and
    // the model path can compute it from the same text.
    let top = at.0 as isize;
    let bottom_margin = total as isize - at.1 as isize;
    // A window floats **within** the screen: a box whose top border is the screen's first row, or whose bottom is its
    // last, is docked to the edge, and the untitled shape does not admit it.
    if top <= 0 || bottom_margin <= 0 {
        return None;
    }
    let centred = (top - bottom_margin).abs() <= 2;
    if centred {
        return Some(String::new());
    }
    None
}

fn as_meter(lines: &[String]) -> Option<MeterParts> {
    let line = lines.first()?;
    let words: Vec<&str> = line.split_whitespace().collect();
    // Two shapes, measured before the second was admitted: an application that draws a limit with spaces round the slash
    // (`1 / 4 steps`), and one that draws it in parentheses (`Receiving objects: 100% (15006/15006)`). The corpus holds
    // 8 lines of the second shape and 2,391 bare `N/M` that are almost all dates, so only the parenthesised form is
    // admitted - it costs no calendar and buys every progress counter git draws (round 98).
    let (used, limit) = match words.iter().position(|word| *word == "/") {
        Some(slash) => (*words.get(slash.checked_sub(1)?)?, *words.get(slash + 1)?),
        None => {
            let inner = line.split('(').nth(1)?.split(')').next()?;
            let (left, right) = inner.split_once('/')?;
            (left.trim(), right.trim())
        }
    };
    let used_value = number(used)?;
    let limit_value = number(limit)?;
    let label = words
        .iter()
        // Both separators, because which one an application draws depends on the
        // terminal it thinks it is talking to, and a label is worth reading either way.
        .position(|word| *word == "│" || *word == "|")
        .map(|bar| words[bar + 1..].join(" "))
        .filter(|label| !label.is_empty());
    Some(MeterParts {
        used: used.to_owned(),
        limit: limit.to_owned(),
        fraction: (limit_value > 0.0).then(|| used_value / limit_value),
        label,
        text: line.clone(),
    })
}

/// A number as drawn, with the multiplier a suffix stands for.
fn number(word: &str) -> Option<f64> {
    let (digits, multiplier) = match word.chars().last()? {
        'K' => (&word[..word.len() - 1], 1e3),
        'M' => (&word[..word.len() - 1], 1e6),
        'G' => (&word[..word.len() - 1], 1e9),
        _ => (word, 1.0),
    };
    let value: f64 = digits.parse().ok()?;
    Some(value * multiplier)
}

/// The runs of a line that were drawn with a non-default style.
///
/// `width` is how many characters of the row the line kept, so a run is reported
/// against the trimmed text a consumer actually reads.
fn spans_of(row: &[StyledCell], width: usize) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let mut open: Option<(u16, Emphasis)> = None;
    for (col, cell) in row.iter().take(width.min(row.len())).enumerate() {
        let column = u16::try_from(col).unwrap_or(u16::MAX);
        let emphasis = emphasis_of(&cell.style);
        match (open.take(), emphasis) {
            (Some((start, current)), Some(next)) if current == next => {
                open = Some((start, current));
            }
            (Some((start, current)), next) => {
                spans.push(InlineSpan {
                    start,
                    end: column,
                    style: current,
                });
                open = next.map(|next| (column, next));
            }
            (None, Some(next)) => open = Some((column, next)),
            (None, None) => {}
        }
    }
    if let Some((start, style)) = open {
        spans.push(InlineSpan {
            start,
            end: u16::try_from(width).unwrap_or(u16::MAX),
            style,
        });
    }
    spans
}

/// How a cell was drawn, or `None` when it was drawn plainly.
fn emphasis_of(style: &Style) -> Option<Emphasis> {
    let colour = |colour: &Color| match colour {
        Color::Default => None,
        Color::Indexed(index) => Some(format!("indexed:{index}")),
        Color::Rgb(r, g, b) => Some(format!("rgb:{r},{g},{b}")),
    };
    let emphasis = Emphasis {
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        reverse: style.reverse,
        fg: colour(&style.fg),
        bg: colour(&style.bg),
    };
    (emphasis != Emphasis::default()).then_some(emphasis)
}

/// The half-open row ranges of the blocks: runs of rows that are not blank.
fn blocks(lines: &[String]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for (row, line) in lines.iter().enumerate() {
        let blank = line.trim().is_empty();
        match (blank, start) {
            (false, None) => start = Some(row),
            (true, Some(first)) => {
                found.push((first, row));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        found.push((first, lines.len()));
    }
    found
}

/// How long a collapsed reasoning line reports it took, in seconds.
///
/// The line is `♦ Thought for 3.0s`, so the number sits between `for` and `s`. A line
/// without one is still a thought; it simply does not claim a duration.
fn thought_seconds(text: &str) -> Option<f64> {
    let after_for = text.split_once(" for ")?.1;
    let digits: String = after_for
        .trim_start()
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    digits.parse().ok()
}

/// One row of a shortcut list: what it does, and the key that does it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    /// The action, as drawn: `Resume session`.
    pub label: String,
    /// The binding, as drawn: `ctrl+r`.
    pub key: String,
}

/// One named value: a property an information panel reports.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Property {
    /// The name, as drawn: `Model`.
    pub label: String,
    /// The value, as drawn: `Grok 4.7`.
    pub value: String,
}

/// The named values a block reports.
///
/// Two shapes are read, because the same panel uses both: `Model: Grok 4.7` on one line,
/// and a label line `Shell version:` with its value on the line beneath. A label with
/// nothing after it and nothing beneath is not a property — it is a heading or a stub.
fn properties_of(lines: &[String]) -> Vec<Property> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = strip_borders(&lines[index]);
        let trimmed = line.trim();
        if let Some((label, value)) = split_property(trimmed) {
            if !value.is_empty() {
                found.push(Property { label, value });
                index += 1;
                continue;
            }
            // A label on its own line takes the next row as its value, if that row
            // reads as a value rather than as another label.
            if let Some(next) = lines.get(index + 1).map(|next| strip_borders(next)) {
                let next = next.trim();
                // A heading is followed by a list, not by a value: `Commands:` then `build, b    Compile the current package`
                // is two columns of a table. A value is short and has no wide gap of its own (round 35).
                let single_column = !next.contains("   ") && next.chars().count() <= 60;
                if !next.is_empty() && single_column && split_property(next).is_none() {
                    found.push(Property {
                        label,
                        value: next.to_owned(),
                    });
                    index += 2;
                    continue;
                }
            }
        }
        index += 1;
    }
    found
}

/// A line split into a label and a value at its first colon, when it has one.
fn split_property(line: &str) -> Option<(String, String)> {
    let colon = line.find(':')?;
    let label = line[..colon].trim();
    // One character is not a name: `C:\Users\…` is a Windows path, and reading its
    // drive letter as a property called `C` was the first thing a real overlay did.
    if label.chars().count() < 2 || label.chars().count() > 32 || label.contains(':') {
        return None;
    }
    // A label is words; a sentence with a colon in it is prose.
    if label.split_whitespace().count() > 4 {
        return None;
    }
    // A name does not carry a parenthesis: `ui-lm-frames v0.1.0 (C:\Users\...` is a `cargo tree` row whose drive
    // letter looked like a separator, and rows like it made 1,916 properties out of directory listings (round 35).
    if label.contains('(') {
        return None;
    }
    // A run of three spaces is column alignment: `✓       test` is a status cell from `gh run list`, not a name.
    if label.contains("   ") {
        return None;
    }
    // A name begins with a letter or a digit. `* b35c678 fix` is a `git log` row whose subject contains a colon.
    if !label.chars().next().is_some_and(|c| c.is_alphanumeric()) {
        return None;
    }
    let value = line[colon + 1..].trim();
    // A value that begins with a path separator is the rest of a path, not a field value.
    if value.starts_with('\\') || value.starts_with('/') {
        return None;
    }
    Some((label.to_owned(), value.to_owned()))
}

/// Whether the right-hand column of a wide-gap row is a **key binding** rather than a description.
///
/// Stated before measuring (round 31): a binding is at most twelve characters and is one of a single character, a named
/// key (`esc`, `tab`, `enter`) or a `+`-joined combination of modifiers and one character. `git help`'s list of file
/// formats - `format-chunk    Chunk-based file formats` - fails that test and had been read as two shortcuts; the
/// corpus held **2,698** of them before this rule.
fn looks_like_binding(key: &str) -> bool {
    let key = key.trim().to_lowercase();
    if key.is_empty() || key.chars().count() > 12 || key.contains(' ') {
        return false;
    }
    let named = [
        "esc",
        "enter",
        "tab",
        "space",
        "backspace",
        "delete",
        "up",
        "down",
        "left",
        "right",
        "home",
        "end",
    ];
    if named.contains(&key.as_str()) {
        return true;
    }
    if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return true;
    }
    // A slash command is a binding too: `Agent Dashboard    /dashboard` is a command the runtime can offer.
    if key.starts_with('/') && key.chars().count() > 1 {
        return true;
    }
    let parts: Vec<&str> = key.split('+').collect();
    if parts.len() < 2 {
        return false;
    }
    let modifiers = ["ctrl", "cmd", "alt", "shift", "meta", "super"];
    let last = parts[parts.len() - 1];
    parts[..parts.len() - 1]
        .iter()
        .all(|part| modifiers.contains(part))
        && last.chars().count() == 1
        && last.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The shortcut rows a block holds.
///
/// A row is two fields separated by a wide gap where the right field ends at the same
/// column as at least one other row — that shared edge is what a shortcut list has and
/// a paragraph does not. Rows that merely contain a wide gap are left alone.
fn shortcuts_of(lines: &[String]) -> Vec<Shortcut> {
    let candidates: Vec<(usize, String, String)> = lines
        .iter()
        .filter_map(|line| {
            let stripped = strip_borders(line);
            let (gap, width) = wide_gap(&stripped)?;
            let label = stripped[..gap].trim();
            let key = stripped[gap + width..].trim();
            if label.is_empty() || !looks_like_binding(key) {
                return None;
            }
            Some((
                gap + width + key.chars().count(),
                label.to_owned(),
                key.to_owned(),
            ))
        })
        .collect();

    // The right edge that at least two rows share.
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (edge, _, _) in &candidates {
        match edges.iter_mut().find(|(seen, _)| seen == edge) {
            Some((_, count)) => *count += 1,
            None => edges.push((*edge, 1)),
        }
    }
    let shared = edges
        .iter()
        .filter(|(_, count)| *count >= 2)
        .map(|(edge, _)| *edge)
        .max();
    let Some(edge) = shared else {
        return Vec::new();
    };
    candidates
        .into_iter()
        .filter(|(row_edge, _, _)| *row_edge == edge)
        .map(|(_, label, key)| Shortcut { label, key })
        .collect()
}

/// A line without the panel borders an application draws around content.
///
/// A scrollbar is stripped too: it is drawn in the panel's gutter, not written by the
/// content, and leaving it on the last field would make every row of a list end at a
/// different place than the one beside it.
fn strip_borders(line: &str) -> String {
    let trimmed = line.trim();
    let trimmed = trimmed
        .strip_prefix(['│', '┃'])
        .unwrap_or(trimmed)
        .trim_start();
    trimmed
        .trim_end_matches(['█', '▌', '▐', '│', '┃'])
        .trim_end()
        .to_owned()
}

/// Where a line's first wide gap starts, and how wide it is.
fn wide_gap(line: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut width = 0;
    for (index, character) in line.char_indices() {
        if character == ' ' {
            if start.is_none() {
                start = Some(index);
            }
            width += 1;
            continue;
        }
        if let Some(begin) = start {
            if width >= 2 && begin > 0 {
                return Some((begin, width));
            }
        }
        start = None;
        width = 0;
    }
    None
}

/// The tab strip a panel's block carries, or nothing when it has none.
///
/// A tab strip is a line of two or more names separated by wide gaps, sitting directly
/// above a rule that spans the panel. Requiring the rule is what separates it from two
/// columns of content: the rule is the thing that says "these are views, and what is
/// below is what the selected one shows".
fn tabs_of(lines: &[String]) -> Vec<String> {
    // A tab strip is drawn two ways in the applications recorded here: names above a
    // horizontal rule (an agent's overlay), or a numbered first line with no rule under it
    // (`1 one.txt  2 two.txt`, how most editors draw tab pages). The second shape was
    // described as plain text until this existed, so a runtime drew a tab strip as words.
    // Narrow on purpose: every field must carry its number, or a table's first row would be
    // read as tabs.
    if let Some(first) = lines.first() {
        let numbered = fields_of(first);
        if numbered.len() >= 2
            && numbered.iter().all(|field| {
                field
                    .chars()
                    .next()
                    .is_some_and(|first| first.is_ascii_digit())
            })
        {
            return numbered
                .iter()
                .map(|field| {
                    field
                        .trim_start_matches(|character: char| {
                            character.is_ascii_digit() || character == '#'
                        })
                        .trim()
                        .to_owned()
                })
                .filter(|name| !name.is_empty())
                .collect();
        }
    }
    let Some(rule) = lines.iter().position(|line| is_rule(line)) else {
        return Vec::new();
    };
    let Some(names) = rule.checked_sub(1).map(|above| &lines[above]) else {
        return Vec::new();
    };
    let fields = fields_of(names);
    if fields.len() < 2 {
        return Vec::new();
    }
    fields
}

/// Whether a line is a horizontal rule drawn across a panel.
///
/// Only the box-drawing characters a terminal uses for one, after the surrounding
/// borders are removed: a line of dashes in prose is not a rule.
fn is_rule(line: &str) -> bool {
    let trimmed = line
        .trim()
        .trim_matches(|character| character == '│' || character == '┃');
    let trimmed = trimmed.trim();
    !trimmed.is_empty() && trimmed.chars().all(|character| "─━═".contains(character))
}

/// A line split into fields at gaps of two or more spaces.
///
/// Single spaces belong to a field (`Context usage` is one name), which is why this is
/// not `split_whitespace`: that would turn one tab into two.
fn fields_of(line: &str) -> Vec<String> {
    let trimmed = line
        .trim()
        .trim_matches(|character| character == '│' || character == '┃');
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut spaces = 0;
    for character in trimmed.chars() {
        if character == ' ' {
            spaces += 1;
            continue;
        }
        if spaces >= 2 && !current.trim().is_empty() {
            fields.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push_str(&" ".repeat(spaces));
        }
        spaces = 0;
        current.push(character);
    }
    if !current.trim().is_empty() {
        fields.push(current.trim().to_owned());
    }
    fields
}

/// A role, from what the block's own text says about itself.
///
/// Only roles the text can prove are named; everything else is `text` rather than a
/// confident guess that would be wrong on the page.
fn role_of(lines: &[String]) -> &'static str {
    if is_composer(lines) {
        return "composer";
    }
    if is_panel(lines) {
        return "panel";
    }
    let first = lines.first().map(String::as_str).unwrap_or_default();
    let trimmed = first.trim_start();
    if trimmed.starts_with('>') {
        "prompt"
    } else if trimmed.starts_with('#') {
        "heading"
    } else {
        "text"
    }
}

/// Whether a block is a bordered container rather than a stretch of text.
///
/// A panel opens with a corner rule and closes with one, which is how an application
/// draws an overlay or a card. It is a role rather than a component because the spec's
/// `Block` is "a generic container with a role", and because a panel and a paragraph
/// differ in what a renderer would draw, not in what the cells say.
fn is_panel(lines: &[String]) -> bool {
    let opens = lines
        .first()
        .is_some_and(|line| line.trim_start().starts_with(['╭', '┌']));
    let closes = lines
        .last()
        .is_some_and(|line| line.trim_start().starts_with(['╰', '└']));
    opens && closes && lines.len() >= 3
}

/// Whether a block is the application's input box.
///
/// Read off recorded screens, where it is the same three lines on every one of them:
/// a rounded top border, a row holding the text cursor prompt, and a rounded bottom
/// border. It is worth naming because it is the surface a GUI would have to give back
/// as an editable field, and a generic block does not say so.
///
/// The test is structural rather than positional: the borders must be the first and
/// last lines of the block and the prompt must be inside them, so a panel that happens
/// to be rounded does not become an input box just by being drawn in a box.
fn is_composer(lines: &[String]) -> bool {
    let Some(first) = lines.first() else {
        return false;
    };
    let Some(last) = lines.last() else {
        return false;
    };
    // Rounded and square corners both, because which an application draws depends on
    // the glyph set it believes the terminal has: the one that draws `╭` here draws
    // `┌` when it is talking to a code page without the rounded characters.
    let opens = first.trim_start().starts_with(['╭', '┌']);
    let closes = last.trim_start().starts_with(['╰', '└']);
    // A block of a single line cannot hold a border on both sides of itself.
    let prompt_between = lines.len() >= 2
        && lines[1..lines.len() - 1]
            .iter()
            .any(|line| line.trim_start().starts_with('│') && line.contains('>'));
    opens && closes && prompt_between
}

/// A stable id for a block, derived from its content.
///
/// FNV-1a over the text: the same block scrolled to another row keeps its id, which
/// a positional id could not do.
fn block_id(lines: &[String]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for line in lines {
        for byte in line.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // A separator, so ["ab", "c"] and ["a", "bc"] are not the same block.
        hash ^= 0x0a;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("block-{hash:016x}")
}

/// A page built from the text of a screen, with no understanding of it.
///
/// This is the floor a model has to beat, and it exists to be measured rather than used:
/// it splits the screen into paragraphs and calls each one a block of text. It has no idea
/// that a row of `♦ Read notes.txt` is a tool call, or that `1.2K / 500K` is a meter, or
/// that a bordered box is an input. Whatever a model scores above this, it earned.
///
/// Keeping it here — rather than in a test — is what makes the comparison repeatable: the
/// floor moves when the page model moves, and that is a fact worth being able to see.
pub fn page_from_text(text: &str, surface: &str) -> Envelope {
    let mut page = page_from_text_raw(text, surface);
    // ADR 0008's shaping rules apply to the text baseline too, or it describes a different page from the reader's for
    // the same screen and `fields` counts the difference (round 21).
    promote_tables(&mut page.create_surface.components);
    page
}

fn page_from_text_raw(text: &str, surface: &str) -> Envelope {
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                groups.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.trim_end().to_owned());
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }

    let mut children = Vec::new();
    let mut components = Vec::new();
    for (index, lines) in groups.iter().enumerate() {
        let id = format!("{surface}-text-{index}");
        children.push(id.clone());
        components.push(Component {
            id,
            component: "Block".to_owned(),
            source: Provenance::Seen,
            body: Body::Block {
                role: "text".to_owned(),
                // A paragraph starts on the row after the one before it finished: blocks
                // that all claim row zero describe a screen where every block is drawn on
                // top of every other, and the text score would be a lie.
                rows: {
                    let start: u16 = groups[..index]
                        .iter()
                        .map(|group| u16::try_from(group.len()).unwrap_or(0) + 1)
                        .sum();
                    let end = u16::try_from(lines.len()).unwrap_or(u16::MAX);
                    [start, start.saturating_add(end)]
                },
                lines: lines.clone(),
                spans: vec![Vec::new(); lines.len()],
                tabs: Vec::new(),
                shortcuts: Vec::new(),
                properties: Vec::new(),
            },
        });
    }

    let root = format!("{surface}-root");
    let mut all = vec![Component {
        id: root.clone(),
        component: "Column".to_owned(),
        source: Provenance::Seen,
        body: Body::Column { children },
    }];
    all.extend(components);
    Envelope {
        version: ENVELOPE_VERSION.to_owned(),
        create_surface: Surface {
            model: None,
            surface_id: surface.to_owned(),
            catalog_id: CATALOGUE_ID.to_owned(),
            root,
            components: all,
            panes: Vec::new(),
        },
    }
}
/// Whether a run is exactly one reasoning heading.
///
/// Both paths ask this. Grok writes `♦ Thought for 3.0s`; Freebuff writes `• Thinking` and puts the words
/// on the rows below, which stay a block of their own because a `Thought` holds one line.
///
/// The heading ends after its own word, or names how long it took. A bullet that keeps talking —
/// `• Thinking about the problem` — is a sentence, and calling it reasoning would invent a component the
/// screen does not have; the test `a_bullet_that_starts_with_thinking_is_not_reasoning` holds that line.
pub(crate) fn is_reasoning_heading(lines: &[String]) -> bool {
    let [only] = lines else {
        return false;
    };
    let Some((_, rest)) = tool_marker(only) else {
        return false;
    };
    let rest = rest.trim();
    let (word, after) = match rest.split_once(' ') {
        Some((word, after)) => (word, after.trim()),
        None => (rest, ""),
    };
    // A screen draws a scrollbar in its last column, so the row reads `• Thinking … ▄`. Decoration is
    // not speech: strip the block glyphs a terminal uses for bars before asking whether anything follows.
    let spoken = after.trim_end_matches(|glyph: char| {
        glyph.is_whitespace()
            || matches!(
                glyph,
                '▄' | '█' | '▀' | '░' | '▒' | '▓' | '│' | '┃' | '▏' | '▕'
            )
    });
    is_thought_word(word) && (spoken.is_empty() || spoken.to_lowercase().starts_with("for "))
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    fn block(id: &str, first: u16, last: u16) -> Component {
        Component {
            id: id.to_owned(),
            component: "Block".to_owned(),
            source: Provenance::Seen,
            body: Body::Block {
                role: "text".to_owned(),
                rows: [first, last],
                lines: (first..last).map(|row| format!("row {row}")).collect(),
                spans: vec![Vec::new(); usize::from(last - first)],
                tabs: Vec::new(),
                shortcuts: Vec::new(),
                properties: Vec::new(),
            },
        }
    }

    fn page(components: Vec<Component>, panes: Vec<Vec<String>>) -> Envelope {
        Envelope {
            version: ENVELOPE_VERSION.to_owned(),
            create_surface: Surface {
                model: None,
                surface_id: "test".to_owned(),
                catalog_id: CATALOGUE_ID.to_owned(),
                root: ROOT_ID.to_owned(),
                components,
                panes,
            },
        }
    }

    #[test]
    fn two_components_may_not_claim_the_same_row() {
        let components = vec![
            Component {
                id: ROOT_ID.to_owned(),
                component: "Column".to_owned(),
                source: Provenance::Seen,
                body: Body::Column {
                    children: vec!["a".to_owned(), "b".to_owned()],
                },
            },
            block("a", 0, 2),
            block("b", 1, 3),
        ];
        let problems = audit(&page(components, Vec::new()));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("both claim row 1")),
            "a shared row must be reported: {problems:?}"
        );
    }

    #[test]
    fn two_panes_may_claim_the_same_row() {
        // The exception the surface field exists for: a split screen gives left and right the same rows.
        let components = vec![
            Component {
                id: ROOT_ID.to_owned(),
                component: "Column".to_owned(),
                source: Provenance::Seen,
                body: Body::Column {
                    children: vec!["a".to_owned(), "b".to_owned()],
                },
            },
            block("a", 0, 2),
            block("b", 0, 2),
        ];
        let panes = vec![vec!["a".to_owned()], vec!["b".to_owned()]];
        let problems = audit(&page(components, panes));
        assert!(
            problems.is_empty(),
            "panes share rows by design: {problems:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_lm_frames::{frame_from_chars, CellRun};

    /// A frame whose rows are the given lines, padded to `cols`.
    fn frame_of(rows: &[&str], cols: u16) -> Frame {
        let chars: Vec<Vec<char>> = rows.iter().map(|line| line.chars().collect()).collect();
        frame_from_chars(0, u16::try_from(rows.len()).unwrap(), cols, &chars)
    }

    #[test]
    fn a_table_is_numeric_columns() {
        // ADR 0008: `df`-like rows, columns separated by single spaces, which the alignment rule could not see.
        let frame = frame_of(
            &[
                "/dev/sda1  100G  40G  60G  40% /",
                "/dev/sdb    16G   1G  15G   6% /mnt",
                "tmpfs       16G     0  16G   0% /dev/shm",
            ],
            60,
        );
        let page = page_from_frame(&frame, "s");
        let tables = page
            .create_surface
            .components
            .iter()
            .filter(|component| component.component == "Table")
            .count();
        assert_eq!(tables, 1, "three rows of numeric columns are a table");
    }

    #[test]
    fn a_listing_under_a_prompt_is_not_a_table() {
        // The rule the ADR states: a streak inside prose is not a table. The first row here holds no digits, and a
        // majority of rows must hold each strip, so this block is not one - which is what stopped the cross-check
        // calling `$ ls -la` plus its listing a table (rounds 13 and 14).
        let frame = frame_of(
            &[
                "$ ls -la",
                "total 1",
                "drwxr-xr-x 1 moreweb 197121  0 Oct 29 09:38 .",
                "drwxr-xr-x 1 moreweb 197121  0 Oct 29 09:38 ..",
                "-rw-r--r-- 1 moreweb 197121 54 Oct 29 09:38 app.py",
            ],
            80,
        );
        let page = page_from_frame(&frame, "s");
        let tables = page
            .create_surface
            .components
            .iter()
            .filter(|component| component.component == "Table")
            .count();
        // Nine columns of minimum width - the `total 1` row bounds them - and only that row holds a digit there, so
        // no strip has a majority. The block is a listing under a prompt, not a table.
        assert_eq!(tables, 0, "a listing under a prompt is not a table");
    }

    #[test]
    fn an_underlined_table_has_a_cell_row_for_every_line() {
        // Format-Table draws the heading and a dash row, then the values. Those first two rows are part of the
        // screen: the audit requires one cell row per line, and the HTML renderer only emits a line it can pair
        // with a cell row. Skipping them leaves the document unable to rebuild the screen.
        let frame = frame_of(
            &[
                "Name        Mode",
                "----        ----",
                "hosts       -a----",
                "hosts.ics   -a----",
                "lmhosts.sam -a----",
            ],
            40,
        );
        let page = page_from_frame(&frame, "s");
        let table = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "Table")
            .expect("an underlined word table is a table");
        match &table.body {
            Body::Table { cells, lines, .. } => {
                assert_eq!(
                    cells.len(),
                    lines.len(),
                    "every drawn row is a cell row, including the heading and the dashes"
                );
                assert!(
                    lines.iter().any(|line| line.contains("Name")),
                    "the heading is a line of the table"
                );
                assert!(
                    lines.iter().any(|line| line.contains("----")),
                    "the dash row is a line of the table"
                );
                assert_eq!(
                    cells[2][0], "hosts",
                    "a value wider than the dashes still belongs to that column"
                );
                assert_eq!(cells[2][1], "-a----");
            }
            other => panic!("expected a table, got {other:?}"),
        }
        let problems = audit(&page);
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn blocks_are_runs_of_unblank_rows() {
        let frame = frame_of(&["one", "", "two", "three", "", "", "four"], 10);
        let page = page_from_frame(&frame, "s");
        let blocks: Vec<_> = page
            .create_surface
            .components
            .iter()
            .filter(|component| component.component == "Block")
            .collect();
        assert_eq!(blocks.len(), 3, "{:?}", page);
        assert_eq!(
            blocks[0].body,
            Body::Block {
                role: "text".to_owned(),
                rows: [0, 1],
                lines: vec!["one".to_owned()],
                tabs: Vec::new(),
                shortcuts: Vec::new(),
                properties: Vec::new(),
                spans: vec![Vec::new()],
            }
        );
        assert_eq!(
            blocks[1].body,
            Body::Block {
                role: "text".to_owned(),
                rows: [2, 4],
                lines: vec!["two".to_owned(), "three".to_owned()],
                tabs: Vec::new(),
                shortcuts: Vec::new(),
                properties: Vec::new(),
                spans: vec![Vec::new(), Vec::new()],
            }
        );
    }

    #[test]
    fn a_styled_run_becomes_a_span_and_a_plain_one_does_not() {
        // Styling is the thing the grid had and the page was throwing away. A cell
        // drawn boldly must come back as a run a renderer can act on; a plainly
        // drawn line must contribute nothing at all.
        let mut frame = Frame::empty(1, 4);
        frame.runs = vec![
            CellRun {
                row: 0,
                col: 0,
                len: 2,
                ch: 'h',
                style: Style {
                    bold: true,
                    ..Style::default()
                },
                wide_tail: false,
            },
            CellRun {
                row: 0,
                col: 2,
                len: 2,
                ch: 'o',
                style: Style::default(),
                wide_tail: false,
            },
        ];
        let page = page_from_frame(&frame, "s");
        let Some(Body::Block { spans, lines, .. }) = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "Block")
            .map(|component| &component.body)
        else {
            panic!("the styled row must be a block: {:?}", page);
        };
        assert_eq!(lines, &vec!["hhoo".to_owned()]);
        assert_eq!(
            spans,
            &vec![vec![InlineSpan {
                start: 0,
                end: 2,
                style: Emphasis {
                    bold: true,
                    ..Emphasis::default()
                },
            }]]
        );
    }

    #[test]
    fn the_envelope_names_the_catalogue_and_the_root() {
        let page = page_from_frame(&frame_of(&["hello"], 10), "w1-s01");
        assert_eq!(page.version, "v0.9.1");
        assert_eq!(page.create_surface.catalog_id, "moreweb.terminal/v1");
        assert_eq!(page.create_surface.surface_id, "w1-s01");
        assert_eq!(page.create_surface.root, "root");
        let root = &page.create_surface.components[0];
        let Body::Column { children } = &root.body else {
            panic!("the first component must be the root container: {root:?}");
        };
        assert_eq!(children.len(), 1);
    }

    #[test]
    fn a_block_keeps_its_id_when_it_scrolls() {
        // The same block one row lower is the same block: positional ids would give
        // these two different ids and break anything keyed on them.
        let upper = page_from_frame(&frame_of(&["first", "second"], 10), "s");
        let lower = page_from_frame(&frame_of(&["", "first", "second"], 10), "s");
        let id_of = |page: &Envelope| {
            page.create_surface
                .components
                .iter()
                .find(|component| {
                    matches!(&component.body, Body::Block { lines, .. } if lines[0] == "first")
                })
                .map(|component| component.id.clone())
                .expect("the block is in both pages")
        };
        assert_eq!(id_of(&upper), id_of(&lower));
    }

    #[test]
    fn two_different_blocks_do_not_share_an_id() {
        let page = page_from_frame(&frame_of(&["alpha", "", "beta"], 10), "s");
        let ids: Vec<&str> = page
            .create_surface
            .components
            .iter()
            .filter(|component| component.component == "Block")
            .map(|component| component.id.as_str())
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn every_component_is_marked_seen_because_every_character_was() {
        let page = page_from_frame(&frame_of(&["a", "", "> prompt"], 12), "s");
        for component in &page.create_surface.components {
            assert_eq!(component.source, Provenance::Seen, "{component:?}");
        }
        let roles: Vec<&str> = page
            .create_surface
            .components
            .iter()
            .filter_map(|component| match &component.body {
                Body::Block { role, .. } => Some(role.as_str()),
                Body::Column { .. }
                | Body::Diff { .. }
                | Body::ToolCall { .. }
                | Body::Meter { .. }
                | Body::Thought { .. }
                | Body::Frame { .. }
                | Body::Table { .. } => None,
            })
            .collect();
        assert_eq!(roles, vec!["text", "prompt"]);
    }

    #[test]
    fn a_block_with_an_added_and_a_removed_line_is_a_diff() {
        let page = page_from_frame(
            &frame_of(&["  -old line", "  +new line", "   context"], 20),
            "s",
        );
        let diff = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "Diff")
            .unwrap_or_else(|| panic!("the edit must be a Diff: {page:?}"));
        let Body::Diff { lines, rows } = &diff.body else {
            panic!("a Diff component must carry diff lines: {diff:?}");
        };
        assert_eq!(rows, &[0, 3]);
        let kinds: Vec<&str> = lines.iter().map(|line| line.kind.as_str()).collect();
        assert_eq!(kinds, vec!["remove", "add", "context"]);
    }

    #[test]
    fn a_bulleted_list_is_not_a_diff() {
        // The reason the detection needs both prefixes: three list items look like
        // three deletions to a rule that only looks for `-`.
        let page = page_from_frame(&frame_of(&["- one", "- two", "- three"], 12), "s");
        assert!(
            page.create_surface
                .components
                .iter()
                .all(|component| component.component != "Diff"),
            "a list must not be described as an edit: {page:?}"
        );
    }

    #[test]
    fn a_blank_screen_has_a_root_and_no_blocks() {
        let page = page_from_frame(&frame_of(&["", "", ""], 5), "s");
        assert_eq!(page.create_surface.components.len(), 1);
        assert!(matches!(
            &page.create_surface.components[0].body,
            Body::Column { children } if children.is_empty()
        ));
    }

    #[test]
    fn a_block_on_screen_twice_is_carried_the_second_time() {
        // The page sequence is where `carried` earns its place: the same block in
        // two frames is read once and carried after that, while a block that only
        // exists in the later frame was seen there.
        let first = frame_of(&["keep", "", "also"], 12);
        let second = frame_of(&["keep", "", "also", "", "new"], 12);
        let described = pages(&[first, second], "s");
        let source_of = |page: &Envelope, prefix: &str| {
            page.create_surface
                .components
                .iter()
                .find_map(|component| match &component.body {
                    Body::Block { lines, .. } if lines[0].starts_with(prefix) => {
                        Some(component.source)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no block starting {prefix:?} in {page:?}"))
        };
        assert_eq!(source_of(&described[0], "keep"), Provenance::Seen);
        assert_eq!(source_of(&described[1], "keep"), Provenance::Carried);
        assert_eq!(source_of(&described[1], "also"), Provenance::Carried);
        assert_eq!(
            source_of(&described[1], "new"),
            Provenance::Seen,
            "a block that only exists in the later frame cannot have been carried"
        );
    }

    #[test]
    fn a_grid_of_single_words_is_a_table() {
        // `ls -C` and `pip list` draw this, and until ADR 0009 the reader called the whole screen one block.
        let lines = vec![
            "NF                 networkctl".to_owned(),
            "X11                newgrp".to_owned(),
            "addpart            nl".to_owned(),
        ];
        let (columns, cells) = as_word_grid(&lines).expect("a grid of words is a table");
        assert_eq!(columns, vec![0, 19]);
        assert_eq!(cells[0], vec!["NF", "networkctl"]);
        assert_eq!(cells[2], vec!["addpart", "nl"]);
    }

    #[test]
    fn a_grid_with_a_sentence_in_a_cell_is_prose() {
        // Vim's help rows are columns too; the rejected alignment rule matched them. A cell with spaces is a sentence,
        // not a grid cell, and must keep the block as prose.
        let lines = vec![
            "|:edit|          edit a file".to_owned(),
            "|:write|         write the buffer".to_owned(),
            "|:quit|          leave".to_owned(),
        ];
        assert!(as_word_grid(&lines).is_none());
    }

    #[test]
    fn a_grid_must_share_its_columns_and_hold_three_rows() {
        let ragged = vec![
            "alpha    beta".to_owned(),
            "gamma      delta".to_owned(),
            "one      two".to_owned(),
        ];
        assert!(
            as_word_grid(&ragged).is_none(),
            "columns that move are not a grid"
        );
        let short = vec!["alpha    beta".to_owned(), "gamma    delta".to_owned()];
        assert!(
            as_word_grid(&short).is_none(),
            "two rows is not enough to call a table"
        );
        let dashed = vec![
            "Name            Mode".to_owned(),
            "----            ----".to_owned(),
            "hosts           -a----".to_owned(),
        ];
        assert!(
            as_word_grid(&dashed).is_none(),
            "a dash row belongs to the underlined signal"
        );
    }

    #[test]
    fn a_grid_whose_last_row_is_short_is_still_a_table() {
        // Real `ls -C` fills columns top-down, so the last row stops early: this is one screen of /usr/lib, five
        // columns and a final row holding four names. The rule demanded a rectangle, so an untruncated listing read
        // as one `Block` - every grid it accepted was a listing that happened to end on a full row, or the hard
        // case's `head`ed one, cut off at one. The shared offsets are the signal; a row that holds only the leading
        // cells is still a row of that grid.
        let lines = vec![
            "X11                dbus-1.0          init                 openssh      software-properties".to_owned(),
            "apparmor           dhcpcd            kernel               openvpn      ssl".to_owned(),
            "apt                dpkg              landscape            os-release   sysctl.d".to_owned(),
            "cpp                groff             networkd-dispatcher  snapd".to_owned(),
        ];
        let (columns, cells) = as_word_grid(&lines).expect("a column-major listing is a grid");
        assert_eq!(columns, vec![0, 19, 37, 58, 71]);
        assert_eq!(
            cells[3],
            vec!["cpp", "groff", "networkd-dispatcher", "snapd"]
        );
    }

    #[test]
    fn a_grid_row_that_skips_a_column_is_not_a_grid_row() {
        // A short last row is a column running out; a hole in the middle is a different set of columns, and the
        // difference is the whole rule. `delta` starts at 0 and `epsilon` at 17, where the first row has `beta` at 9
        // and `gamma` at 17 - a prefix of the shape would be (0, 9), so this row does not belong to the grid.
        let lines = vec![
            "alpha    beta    gamma".to_owned(),
            "delta            epsilon".to_owned(),
            "zeta     eta     theta".to_owned(),
        ];
        assert!(as_word_grid(&lines).is_none());
    }

    #[test]
    fn a_grid_whose_last_row_holds_one_name_is_still_a_table() {
        // At 60 columns `ls -C /usr/lib` ends with one name in its last row: the last column held a single entry.
        // Requiring two cells in every row made this one `Block` even after short rows were allowed - the minimum
        // is about the *grid*, which has two columns, not about every row of it.
        let lines = vec![
            "X11                  lsb".to_owned(),
            "apparmor             man-db".to_owned(),
            "apt                  mime".to_owned(),
            "locale".to_owned(),
        ];
        let (columns, cells) = as_word_grid(&lines).expect("a one-cell last row is still a row");
        assert_eq!(columns, vec![0, 21]);
        assert_eq!(cells[3], vec!["locale"]);
    }

    #[test]
    fn a_single_column_of_words_is_not_a_table() {
        // The minimum lives on the grid: a block whose every row holds one word is a column of words, which the
        // glossary says is not a table. (The double-space majority guard refuses it before the width check does.)
        let lines = vec!["alpha".to_owned(), "beta".to_owned(), "gamma".to_owned()];
        assert!(as_word_grid(&lines).is_none());
    }

    #[test]
    fn a_wide_glyph_keeps_the_space_of_its_second_cell() {
        // A page's line is a row of cells, not a run of text. A two-cell glyph puts its character in the first cell
        // and nothing in the second, and the page carries the second as a space - so `lines` stays padded to the
        // screen's columns and a table's column offsets still point at cells. The cost is named in the catalogue: a
        // CJK row's text reads with a space after every glyph, and a search for the run fails.
        let mut frame = Frame::empty(3, 8);
        let style = Style::default();
        frame.runs = vec![
            ui_lm_frames::CellRun {
                row: 0,
                col: 0,
                len: 1,
                ch: '你',
                style: style.clone(),
                wide_tail: false,
            },
            ui_lm_frames::CellRun {
                row: 0,
                col: 1,
                len: 1,
                ch: ' ',
                style: style.clone(),
                wide_tail: true,
            },
            ui_lm_frames::CellRun {
                row: 0,
                col: 2,
                len: 1,
                ch: '好',
                style: style.clone(),
                wide_tail: false,
            },
            ui_lm_frames::CellRun {
                row: 0,
                col: 3,
                len: 1,
                ch: ' ',
                style: style.clone(),
                wide_tail: true,
            },
        ];
        let page = page_from_frame(&frame, "s");
        let lines = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { lines, .. } => Some(lines.clone()),
                _ => None,
            })
            .expect("one block holds the text");
        assert_eq!(lines[0], "你 好");
    }

    #[test]
    fn two_identical_blocks_in_one_frame_are_both_seen() {
        // Frame 4 of `two-agents-one-screen` holds two blocks with the same text. The memory is keyed by the base id,
        // so the first one's insert made the second look like a repeat **within the same frame**, and the checker,
        // which counts a repeat only from an earlier frame, called it a contradiction. One was pinned for thirteen
        // rounds because earlier fixes also broke the accumulation; this test is the smallest shape of that frame.
        let only = frame_of(&["same", "", "same"], 12);
        let described = pages(&[only], "s");
        let sources: Vec<Provenance> = described[0]
            .create_surface
            .components
            .iter()
            .filter(|component| {
                matches!(&component.body, Body::Block { lines, .. } if lines[0] == "same")
            })
            .map(|component| component.source)
            .collect();
        assert_eq!(
            sources.len(),
            2,
            "the frame must hold two identical blocks for this to test anything: {described:?}"
        );
        assert_eq!(sources, vec![Provenance::Seen, Provenance::Seen]);
    }

    #[test]
    fn a_transcript_splits_at_its_tool_lines() {
        // The shape recorded from a real screen: prose, a tool line, then more prose,
        // all inside one block of non-blank rows. The tool call must come out as its
        // own component, not be buried in the paragraph.
        let page = page_from_frame(
            &frame_of(
                &[
                    "I will update it.",
                    "  ♦ Read notes.txt",
                    "  ♦ Edited notes.txt, explored 1 file +1 -1",
                    "The second line is now BETA.",
                ],
                70,
            ),
            "s",
        );
        let names: Vec<&str> = page
            .create_surface
            .components
            .iter()
            .map(|component| component.component.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["Column", "Block", "ToolCall", "Block"],
            "{page:?}"
        );

        let call = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "ToolCall")
            .expect("the tool run must be a ToolCall");
        let Body::ToolCall { calls, rows } = &call.body else {
            panic!("a ToolCall component must carry calls: {call:?}");
        };
        assert_eq!(rows, &[1, 3]);
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0].tool, "Read");
        assert_eq!(calls[0].target.as_deref(), Some("notes.txt"));
        assert_eq!(calls[0].added, None, "a read cannot add lines");
        assert_eq!(calls[1].tool, "Edited");
        assert_eq!(calls[1].added, Some(1));
        assert_eq!(calls[1].removed, Some(1));
        assert_eq!(calls[1].status, "done");
    }

    #[test]
    fn a_word_before_the_sign_is_not_a_count() {
        // explored 1 file must not become a removal count, and neither must a
        // hyphen inside a word.
        let call = parse_tool_line("♦ Edited a-b.txt, explored 1 file");
        assert_eq!(call.tool, "Edited");
        assert_eq!(call.added, None);
        assert_eq!(call.removed, None);
        assert_eq!(call.target.as_deref(), Some("a-b.txt"));
    }

    #[test]
    fn a_target_ends_before_the_padding_and_the_gutter() {
        // Read off a real frame: the row runs to the screen edge, so the target is
        // followed by padding and then the scrollbar the application draws there.
        let call = parse_tool_line("  ♦ Read notes.txt                                        █");
        assert_eq!(call.target.as_deref(), Some("notes.txt"), "{call:?}");
        assert_eq!(call.tool, "Read");
    }

    #[test]
    fn a_usage_line_becomes_a_meter() {
        // The line as a real frame drew it: the project path, the usage figure, and
        // the label the application puts after its separator.
        let page = page_from_frame(&frame_of(&["~/p 1.3K / 500K │ [Dashboard]"], 60), "s");
        let meter = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "Meter")
            .unwrap_or_else(|| panic!("the usage line must be a Meter: {page:?}"));
        let Body::Meter {
            used,
            limit,
            fraction,
            label,
            ..
        } = &meter.body
        else {
            panic!("a Meter component must carry its figures: {meter:?}");
        };
        assert_eq!(used, "1.3K");
        assert_eq!(limit, "500K");
        assert_eq!(label.as_deref(), Some("[Dashboard]"));
        let fraction = fraction.expect("both sides are numbers");
        assert!(
            (fraction - 0.0026).abs() < 1e-3,
            "1.3K of 500K is about 0.0026, not {fraction}"
        );
    }

    #[test]
    fn a_path_is_not_a_meter() {
        // A slash is not enough: a path has words around it, not numbers.
        let page = page_from_frame(&frame_of(&["~/A/L/T/u/proj"], 40), "s");
        assert!(
            page.create_surface
                .components
                .iter()
                .all(|component| component.component != "Meter"),
            "a path must not become a meter: {page:?}"
        );
    }

    #[test]
    fn a_page_this_crate_produces_passes_its_own_audit() {
        let page = page_from_frame(&frame_of(&["hello", "", "  > a prompt", "plain"], 40), "s");
        let problems = audit(&page);
        assert!(
            problems.is_empty(),
            "a produced page must be sound: {problems:?}"
        );
    }

    #[test]
    fn a_dangling_child_and_a_missing_root_are_both_reported() {
        let page = Envelope {
            version: ENVELOPE_VERSION.to_owned(),
            create_surface: Surface {
                model: None,
                surface_id: "bad".to_owned(),
                catalog_id: CATALOGUE_ID.to_owned(),
                root: "nowhere".to_owned(),
                components: vec![Component {
                    id: "root".to_owned(),
                    component: "Column".to_owned(),
                    source: Provenance::Seen,
                    body: Body::Column {
                        children: vec!["ghost".to_owned()],
                    },
                }],
                panes: Vec::new(),
            },
        };
        let problems = audit(&page);
        assert!(
            problems.iter().any(|problem| problem.contains("ghost")),
            "a child that does not exist must be reported: {problems:?}"
        );
        assert!(
            problems.iter().any(|problem| problem.contains("nowhere")),
            "a root that does not exist must be reported: {problems:?}"
        );
    }

    #[test]
    fn a_span_past_the_end_of_its_line_is_reported() {
        let page = Envelope {
            version: ENVELOPE_VERSION.to_owned(),
            create_surface: Surface {
                model: None,
                surface_id: "bad".to_owned(),
                catalog_id: CATALOGUE_ID.to_owned(),
                root: "root".to_owned(),
                components: vec![
                    Component {
                        id: "root".to_owned(),
                        component: "Column".to_owned(),
                        source: Provenance::Seen,
                        body: Body::Column {
                            children: vec!["b".to_owned()],
                        },
                    },
                    Component {
                        id: "b".to_owned(),
                        component: "Block".to_owned(),
                        source: Provenance::Seen,
                        body: Body::Block {
                            role: "text".to_owned(),
                            rows: [0, 1],
                            lines: vec!["ab".to_owned()],
                            tabs: Vec::new(),
                            shortcuts: Vec::new(),
                            properties: Vec::new(),
                            spans: vec![vec![InlineSpan {
                                start: 0,
                                end: 9,
                                style: Emphasis::default(),
                            }]],
                        },
                    },
                ],
                panes: Vec::new(),
            },
        };
        let problems = audit(&page);
        assert!(
            problems.iter().any(|problem| problem.contains("span 0..9")),
            "a span past the line must be reported: {problems:?}"
        );
    }

    #[test]
    fn a_page_turns_back_into_the_screen_it_described() {
        // The lossless property, on a screen with a blank separator, a prompt line and
        // a tool line: what comes back must be the text that went in.
        let frame = frame_of(
            &[
                "Grok Build",
                "",
                "  > hello",
                "  ♦ Read notes.txt",
                "1.3K / 500K │ [Dashboard]",
            ],
            60,
        );
        let page = page_from_frame(&frame, "s");
        let screen = render_text(&page);
        assert_eq!(
            screen,
            vec![
                "Grok Build".to_owned(),
                String::new(),
                "  > hello".to_owned(),
                "  ♦ Read notes.txt".to_owned(),
                "1.3K / 500K │ [Dashboard]".to_owned(),
            ]
        );
    }

    #[test]
    fn a_blank_screen_renders_as_nothing() {
        let page = page_from_frame(&frame_of(&["", ""], 5), "s");
        assert!(render_text(&page).is_empty());
    }

    #[test]
    fn a_page_scored_against_itself_is_perfect() {
        let page = page_from_frame(&frame_of(&["one", "", "two", "three"], 20), "s");
        let score = compare(&page, &page);
        assert!(score.is_perfect(), "{score:?}");
        assert_eq!(score.structure(), 1.0);
        assert_eq!(score.text(), 1.0);
    }

    #[test]
    fn a_split_block_keeps_its_text_and_loses_its_structure() {
        // The failure the two scores exist to tell apart: the same characters, put in
        // two components instead of one.
        let whole = page_from_frame(&frame_of(&["one", "two"], 20), "s");
        let split = page_from_frame(&frame_of(&["one", "", "two"], 20), "s");
        let score = compare(&whole, &split);
        assert_eq!(score.components, 1);
        assert_eq!(
            score.matched, 0,
            "a split block is not the block: {score:?}"
        );
        assert_eq!(score.structure(), 0.0);
        assert!(score.text() < 1.0, "a shifted row is not the same row");
        assert_eq!(score.rows_matched, 1, "the first row still matches");
    }

    #[test]
    fn a_repeated_component_does_not_earn_credit_twice() {
        // Two identical blocks in the answer can only match the one in the reference.
        let reference = page_from_frame(&frame_of(&["only"], 20), "s");
        let mut doubled = reference.clone();
        let block = doubled.create_surface.components[1].clone();
        doubled.create_surface.components.push(block);
        let score = compare(&reference, &doubled);
        assert_eq!(score.matched, 1);
        assert_eq!(score.components, 1);
    }

    #[test]
    fn an_empty_reference_is_a_perfect_match() {
        let blank = page_from_frame(&frame_of(&["", ""], 5), "s");
        assert!(compare(&blank, &blank).is_perfect());
    }

    #[test]
    fn the_input_box_is_named_a_composer() {
        // The three lines every recorded screen of this application shows.
        let page = page_from_frame(
            &frame_of(&["  ╭─────────╭", "  │ > type here │", "  ╰─────────╰"], 24),
            "s",
        );
        let role = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { role, .. } => Some(role.as_str()),
                _ => None,
            })
            .expect("the box must be a block");
        assert_eq!(role, "composer", "{page:?}");
    }

    #[test]
    fn a_rounded_panel_is_a_panel_not_a_composer() {
        // Structure alone is not enough: a box that holds text but no input is a panel.
        let page = page_from_frame(
            &frame_of(&["  ╭─────────╭", "  │ changelog │", "  ╰─────────╰"], 24),
            "s",
        );
        let roles: Vec<&str> = page
            .create_surface
            .components
            .iter()
            .filter_map(|component| match &component.body {
                Body::Block { role, .. } => Some(role.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(roles, vec!["panel"], "{page:?}");
    }

    #[test]
    fn a_panel_reports_the_names_along_its_tab_strip() {
        // The shape a recorded overlay draws: three view names above a rule that spans
        // the panel. Context usage is one name, which is why fields split on wide gaps
        // rather than on whitespace.
        let page = page_from_frame(
            &frame_of(
                &[
                    "  ┌────────────────────┌",
                    "  │ Context usage  Usage limit  Session info │",
                    "  │───────────────────────────│",
                    "  │ Usage limits are managed by your team. │",
                    "  └────────────────────└",
                ],
                60,
            ),
            "s",
        );
        let block = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { tabs, role, .. } => Some((role.clone(), tabs.clone())),
                _ => None,
            })
            .expect("the overlay must be a block");
        assert_eq!(block.0, "panel");
        assert_eq!(
            block.1,
            vec![
                "Context usage".to_owned(),
                "Usage limit".to_owned(),
                "Session info".to_owned()
            ]
        );
    }

    #[test]
    fn prose_without_a_rule_reports_no_tabs() {
        let page = page_from_frame(
            &frame_of(&["Context usage  Usage limit", "and then a sentence"], 40),
            "s",
        );
        let tabs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { tabs, .. } => Some(tabs.clone()),
                _ => None,
            })
            .expect("the prose must be a block");
        assert!(
            tabs.is_empty(),
            "a rule is what makes a tab strip: {tabs:?}"
        );
    }

    #[test]
    fn the_startup_card_reports_its_shortcut_pairs() {
        // Three rows sharing a right edge, as the real card draws them, inside borders.
        let page = page_from_frame(
            &frame_of(
                &[
                    "│ Resume session                    ctrl+r │",
                    "│ New worktree                      ctrl+w │",
                    "│ Quit                              ctrl+q │",
                ],
                52,
            ),
            "s",
        );
        let pairs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { shortcuts, .. } => Some(shortcuts.clone()),
                _ => None,
            })
            .expect("the card must be a block");
        assert_eq!(pairs.len(), 3, "{pairs:?}");
        assert_eq!(pairs[0].label, "Resume session");
        assert_eq!(pairs[0].key, "ctrl+r");
        assert_eq!(pairs[2].key, "ctrl+q");
    }

    #[test]
    fn prose_with_a_wide_gap_is_not_a_shortcut_list() {
        // One row cannot share an edge with itself.
        let page = page_from_frame(&frame_of(&["hello there    world"], 40), "s");
        let pairs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { shortcuts, .. } => Some(shortcuts.clone()),
                _ => None,
            })
            .expect("the prose must be a block");
        assert!(pairs.is_empty(), "{pairs:?}");
    }

    #[test]
    fn a_square_cornered_box_is_still_a_composer() {
        // The same box drawn for a terminal without rounded corners, which is what an
        // application does when it thinks the glyph set has no ╭.
        let page = page_from_frame(
            &frame_of(&["  ┌─────────┌", "  │ > type here │", "  └─────────└"], 24),
            "s",
        );
        let role = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { role, .. } => Some(role.as_str()),
                _ => None,
            })
            .expect("the box must be a block");
        assert_eq!(role, "composer", "{page:?}");
    }

    #[test]
    fn an_overlay_without_a_bottom_border_does_not_swallow_the_composer() {
        // The shape a recorded /help screen has: an overlay whose bottom border is
        // scrolled off, with the input box touching it below. They are two things, and
        // the whole block used to be described as one composer.
        let page = page_from_frame(
            &frame_of(
                &[
                    "  ┌─ Commands ────────┌",
                    "  │ New Session      Ctrl+N │",
                    "  │ Back to Home      /home  │",
                    "  ╭─────────╭",
                    "  │ > type here │",
                    "  ╰─────────╰",
                ],
                30,
            ),
            "s",
        );
        let kinds: Vec<String> = page
            .create_surface
            .components
            .iter()
            .filter(|component| component.component == "Block")
            .map(|component| match &component.body {
                Body::Block { role, rows, .. } => format!("{role}:{}", rows[0]),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["text:0".to_owned(), "composer:3".to_owned()],
            "{page:?}"
        );
    }

    #[test]
    fn an_information_panel_reports_its_named_values() {
        // Both shapes the recorded /session-info panel uses: a label with its value
        // on the line beneath, and a label and value on one line.
        let page = page_from_frame(
            &frame_of(
                &[
                    "│ Shell version:          │",
                    "│ 1.0.70                   │",
                    "│ Model: Grok 4.7          │",
                    "│                           │",
                ],
                30,
            ),
            "s",
        );
        let pairs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { properties, .. } => Some(properties.clone()),
                _ => None,
            })
            .expect("the panel must be a block");
        assert_eq!(pairs.len(), 2, "{pairs:?}");
        assert_eq!(pairs[0].label, "Shell version");
        assert_eq!(pairs[0].value, "1.0.70");
        assert_eq!(pairs[1].label, "Model");
        assert_eq!(pairs[1].value, "Grok 4.7");
    }

    #[test]
    fn prose_with_a_colon_is_not_a_property() {
        let page = page_from_frame(
            &frame_of(&["Note: this is a sentence about the thing and more"], 60),
            "s",
        );
        let pairs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { properties, .. } => Some(properties.clone()),
                _ => None,
            })
            .expect("the prose must be a block");
        assert_eq!(
            pairs.len(),
            1,
            "a short label with a value still counts: {pairs:?}"
        );
    }

    #[test]
    fn a_windows_path_is_a_value_not_a_property_called_c() {
        // A real overlay reported Working directory: with C:\Users\… beneath it, and
        // the first version read the drive letter as a property's name.
        let page = page_from_frame(
            &frame_of(
                &[
                    "Working directory:",
                    "C:\\Users\\someone\\project",
                    "Turn: 0",
                ],
                60,
            ),
            "s",
        );
        let pairs = page
            .create_surface
            .components
            .iter()
            .find_map(|component| match &component.body {
                Body::Block { properties, .. } => Some(properties.clone()),
                _ => None,
            })
            .expect("the panel must be a block");
        assert_eq!(pairs.len(), 2, "{pairs:?}");
        assert_eq!(pairs[0].label, "Working directory");
        assert_eq!(pairs[0].value, "C:\\Users\\someone\\project");
        assert_eq!(pairs[1].label, "Turn");
    }

    #[test]
    fn a_collapsed_reasoning_line_is_a_thought_and_names_its_duration() {
        // The line a real screen drew when reasoning was raised: ♦ Thought for 3.0s,
        // with the reasoning collapsed and therefore absent from the page.
        let page = page_from_frame(&frame_of(&["  ♦ Thought for 3.0s"], 40), "s");
        let thought = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "Thought")
            .unwrap_or_else(|| panic!("the reasoning line must be a Thought: {page:?}"));
        let Body::Thought { seconds, rows, .. } = &thought.body else {
            panic!("a Thought must carry its own shape: {thought:?}");
        };
        assert_eq!(seconds, &Some(3.0));
        assert_eq!(rows, &[0, 1]);
    }

    #[test]
    fn an_ordinary_tool_line_stays_a_tool_call() {
        let page = page_from_frame(&frame_of(&["  ♦ Read notes.txt"], 40), "s");
        assert!(
            page.create_surface
                .components
                .iter()
                .all(|component| component.component != "Thought"),
            "only reasoning is a Thought: {page:?}"
        );
        assert!(
            page.create_surface
                .components
                .iter()
                .any(|component| component.component == "ToolCall"),
            "a read is still a tool call: {page:?}"
        );
    }

    #[test]
    fn a_prose_bullet_in_the_screen_is_not_a_tool_row() {
        // The reader's grouping asks the same predicate as the label path: Codex wraps its answer in the bullet it
        // uses for tool rows, and only a measured verb makes the row a tool (ADR 0011).
        let page = page_from_frame(
            &frame_of(
                &[
                    "  \u{2022} Ran Get-Content notes.txt",
                    "  \u{2022} The first line is: alpha",
                ],
                60,
            ),
            "s",
        );
        let tool = page
            .create_surface
            .components
            .iter()
            .find(|component| component.component == "ToolCall")
            .unwrap_or_else(|| panic!("the measured verb is a tool row: {page:?}"));
        let Body::ToolCall { calls, .. } = &tool.body else {
            panic!("a ToolCall carries its calls: {tool:?}");
        };
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "Ran");
        assert_eq!(
            page.create_surface
                .components
                .iter()
                .filter(|component| component.component == "ToolCall")
                .count(),
            1,
            "the prose bullet is not a second tool row: {page:?}"
        );
    }

    #[test]
    fn missing_the_only_meter_costs_more_than_missing_a_block() {
        // The whole point of weighting: a page that reproduces every block and no meter is
        // not a good page. With rarity weights, one missing meter outweighs ten missing
        // blocks, so a page of pure blocks scores low however many blocks it has.
        let score = Score {
            components: 11,
            matched: 10,
            rows: 0,
            rows_matched: 0,
            by_kind: vec![
                KindScore {
                    kind: "Block".to_owned(),
                    total: 10,
                    matched: 10,
                },
                KindScore {
                    kind: "Meter".to_owned(),
                    total: 1,
                    matched: 0,
                },
            ],
        };
        let weighted = score.weighted_structure();
        assert!(
            weighted < 0.5,
            "every block and no meter is not half a page: {weighted}"
        );
    }

    #[test]
    fn a_perfect_page_scores_one_however_its_kinds_are_split() {
        let score = Score {
            components: 11,
            matched: 11,
            rows: 0,
            rows_matched: 0,
            by_kind: vec![
                KindScore {
                    kind: "Block".to_owned(),
                    total: 10,
                    matched: 10,
                },
                KindScore {
                    kind: "Meter".to_owned(),
                    total: 1,
                    matched: 1,
                },
            ],
        };
        assert_eq!(score.weighted_structure(), 1.0);
    }
}

/// ADR 0008, applied once for both builders: a `Block` whose rows satisfy the values rule becomes a `Table`.
///
/// Doing it here rather than inside each builder is the whole point - the reader and the label path construct
/// components differently, so two branches produced two different pages and `self-check` fell from 100% to 97.6%.
/// One pass over the finished components cannot disagree with itself.
/// Public so a caller describing a page from a model - which builds it without the sequence - can apply the same
/// shaping rules. `page --all --model` held a `Block` where the reader held a `Table` (round 19).
pub fn promote_tables(components: &mut [Component]) {
    for component in components.iter_mut() {
        let (rows, lines) = match &component.body {
            Body::Block { rows, lines, .. } => (*rows, lines.clone()),
            _ => continue,
        };
        let Some((columns, cells)) = as_table(&lines) else {
            continue;
        };
        component.component = "Table".to_owned();
        component.body = Body::Table {
            rows,
            columns,
            cells,
            lines,
        };
    }
}

/// A run of rows of numbers in columns, ADR 0008.
///
/// The question is **values**, not padding: `df` separates its columns with single spaces and `Format-Table` with many,
/// so what makes a table is two vertical strips holding digits in a majority of the rows, separated by a blank column.
/// A streak inside a block of prose is not a table, so only a block that is already a run is asked.
/// Off until the second-machine check expects a Table: the kind, its format, both renderers and its checks are in
/// place, and enabling it changes what `ls` and `top` read as on the runner (ADR 0008).
fn as_table_disabled(_lines: &[String]) -> Option<(Vec<u16>, Vec<Vec<String>>)> {
    None
}

#[allow(dead_code)]
/// A table whose headings are underlined with dashes: `Name        Mode` over `----        ----`.
///
/// The dash run is the application telling a reader what the columns are, so the run bounds each cell exactly - no
/// inference from spacing. Returns `None` when the second row is not such an underline.
fn as_underlined_table(lines: &[String]) -> Option<(Vec<u16>, Vec<Vec<String>>)> {
    let underline: Vec<char> = lines.get(1)?.chars().collect();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut index = 0;
    while index < underline.len() {
        if underline[index] == '-' {
            let start = index;
            while index < underline.len() && underline[index] == '-' {
                index += 1;
            }
            if index - start >= 2 {
                runs.push((start, index));
            }
        } else {
            index += 1;
        }
    }
    if runs.len() < 2 {
        return None;
    }
    let columns: Vec<u16> = runs
        .iter()
        .map(|(start, _)| u16::try_from(*start).unwrap_or(u16::MAX))
        .collect();
    // One cell row per drawn line, including the heading and the dash row. The audit requires that, and the HTML
    // renderer only emits a line it can pair with a cell row - skipping these two is what left `pwsh-table` unable
    // to rebuild four lines of its screen.
    let mut cells: Vec<Vec<String>> = Vec::new();
    for line in lines {
        let row: Vec<char> = line.chars().collect();
        let mut line_cells: Vec<String> = Vec::new();
        for (index, (start, _)) in runs.iter().enumerate() {
            // The dashes say where a column starts. The value may be wider than the dashes — `hosts` over `----` —
            // so the cell runs to the next column, which is what the values rule already does.
            let end = runs
                .get(index + 1)
                .map(|(next, _)| *next)
                .unwrap_or(row.len());
            let text: String = if *start < row.len() {
                row[*start..end.min(row.len())].iter().collect()
            } else {
                String::new()
            };
            line_cells.push(text.trim().to_owned());
        }
        cells.push(line_cells);
    }
    // The heading and the dash row are cell rows too, but they are not data. Two data rows is still the minimum,
    // which is what the values rule asks and what kept a heading with no values from becoming a table.
    let data_rows = cells
        .iter()
        .skip(2)
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .count();
    if data_rows < 2 {
        return None;
    }
    Some((columns, cells))
}

pub fn as_table(lines: &[String]) -> Option<(Vec<u16>, Vec<Vec<String>>)> {
    if lines.len() < 3 {
        return None;
    }
    let numeric = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '%' | '-' | '+');
    // Cheap pre-filter: a table needs at least three rows holding a digit, and prose blocks almost never do. Checking
    // that before building a `Vec<char>` per row is what keeps a page under the render budget - the allocation cost
    // made `check-render-scale` fail at 13.8 ms against an 11.0 ms limit (round 25).
    // A second signal, and a precise one: `Format-Table` draws a row of dashes under each heading. Measured before it
    // was believed - 4 blocks in 6,774 carry one, and every one is a `Format-Table` output (round 52). It catches the
    // word table the values rule cannot see, and nothing else in the corpus.
    if let Some(table) = as_underlined_table(lines) {
        return Some(table);
    }
    // The third signal, ADR 0009: a grid of single words at fixed columns - `ls -C`, `pip list`. The values rule
    // cannot see these, and ADR 0007's alignment rule was rejected because it also matched vim's help rows; the cell
    // is what separates a grid from a help page, so the cell is what this rule tests. A row may end early where a
    // column runs out - a column-major listing's last row does - but it may not skip a column.
    if let Some(table) = as_word_grid(lines) {
        return Some(table);
    }
    let with_digit = lines
        .iter()
        .filter(|line| line.chars().any(|c| c.is_ascii_digit()))
        .count();
    // A majority of rows must hold a digit, which is the same condition the strips need - asking for all three dropped
    // two real tables whose first row is a heading with no digits (round 25).
    if with_digit * 2 <= lines.len() {
        return None;
    }
    let width = lines.iter().map(|line| line.chars().count()).min()?;
    if width < 8 {
        return None;
    }
    let rows: Vec<Vec<char>> = lines.iter().map(|line| line.chars().collect()).collect();
    let mut strips: Vec<(usize, usize)> = Vec::new();
    let mut col = 0;
    while col < width {
        let holds = rows.iter().filter(|row| numeric(row[col])).count();
        if holds * 2 > rows.len() {
            let mut end = col;
            while end < width
                && rows.iter().filter(|row| numeric(row[end])).count() * 2 > rows.len()
            {
                end += 1;
            }
            if end - col >= 2 {
                strips.push((col, end));
            }
            col = end;
        } else {
            col += 1;
        }
    }
    if strips.len() < 2 {
        return None;
    }
    let columns: Vec<u16> = strips
        .iter()
        .map(|(start, _)| u16::try_from(*start).unwrap_or(u16::MAX))
        .collect();
    let mut cells: Vec<Vec<String>> = Vec::new();
    for row in &rows {
        let mut line_cells: Vec<String> = Vec::new();
        for (index, (start, _)) in strips.iter().enumerate() {
            let end = strips
                .get(index + 1)
                .map(|(next, _)| *next)
                .unwrap_or(width);
            let text: String = row[*start..end.min(width)].iter().collect();
            line_cells.push(text.trim().to_owned());
        }
        cells.push(line_cells);
    }
    Some((columns, cells))
}

/// A grid of single words at fixed columns, with no dash row and no digits to make the values rule fire (ADR 0009).
///
/// `ls -C` draws file names in two or more columns; `pip list` draws a package and its version. Both read as one
/// `Block` until this rule. ADR 0007's alignment rule matched these too, but it also matched vim's help rows, and that
/// is why it was rejected: the difference is the **cell**. A grid's cell is one word; a help row's cell is a sentence.
/// So the rule asks for two or more cells on a majority of rows, every cell a single word, and every row at the same
/// character offsets - and it refuses a block carrying a dash underline, which the signal above owns.
///
/// Measured before it was believed: three `ls -C` screens and one package listing match in the corpus, and no prose
/// block does (`scripts/measure-word-grids.py`). The cheap gate is the same shape as the values rule's digit count:
/// prose rarely carries a run of two spaces in a majority of its rows, so prose pays one scan and no allocations.
fn as_word_grid(lines: &[String]) -> Option<(Vec<u16>, Vec<Vec<String>>)> {
    if lines.len() < 3 {
        return None;
    }
    let spaced = lines.iter().filter(|line| line.contains("  ")).count();
    if spaced * 2 <= lines.len() {
        return None;
    }
    let mut cells: Vec<(Vec<usize>, Vec<String>)> = Vec::with_capacity(lines.len());
    for line in lines {
        // The dash row belongs to the signal above; a grid does not carry one.
        if line.contains("---") {
            return None;
        }
        let (starts, row) = word_cells(line)?;
        if row.is_empty() {
            return None;
        }
        cells.push((
            starts,
            row.into_iter().map(|cell| cell.to_owned()).collect(),
        ));
    }
    // A grid's rows need not be equally long. `ls -C` fills columns top-down, so its last row stops where the
    // shortest column does: five names across and a final row of four is one grid, and a width where the last
    // column holds a single name leaves one cell. Demanding a rectangle made every untruncated listing prose.
    // What a row must do is *start* its cells where the grid's columns are; a row that skips a column holds a
    // different set of columns and is refused, and the grid itself still needs two columns.
    let width = cells.iter().map(|(starts, _)| starts.len()).max()?;
    let (starts, _) = cells.iter().find(|(row, _)| row.len() == width)?;
    let starts = starts.clone();
    if starts.len() < 2 {
        return None;
    }
    if cells.iter().any(|(row, _)| starts[..row.len()] != row[..]) {
        return None;
    }
    let columns: Vec<u16> = starts
        .iter()
        .map(|start| u16::try_from(*start).unwrap_or(u16::MAX))
        .collect();
    Some((columns, cells.into_iter().map(|(_, cells)| cells).collect()))
}

/// The cells of a grid row, with where each starts: runs of two or more spaces separate them, and every cell must be
/// a single word. A row with a multi-word cell, a tab, or an empty edge is not a grid row.
fn word_cells(line: &str) -> Option<(Vec<usize>, Vec<&str>)> {
    let mut starts = Vec::new();
    let mut row = Vec::new();
    let mut index = 0;
    let text = line.trim_end();
    let bytes = text.as_bytes();
    while index < bytes.len() {
        if bytes[index] == b' ' {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && !(bytes[index] == b' ' && bytes.get(index + 1) == Some(&b' '))
        {
            index += 1;
        }
        let cell = &text[start..index];
        let word = !cell.is_empty()
            && cell.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '[' | ']' | '-')
            });
        if !word {
            return None;
        }
        starts.push(start);
        row.push(cell);
    }
    Some((starts, row))
}
