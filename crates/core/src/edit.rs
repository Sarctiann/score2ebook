//! Structural edits on a detected page: merge two items into one, cut one item
//! in two, and reclassify a text block or a region.
//!
//! Every operation keeps the page's invariants: `text` holds the blocks no
//! region owns, `absorbed` the ones a region covers, one region per crop, and
//! the explicit flow refers only to items that still exist. Detection is never
//! re-run, so an edit resists a re-export.

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use crate::model::{
    BlockKind, FlowRef, Page, Rect, Region, RegionKind, RegionSource, TextBlock, TextTranslation,
};
use crate::textflow;

/// Smallest half a cut may leave, in PDF points. Below this the halves are
/// slivers that cannot be aimed at or rendered.
const MIN_HALF: f32 = 4.0;

/// Which list an edit addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Region,
    Text,
}

/// The line a split draws. `Vertical` is an upright line at an x, so the halves
/// sit left and right; `Horizontal` is a flat line at a y, so they sit above
/// and below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// What the editor should select once an edit lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFocus {
    pub kind: ItemKind,
    pub id: u32,
}

impl ItemFocus {
    fn region(id: u32) -> Self {
        Self {
            kind: ItemKind::Region,
            id,
        }
    }

    fn text(id: u32) -> Self {
        Self {
            kind: ItemKind::Text,
            id,
        }
    }
}

/// One structural edit, as the review app posts it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Edit {
    Merge {
        kind: ItemKind,
        ids: [u32; 2],
    },
    Split {
        kind: ItemKind,
        id: u32,
        axis: Axis,
        at: f32,
    },
    /// A region changes kind; `kind: null` turns it back into text, releasing
    /// the blocks it absorbed and removing its pixels from the book.
    Region {
        id: u32,
        kind: Option<RegionKind>,
    },
    /// A text block becomes a figure region that owns it.
    Figure {
        block: u32,
    },
    /// A text block changes kind (prose, heading, caption, …).
    SetKind {
        block: u32,
        kind: BlockKind,
    },
    /// Adds a text block carrying translated text from an image region.
    AddTranslation {
        rect: Rect,
        text: String,
        kind: BlockKind,
        language: String,
        #[serde(default)]
        after: Option<FlowRef>,
    },
}

/// Applies one edit and reports the item to select afterwards.
pub fn apply(page: &mut Page, edit: &Edit) -> Result<Option<ItemFocus>> {
    apply_for(page, edit, false)
}

/// Applies one edit with the ownership rules of the project's detection mode.
pub fn apply_for(page: &mut Page, edit: &Edit, book: bool) -> Result<Option<ItemFocus>> {
    let focus = match edit {
        Edit::Merge {
            kind: ItemKind::Region,
            ids,
        } => Some(ItemFocus::region(merge_regions_in(
            page, ids[0], ids[1], book,
        )?)),
        Edit::Merge {
            kind: ItemKind::Text,
            ids,
        } => {
            let id = merge_text_blocks_in(page, ids[0], ids[1], book)?;
            // The union may have reached into a score, in which case the block
            // just left the text: nothing to select.
            page.text
                .iter()
                .any(|block| block.id == id)
                .then(|| ItemFocus::text(id))
        }
        Edit::Split {
            kind: ItemKind::Region,
            id,
            axis,
            at,
        } => {
            split_region_in(page, *id, *axis, *at, book)?;
            Some(ItemFocus::region(*id))
        }
        Edit::Split {
            kind: ItemKind::Text,
            id,
            axis,
            at,
        } => {
            split_text_block_in(page, *id, *axis, *at, book)?;
            page.text
                .iter()
                .any(|block| block.id == *id)
                .then(|| ItemFocus::text(*id))
        }
        Edit::Region {
            id,
            kind: Some(kind),
        } => {
            set_region_kind_in(page, *id, *kind, book)?;
            Some(ItemFocus::region(*id))
        }
        Edit::Region { id, kind: None } => {
            region_to_text_in(page, *id, book)?.map(ItemFocus::text)
        }
        Edit::Figure { block } => Some(ItemFocus::region(block_to_figure_in(page, *block, book)?)),
        Edit::SetKind { block, kind } => {
            set_block_kind(page, *block, *kind)?;
            Some(ItemFocus::text(*block))
        }
        Edit::AddTranslation {
            rect,
            text,
            kind,
            language,
            after,
        } => {
            let id = add_translation(page, *rect, text, *kind, language, after.as_ref())?;
            Some(ItemFocus::text(id))
        }
    };
    Ok(focus)
}

/// Validates the text block ids a page-translation update wants to mark.
/// Code listings are source text and are never translation targets.
pub fn validate_translation_blocks(page: &Page, ids: &[u32]) -> Result<()> {
    for id in ids {
        let Some(block) = page.text.iter().find(|block| block.id == *id) else {
            bail!("no text block {id} on this page");
        };
        if block.kind == BlockKind::Code {
            bail!("block {id} is a code listing and is not translatable");
        }
    }
    Ok(())
}

/// Adds a translated block next to an existing block or region, without
/// absorbing it into any image region.
pub fn add_translation(
    page: &mut Page,
    rect: Rect,
    text: &str,
    kind: BlockKind,
    language: &str,
    after: Option<&FlowRef>,
) -> Result<u32> {
    let Some(suffix) = text.strip_prefix("<<traducción>>") else {
        bail!("translation block must start with <<traducción>>");
    };
    if !suffix.chars().next().is_some_and(char::is_whitespace) || suffix.trim().is_empty() {
        bail!("translation block must start with <<traducción>>");
    }
    if !matches!(
        kind,
        BlockKind::Prose | BlockKind::Caption | BlockKind::Note | BlockKind::Footnote
    ) {
        bail!("translation block kind must be prose, caption, note or footnote");
    }
    let (page_width, page_height) = page.size;
    let finite = rect.x0.is_finite()
        && rect.y0.is_finite()
        && rect.x1.is_finite()
        && rect.y1.is_finite();
    if !finite
        || rect.x1 <= rect.x0
        || rect.y1 <= rect.y0
        || rect.x0 < 0.0
        || rect.y0 < 0.0
        || rect.x1 > page_width
        || rect.y1 > page_height
    {
        bail!("translation block must be placed outside image regions");
    }
    if page
        .regions
        .iter()
        .any(|region| rect.intersects(&region.rect))
    {
        bail!("translation block must be placed outside image regions");
    }
    match after {
        Some(FlowRef::Text { block }) if !page.text.iter().any(|item| item.id == *block) => {
            bail!("no text block {block} on this page");
        }
        Some(FlowRef::Region { region }) if !page.regions.iter().any(|item| item.id == *region) => {
            bail!("no region {region} on this page");
        }
        _ => {}
    }

    let new_id = next_text_id(page);
    let source_block = match after {
        Some(FlowRef::Text { block }) => Some(*block),
        Some(FlowRef::Region { region }) => Some(*region),
        None => None,
    };

    let order: Vec<usize> = (0..page.text.len()).collect();
    let resolved = textflow::resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref());
    let mut flow: Vec<FlowRef> = resolved
        .into_iter()
        .map(|item| match item {
            textflow::FlowItem::Text { block } => FlowRef::Text {
                block: page.text[block].id,
            },
            textflow::FlowItem::Figure { region } => FlowRef::Region {
                region: page.regions[region].id,
            },
        })
        .collect();
    let new_ref = FlowRef::Text { block: new_id };
    match after {
        Some(reference) => {
            if let Some(position) = flow.iter().position(|item| item == reference) {
                flow.insert(position + 1, new_ref);
            } else {
                flow.push(new_ref);
            }
        }
        None => flow.push(new_ref),
    }

    page.text.push(TextBlock {
        id: new_id,
        rect,
        text: text.to_owned(),
        kind,
        translation: Some(TextTranslation {
            language: language.to_owned(),
            added: true,
            source_block,
        }),
    });
    page.flow = Some(flow);
    Ok(new_id)
}

/// Replaces the text strings of a page's blocks in place, preserving ids,
/// geometry, kinds and translation flags.
pub fn set_text(page: &mut Page, texts: &[String]) -> Result<()> {
    if texts.len() != page.text.len() {
        bail!("expected {} texts, got {}", page.text.len(), texts.len());
    }
    for (block, text) in page.text.iter_mut().zip(texts) {
        block.text = text.clone();
    }
    Ok(())
}

/// Joins two text blocks of one page into the earlier one.
///
/// The survivor keeps the id and the kind of the block that comes first in the
/// page, so a saved flow that mentioned either block still resolves; the text
/// is concatenated in reading order.
pub fn merge_text_blocks(page: &mut Page, a: u32, b: u32) -> Result<u32> {
    merge_text_blocks_in(page, a, b, false)
}

fn merge_text_blocks_in(page: &mut Page, a: u32, b: u32, book: bool) -> Result<u32> {
    let first = position_of_text(page, a)?;
    let second = position_of_text(page, b)?;
    if first == second {
        bail!("a text block cannot merge with itself");
    }
    let (keep, drop) = (first.min(second), first.max(second));
    let dropped = page.text.remove(drop);
    let dropped_id = dropped.id;
    let kept_id = {
        let kept = &mut page.text[keep];
        kept.rect = kept.rect.union(&dropped.rect);
        kept.text = join_text(&kept.text, &dropped.text);
        kept.id
    };

    replace_flow(page, &text_ref(dropped_id), &[text_ref(kept_id)]);

    // The union can reach into a score: let absorption see the new box.
    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);
    Ok(kept_id)
}

/// Joins two regions of the same kind into the earlier one, over their union.
///
/// The survivor keeps its id and takes the union rectangle, the systems of
/// both halves and the caption of whichever half had one. The crop is then
/// rendered from the union by everyone downstream.
pub fn merge_regions(page: &mut Page, a: u32, b: u32) -> Result<u32> {
    merge_regions_in(page, a, b, false)
}

fn merge_regions_in(page: &mut Page, a: u32, b: u32, book: bool) -> Result<u32> {
    let first = position_of_region(page, a)?;
    let second = position_of_region(page, b)?;
    if first == second {
        bail!("a region cannot merge with itself");
    }
    if page.regions[first].kind != page.regions[second].kind {
        bail!("two regions of a different kind cannot merge");
    }
    let (keep, drop) = (first.min(second), first.max(second));
    let dropped = page.regions.remove(drop);
    let dropped_id = dropped.id;
    let kept_id = {
        let kept = &mut page.regions[keep];
        kept.rect = kept.rect.union(&dropped.rect);
        for id in dropped.system_ids {
            if !kept.system_ids.contains(&id) {
                kept.system_ids.push(id);
            }
        }
        kept.system_ids.sort_unstable();
        if kept.caption.is_none() {
            kept.caption = dropped.caption;
        }
        if kept.angle_deg.is_none() {
            kept.angle_deg = dropped.angle_deg;
        }
        kept.source = RegionSource::Edited;
        kept.id
    };

    replace_flow(page, &region_ref(dropped_id), &[region_ref(kept_id)]);

    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);
    Ok(kept_id)
}

/// Cuts one region in two along a line. Both halves keep the region's kind and
/// angle; the systems go to the half that holds their centre.
pub fn split_region(page: &mut Page, id: u32, axis: Axis, at: f32) -> Result<()> {
    split_region_in(page, id, axis, at, false)
}

fn split_region_in(page: &mut Page, id: u32, axis: Axis, at: f32, book: bool) -> Result<()> {
    let position = position_of_region(page, id)?;
    let original = page.regions[position].clone();
    let (first_rect, second_rect) = cut(original.rect, axis, at)?;
    let new_id = next_region_id(page);

    let mut first = original.clone();
    first.rect = first_rect;
    first.system_ids.clear();
    first.source = RegionSource::Manual;
    let mut second = original.clone();
    second.id = new_id;
    second.rect = second_rect;
    second.system_ids.clear();
    second.source = RegionSource::Manual;

    for system in &original.system_ids {
        let into_first = match page.systems.get(*system as usize) {
            Some(system) => contains(&first_rect, system.rect.centre()),
            None => true,
        };
        if into_first {
            first.system_ids.push(*system);
        } else {
            second.system_ids.push(*system);
        }
    }

    if let Some(caption) = original.caption.clone() {
        let target = caption_target(page, &caption, &first_rect, &second_rect);
        if target == 0 {
            first.caption = Some(caption);
            second.caption = None;
        } else {
            first.caption = None;
            second.caption = Some(caption);
        }
    }

    page.regions[position] = first;
    page.regions.insert(position + 1, second);

    replace_flow(page, &region_ref(id), &[region_ref(id), region_ref(new_id)]);
    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);
    Ok(())
}

/// Cuts one text block in two along a line.
///
/// The words go to the halves in reading order, in proportion to the area each
/// half keeps: a taller half on a horizontal cut, a wider half on a vertical
/// one. Detection stores a block's text without its per-word geometry, so this
/// is the best a boundary can do; the halves stay editable afterwards.
pub fn split_text_block(page: &mut Page, id: u32, axis: Axis, at: f32) -> Result<()> {
    split_text_block_in(page, id, axis, at, false)
}

fn split_text_block_in(page: &mut Page, id: u32, axis: Axis, at: f32, book: bool) -> Result<()> {
    let position = position_of_text(page, id)?;
    let original = page.text[position].clone();
    let (first_rect, second_rect) = cut(original.rect, axis, at)?;

    let total = original.rect.area();
    let share = if total > 0.0 {
        first_rect.area() / total
    } else {
        0.5
    };
    let Some((first_text, second_text)) = split_words(&original.text, share) else {
        bail!("a block needs at least two words to split: the second half would be empty");
    };

    let new_id = next_text_id(page);
    let mut first = original.clone();
    first.rect = first_rect;
    first.text = first_text;
    let mut second = original;
    second.id = new_id;
    second.rect = second_rect;
    second.text = second_text;

    page.text[position] = first;
    page.text.insert(position + 1, second);

    replace_flow(page, &text_ref(id), &[text_ref(id), text_ref(new_id)]);
    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);
    Ok(())
}

/// Switches a region between score and figure.
///
/// A score holds the blocks whose centre falls inside it; a figure owns every
/// block it touches. The difference is what makes this worth a command: a
/// caption a figure swallowed comes back as text when the region becomes a
/// score, and the other way round.
pub fn set_region_kind(page: &mut Page, id: u32, kind: RegionKind) -> Result<()> {
    set_region_kind_in(page, id, kind, false)
}

fn set_region_kind_in(page: &mut Page, id: u32, kind: RegionKind, book: bool) -> Result<()> {
    let position = position_of_region(page, id)?;
    if page.regions[position].kind != kind {
        page.regions[position].kind = kind;
        page.regions[position].source = RegionSource::Edited;
    }
    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);
    Ok(())
}

/// Turns a region back into text: the crop leaves the book and the blocks it
/// absorbed return to the page, at the region's place in the flow.
pub fn region_to_text(page: &mut Page, id: u32) -> Result<Option<u32>> {
    region_to_text_in(page, id, false)
}

fn region_to_text_in(page: &mut Page, id: u32, book: bool) -> Result<Option<u32>> {
    let position = position_of_region(page, id)?;
    page.regions.remove(position);

    let absorbed: std::collections::HashSet<u32> =
        page.absorbed.iter().map(|block| block.id).collect();
    textflow::reabsorb_for(page, book);
    let released: Vec<u32> = page
        .text
        .iter()
        .map(|block| block.id)
        .filter(|block| absorbed.contains(block))
        .collect();

    let released_refs: Vec<FlowRef> = released.iter().map(|block| text_ref(*block)).collect();
    replace_flow(page, &region_ref(id), &released_refs);
    textflow::prune_flow(page);
    Ok(released.first().copied())
}

/// Changes one text block's kind.
///
/// The saved flow needs no fix-up: running headers are filtered when the flow
/// resolves, and a block that stops being a header re-enters the flow by
/// geometry.
pub fn set_block_kind(page: &mut Page, id: u32, kind: BlockKind) -> Result<()> {
    let position = position_of_text(page, id)?;
    page.text[position].kind = kind;
    Ok(())
}

/// Turns a text block into a figure region drawn over it. The block leaves the
/// text flow: its pixels and its glyphs now belong to the image, which is what
/// keeps a diagram's labels inside the diagram.
pub fn block_to_figure(page: &mut Page, block: u32) -> Result<u32> {
    block_to_figure_in(page, block, false)
}

fn block_to_figure_in(page: &mut Page, block: u32, book: bool) -> Result<u32> {
    let position = position_of_text(page, block)?;
    let rect = page.text[position].rect;
    let id = next_region_id(page);
    page.regions.push(Region {
        id,
        kind: RegionKind::Figure,
        rect,
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Manual,
        angle_deg: None,
        math: None,
    });

    textflow::reabsorb_for(page, book);
    replace_flow(page, &text_ref(block), &[region_ref(id)]);
    textflow::prune_flow(page);
    Ok(id)
}

fn position_of_text(page: &Page, id: u32) -> Result<usize> {
    page.text
        .iter()
        .position(|block| block.id == id)
        .ok_or_else(|| anyhow!("no text block {id} on this page"))
}

fn position_of_region(page: &Page, id: u32) -> Result<usize> {
    page.regions
        .iter()
        .position(|region| region.id == id)
        .ok_or_else(|| anyhow!("no region {id} on this page"))
}

fn next_text_id(page: &Page) -> u32 {
    page.text
        .iter()
        .chain(&page.absorbed)
        .map(|block| block.id)
        .max()
        .unwrap_or(0)
        + 1
}

fn next_region_id(page: &Page) -> u32 {
    page.regions
        .iter()
        .map(|region| region.id)
        .max()
        .unwrap_or(0)
        + 1
}

fn text_ref(block: u32) -> FlowRef {
    FlowRef::Text { block }
}

fn region_ref(region: u32) -> FlowRef {
    FlowRef::Region { region }
}

fn contains(rect: &Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.x0 && x <= rect.x1 && y >= rect.y0 && y <= rect.y1
}

/// Cuts `rect` in two along `axis` at `at`, refusing a cut that would leave a
/// sliver on either side.
fn cut(rect: Rect, axis: Axis, at: f32) -> Result<(Rect, Rect)> {
    if !at.is_finite() {
        bail!("the cut position is not a number");
    }
    let (low, high) = match axis {
        Axis::Vertical => (rect.x0, rect.x1),
        Axis::Horizontal => (rect.y0, rect.y1),
    };
    if at < low + MIN_HALF || at > high - MIN_HALF {
        bail!(
            "the cut at {at:.1} is too close to the edge: a half needs {MIN_HALF:.0} pt of {:.1}",
            high - low
        );
    }
    Ok(match axis {
        Axis::Vertical => (
            Rect::new(rect.x0, rect.y0, at, rect.y1),
            Rect::new(at, rect.y0, rect.x1, rect.y1),
        ),
        Axis::Horizontal => (
            Rect::new(rect.x0, rect.y0, rect.x1, at),
            Rect::new(rect.x0, at, rect.x1, rect.y1),
        ),
    })
}

fn join_text(first: &str, second: &str) -> String {
    match (first.trim(), second.trim()) {
        ("", second) => second.to_owned(),
        (first, "") => first.to_owned(),
        (first, second) => format!("{first} {second}"),
    }
}

/// Splits the words of `text` in two, at the boundary closest to `share`.
/// `None` when there is no word for the second half.
fn split_words(text: &str, share: f32) -> Option<(String, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let count = ((words.len() as f32) * share.clamp(0.0, 1.0)).round() as usize;
    let count = count.clamp(1, words.len() - 1);
    Some((words[..count].join(" "), words[count..].join(" ")))
}

/// Where a region's caption belongs after a cut: the half that holds the
/// caption block, when it can be found; the first half otherwise.
fn caption_target(page: &Page, caption: &str, first: &Rect, second: &Rect) -> u8 {
    let found = page
        .text
        .iter()
        .chain(&page.absorbed)
        .find(|block| block.text.trim() == caption.trim())
        .map(|block| block.rect.centre());
    match found {
        Some(centre) if !contains(first, centre) && contains(second, centre) => 1,
        _ => 0,
    }
}

/// Replaces one flow reference with none, one or several, keeping the order of
/// everything else. A flow that was never saved is left alone: the derived
/// order picks the new items up on its own.
fn replace_flow(page: &mut Page, needle: &FlowRef, replacement: &[FlowRef]) {
    let Some(flow) = page.flow.take() else {
        return;
    };
    let mut next: Vec<FlowRef> = Vec::with_capacity(flow.len() + replacement.len());
    for reference in flow {
        let items: &[FlowRef] = if &reference == needle {
            replacement
        } else {
            std::slice::from_ref(&reference)
        };
        for item in items {
            if !next.contains(item) {
                next.push(item.clone());
            }
        }
    }
    page.flow = Some(next);
}
