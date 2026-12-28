//! The pipeline: PDF in, decisions out.

use anyhow::Result;

use crate::classify::{classify, probe};
use crate::columns::detect_columns;
use crate::epub::{Chapter, ChapterItem, EpubBook};
use crate::model::{
    BlockKind, ColorMode, Document, Meta, Page as ModelPage, PageKind, Rect, Region, RegionKind,
    RegionSource, System, TextBlock,
};
use crate::ocr;
use crate::pdf::{Gray8, PdfDoc, Rgb8};
use crate::raster::page_raster;
use crate::regions::{attach_captions, build_regions, staff_bounds};
use crate::render::{
    apply_kaleido, crop_from_page, crop_from_page_color, crop_rotated_from_page,
    crop_rotated_from_page_color, render_region, render_region_color, Image,
};
use crate::scan;
use crate::selection::PageSelection;
use crate::staves::find_staves_with_band;
use crate::systems::{
    group_systems_with_gap, merge_across_gutter, merge_short_systems, GROUP_GAP_STAFF_HEIGHTS,
    SCAN_GROUP_GAP_STAFF_HEIGHTS,
};
use crate::textflow::{absorb, build_blocks, order, resolve_flow, FlowItem};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub dpi: f32,
    pub target_width_px: u32,
    pub screen_px_height: u32,
    pub color_mode: ColorMode,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            dpi: 300.0,
            target_width_px: 1400,
            screen_px_height: 1872,
            color_mode: ColorMode::Grayscale,
        }
    }
}
/// Prose that sits beside a system, on its vertical band and outside its staves,
/// is an annotation tied to the example: it renders as a note, not as body text.
fn mark_side_notes(blocks: &mut [TextBlock], systems: &[System]) {
    for block in blocks {
        if block.kind != BlockKind::Prose {
            continue;
        }

        // A lone word or a lowercase continuation beside a system is a wrapped
        // line of the body text, not a note of its own.
        let starts_sentence = block
            .text
            .trim_start()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_uppercase());
        if !starts_sentence
            || (block.text.split_whitespace().count() < 2 && block.rect.width() < 80.0)
        {
            continue;
        }

        let beside = systems.iter().any(|system| {
            let vertical = block.rect.y1.min(system.rect.y1) - block.rect.y0.max(system.rect.y0);
            if vertical <= 0.0 {
                return false;
            }

            let staff_x0 = system
                .staves
                .iter()
                .map(|staff| staff.x0)
                .fold(f32::MAX, f32::min);
            let staff_x1 = system
                .staves
                .iter()
                .map(|staff| staff.x1)
                .fold(f32::MIN, f32::max);

            block.rect.x1 <= staff_x0 - 8.0 || block.rect.x0 >= staff_x1 + 8.0
        });

        if beside {
            block.kind = BlockKind::Note;
        }
    }
}

pub fn detect(pdf: &PdfDoc, opts: &Options) -> Result<Document> {
    detect_pages(pdf, opts, None)
}

pub fn detect_pages(
    pdf: &PdfDoc,
    opts: &Options,
    selection: Option<&PageSelection>,
) -> Result<Document> {
    detect_pages_streaming(pdf, opts, selection, &mut |_| {})
}

/// A document with every selected page in place but nothing detected yet.
pub fn skeleton_document(pdf: &PdfDoc, selection: Option<&PageSelection>) -> Result<Document> {
    if let Some(selection) = selection {
        selection.validate(pdf.page_count()? as u32)?;
    }
    let mut pages = Vec::new();
    for index in 0..pdf.page_count()? {
        if selection.is_some_and(|selection| !selection.contains(index as u32)) {
            continue;
        }
        let page = pdf.page(index)?;
        let (width, height) = page.size();
        pages.push(ModelPage {
            index: index as u32,
            size: (width, height),
            kind: PageKind::Vector,
            columns: Vec::new(),
            text: Vec::new(),
            systems: Vec::new(),
            regions: Vec::new(),
            absorbed_blocks: 0,
            absorbed: Vec::new(),
            skew_deg: 0.0,
            findings: Vec::new(),
            review: crate::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
        });
    }
    Ok(Document {
        source: String::new(),
        meta: Meta {
            title: String::new(),
            author: None,
        },
        pages,
        chapters: Vec::new(),
    })
}

/// Same pipeline as `detect_pages`, but every page is handed to `on_page` as
/// soon as its model is final for that page, before the cross-page passes.
pub fn detect_pages_streaming(
    pdf: &PdfDoc,
    opts: &Options,
    selection: Option<&PageSelection>,
    on_page: &mut dyn FnMut(&ModelPage),
) -> Result<Document> {
    if let Some(selection) = selection {
        selection.validate(pdf.page_count()? as u32)?;
    }

    let mut pages = Vec::new();
    let mut filled_fractions = Vec::new();

    for index in 0..pdf.page_count()? {
        if selection.is_some_and(|selection| !selection.contains(index as u32)) {
            continue;
        }

        let page = pdf.page(index)?;
        let page_count = pdf.page_count()?;
        let probed = probe(pdf, index)?;
        let kind = classify(&probed);

        let (raster, words, size, band, skew_deg) = if kind == PageKind::Scanned {
            let (raster, skew_deg) = scan::ocr_source(pdf, index)?;
            let size = (
                raster.width as f32 / raster.scale,
                raster.height as f32 / raster.scale,
            );
            ocr::set_current_page(index as u32);
            let mut words = ocr::words(&raster, "spa")?;
            crate::review::repair_drop_cap_words(&mut words, &raster);
            (raster, words, size, 2, skew_deg)
        } else {
            let raster = page_raster(pdf, index, 200.0)?;
            (raster, page.words()?, page.size(), 1, 0.0)
        };

        let columns = detect_columns(&raster, size);
        let px_per_pt = opts.target_width_px as f32 / columns.first().map_or(1.0, |c| c.width());

        let mut systems = Vec::new();
        let gap = if kind == PageKind::Scanned {
            SCAN_GROUP_GAP_STAFF_HEIGHTS
        } else {
            GROUP_GAP_STAFF_HEIGHTS
        };
        for column in &columns {
            let staves = find_staves_with_band(&raster, *column, band);
            systems.extend(group_systems_with_gap(staves, *column, &raster, gap));
        }
        systems = merge_across_gutter(systems);

        let mut raw_blocks = build_blocks(words, size);
        if kind == PageKind::Scanned {
            crate::review::repair_drop_caps(&mut raw_blocks, &raster);
        }
        systems = merge_short_systems(systems, opts.screen_px_height, px_per_pt, &raw_blocks);
        mark_side_notes(&mut raw_blocks, &systems);

        // One region per system. A system that crosses the gutter gets the union
        // of the columns it touches, not a single column's clamp.
        let mut regions: Vec<Region> = Vec::new();
        for (index, system) in systems.iter().enumerate() {
            let (cx, _) = system.rect.centre();
            let column = columns
                .iter()
                .find(|column| cx >= column.x0 && cx <= column.x1)
                .or_else(|| columns.first())
                .copied()
                .unwrap_or(Rect::new(0.0, 0.0, size.0, size.1));

            let staffs = staff_bounds(system);
            let up_limit = index
                .checked_sub(1)
                .and_then(|prev| systems.get(prev))
                .map(|prev| (staff_bounds(prev).y1 + staffs.y0) / 2.0);
            let down_limit = systems
                .get(index + 1)
                .map(|next| (staffs.y1 + staff_bounds(next).y0) / 2.0);

            let system_slice = std::slice::from_ref(system);
            for mut region in build_regions(system_slice, &raw_blocks, column, &raster) {
                region.id = regions.len() as u32 + 1;
                // `build_regions` sees a one-system slice, so its index is
                // always 0; the page-level system index is this loop's.
                region.system_ids = vec![index as u32];
                region.rect = Rect::new(
                    region.rect.x0,
                    up_limit.map_or(region.rect.y0, |limit| region.rect.y0.max(limit)),
                    region.rect.x1,
                    down_limit.map_or(region.rect.y1, |limit| region.rect.y1.min(limit)),
                );
                regions.push(region);
            }
        }

        if kind == PageKind::Scanned {
            let first_id = regions.len() as u32 + 1;
            let figures = crate::figures::detect_scanned_figures(
                &raster,
                size,
                &raw_blocks,
                &regions,
                first_id,
            );
            regions.extend(figures);
        }

        attach_captions(&mut regions, &raw_blocks);

        let (absorbed, dropped) = absorb(raw_blocks, &regions);
        let absorbed_blocks = dropped.len() as u32;

        let reading_order = order(&absorbed, &columns);
        let text: Vec<_> = reading_order
            .into_iter()
            .map(|index| absorbed[index].clone())
            .collect();

        let mut page_model = ModelPage {
            index: index as u32,
            size,
            kind,
            columns,
            text,
            systems,
            regions,
            absorbed_blocks,
            absorbed: dropped,
            skew_deg,
            findings: Vec::new(),
            review: crate::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
        };

        // A book's first page is its cover: one image, never cropped text.
        if index == 0 && page_count > 1 {
            let rect = Rect::new(0.0, 0.0, size.0, size.1);
            let cover = Region {
                id: 1,
                kind: RegionKind::Figure,
                rect,
                system_ids: Vec::new(),
                caption: None,
                source: RegionSource::Auto,
                angle_deg: None,
            };
            let mut blocks = std::mem::take(&mut page_model.text);
            blocks.extend(std::mem::take(&mut page_model.absorbed));
            let (kept, dropped) = absorb(blocks, std::slice::from_ref(&cover));
            page_model.text = kept;
            page_model.absorbed_blocks = dropped.len() as u32;
            page_model.absorbed = dropped;
            page_model.regions = vec![cover];
            page_model.systems.clear();
        }

        if kind == PageKind::Vector && page.rotation() == 0 && (index != 0 || page_count == 1) {
            let images = page.image_rects().unwrap_or_default();
            let drawings = page.drawing_groups().unwrap_or_default();
            crate::review::attach_figure(&mut page_model, size, &images, &drawings);
        }

        if kind == PageKind::Scanned {
            crate::review::attach_drop_cap(&mut page_model, &raster);
        }

        filled_fractions.push(if kind == PageKind::Scanned {
            raster.filled_fraction()
        } else {
            0.0
        });
        on_page(&page_model);
        pages.push(page_model);
    }

    crate::furniture::drop_page_furniture(&mut pages);
    let front_matter_end = crate::chapters::front_matter_end(&pages);
    if let Some(end) = front_matter_end {
        for page in &mut pages[..end] {
            page.findings
                .retain(|finding| finding.kind != crate::model::FindingKind::PossibleFigure);
        }
    }
    image_fallbacks(&mut pages, &filled_fractions, front_matter_end.unwrap_or(0));
    let outline = pdf.outline_marks()?;
    let chapters = if outline.is_empty() {
        crate::chapters::marks(&pages)
    } else {
        let indices: std::collections::HashSet<u32> = pages.iter().map(|page| page.index).collect();
        outline
            .into_iter()
            .filter(|(page, _)| indices.contains(page))
            .filter(|(page, title)| {
                pages
                    .iter()
                    .find(|candidate| candidate.index == *page)
                    .is_none_or(|candidate| {
                        crate::chapters::outline_entry_matches(candidate, title)
                    })
            })
            .map(|(page, title)| crate::model::ChapterMark { page, title })
            .collect()
    };
    crate::review::attach_invariants(&mut pages);

    Ok(Document {
        source: String::new(),
        meta: Meta {
            title: String::new(),
            author: None,
        },
        pages,
        chapters,
    })
}

/// A scanned page with almost no text and a large filled panel is a shaded
/// table or a photo, not a page the OCR can represent. Make it one image.
const IMAGE_FALLBACK_WORDS: usize = 30;
const IMAGE_FALLBACK_FILLED: f32 = 0.02;

fn image_fallbacks(pages: &mut [ModelPage], filled: &[f32], start: usize) {
    for (index, page) in pages.iter_mut().enumerate().skip(start) {
        if page.kind != PageKind::Scanned || !page.regions.is_empty() {
            continue;
        }
        let words: usize = page
            .text
            .iter()
            .map(|block| block.text.split_whitespace().count())
            .sum();
        if words >= IMAGE_FALLBACK_WORDS
            || filled.get(index).copied().unwrap_or(0.0) <= IMAGE_FALLBACK_FILLED
        {
            continue;
        }

        let figure = Region {
            id: 1,
            kind: RegionKind::Figure,
            rect: Rect::new(0.0, 0.0, page.size.0, page.size.1),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
        };
        let mut blocks = std::mem::take(&mut page.text);
        blocks.extend(std::mem::take(&mut page.absorbed));
        let (kept, dropped) = absorb(blocks, std::slice::from_ref(&figure));
        page.text = kept;
        page.absorbed_blocks = dropped.len() as u32;
        page.absorbed = dropped;
        page.regions = vec![figure];
        page.systems.clear();
        page.findings.retain(|finding| {
            !matches!(
                finding.kind,
                crate::model::FindingKind::MissingDropCap
                    | crate::model::FindingKind::PageImageDropped
            )
        });
    }
}

pub fn render_all(pdf: &PdfDoc, doc: &Document, opts: &Options) -> Result<Vec<(u32, Image)>> {
    let mut crops = Vec::new();
    let mut id = 0u32;

    for page in &doc.pages {
        for image in render_page_crops(pdf, page, opts)? {
            crops.push((id, image));
            id += 1;
        }
    }

    Ok(crops)
}

/// Residual angle of every region on a scanned page, measured on the deskewed
/// canvas: the staff's fit for systems. A figure has no staff of its own, so it
/// keeps whatever angle the user set.
fn scan_angles(page: &ModelPage) -> Vec<f32> {
    page.regions
        .iter()
        .map(|region| region_angle(page, region))
        .collect()
}

fn region_angle(page: &ModelPage, region: &Region) -> f32 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for id in &region.system_ids {
        if let Some(system) = page.systems.get(*id as usize) {
            sum += system.angle_deg;
            count += 1;
        }
    }
    if count == 0 {
        return 0.0;
    }
    // A system's own staff fit is the only trusted angle for scans; the
    // projection over a band also locks onto labels and text, which would
    // tilt straight systems.
    sum / count as f32
}

/// Crops every region of one page, in region order. The review app uses this
/// for its per-region inspector; `render_all` uses it for the whole book.
pub fn render_page_crops(pdf: &PdfDoc, page: &ModelPage, opts: &Options) -> Result<Vec<Image>> {
    if page.regions.is_empty() {
        return Ok(Vec::new());
    }

    enum Pixels {
        Gray(Gray8),
        Rgb(Rgb8),
    }

    let scale = opts.dpi / 72.0;
    let scanned = page.kind == PageKind::Scanned;
    let color = opts.color_mode != ColorMode::Grayscale;

    // One page render for every crop on the page. Vector pages with tilted
    // systems re-render from the PDF; scans sample the deskewed canvas through
    // the residual angle of each region.
    let (pixels, page_scale, native_dpi, region_angles) = if scanned {
        let dpi = scan::image_dpi(pdf, page.index as usize)?;
        let angles = scan_angles(page);
        if color {
            let rgb = scan::deskewed_raster_color(pdf, page.index as usize, dpi, page.skew_deg)?;
            (Pixels::Rgb(rgb), dpi / 72.0, dpi, angles)
        } else {
            let raster = scan::deskewed_raster(pdf, page.index as usize, dpi, page.skew_deg)?;
            (
                Pixels::Gray(Gray8 {
                    width: raster.width,
                    height: raster.height,
                    data: raster.data,
                }),
                raster.scale,
                dpi,
                angles,
            )
        }
    } else if color {
        (
            Pixels::Rgb(
                pdf.page(page.index as usize)?
                    .pixmap_color([scale, 0.0, 0.0, scale, 0.0, 0.0])?,
            ),
            scale,
            opts.dpi,
            Vec::new(),
        )
    } else {
        (
            Pixels::Gray(
                pdf.page(page.index as usize)?
                    .pixmap([scale, 0.0, 0.0, scale, 0.0, 0.0])?,
            ),
            scale,
            opts.dpi,
            Vec::new(),
        )
    };

    let kaleido = opts.color_mode == ColorMode::Kaleido3;
    let mut crops = Vec::new();

    for (region_index, region) in page.regions.iter().enumerate() {
        let automatic = if scanned {
            region_angles[region_index]
        } else {
            region
                .system_ids
                .first()
                .and_then(|index| page.systems.get(*index as usize))
                .map_or(0.0, |system| system.angle_deg)
        };
        // A manual angle always wins over the detected one.
        let angle = region.angle_deg.unwrap_or(automatic);
        // Scans ignore a tenth of a degree; vector systems keep the old, finer
        // threshold so their rendering does not change.
        let skewed = if scanned {
            angle.abs() > 0.1
        } else {
            angle.abs() > 0.01
        };

        let image = match &pixels {
            Pixels::Gray(page_image) => Image::Gray(if scanned && skewed {
                crop_rotated_from_page(
                    page_image,
                    page_scale,
                    region.rect,
                    angle,
                    opts.target_width_px,
                    native_dpi,
                )?
            } else if skewed {
                render_region(
                    pdf,
                    page.index as usize,
                    region.rect,
                    angle,
                    opts.target_width_px,
                    opts.dpi,
                )?
            } else {
                crop_from_page(
                    page_image,
                    page_scale,
                    region.rect,
                    opts.target_width_px,
                    native_dpi,
                )?
            }),
            Pixels::Rgb(page_image) => {
                let mut rgb = if scanned && skewed {
                    crop_rotated_from_page_color(
                        page_image,
                        page_scale,
                        region.rect,
                        angle,
                        opts.target_width_px,
                        native_dpi,
                    )?
                } else if skewed {
                    render_region_color(
                        pdf,
                        page.index as usize,
                        region.rect,
                        angle,
                        opts.target_width_px,
                        opts.dpi,
                    )?
                } else {
                    crop_from_page_color(
                        page_image,
                        page_scale,
                        region.rect,
                        opts.target_width_px,
                        native_dpi,
                    )?
                };
                if kaleido {
                    apply_kaleido(&mut rgb);
                }
                Image::Rgb(rgb)
            }
        };

        crops.push(image);
    }

    Ok(crops)
}

pub fn build_epub(doc: &Document, crops: &[(u32, Image)], language: &str) -> Result<EpubBook> {
    let expected: usize = doc.pages.iter().map(|page| page.regions.len()).sum();
    if expected != crops.len() {
        anyhow::bail!(
            "expected one crop per region ({expected}), got {}",
            crops.len()
        );
    }

    let mut marks = if doc.chapters.is_empty() {
        crate::chapters::legacy_marks(doc)
    } else {
        doc.chapters.clone()
    };
    marks.sort_by_key(|mark| mark.page);

    let mut chapters: Vec<Chapter> = Vec::new();
    let mut current = Chapter {
        title: doc.meta.title.clone(),
        items: Vec::new(),
    };
    let mut base = 0usize;
    let mut next_mark = 0usize;

    for page in &doc.pages {
        while marks
            .get(next_mark)
            .is_some_and(|mark| mark.page == page.index)
        {
            let mark = &marks[next_mark];
            next_mark += 1;
            if current.items.is_empty() {
                current.title = mark.title.clone();
            } else {
                chapters.push(std::mem::replace(
                    &mut current,
                    Chapter {
                        title: mark.title.clone(),
                        items: Vec::new(),
                    },
                ));
            }
        }

        let order: Vec<usize> = (0..page.text.len()).collect();
        let flow = resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref());
        for item in flow {
            match item {
                FlowItem::Text { block } => {
                    let block = &page.text[block];
                    match block.kind {
                        BlockKind::RunningHeader => {}
                        BlockKind::Heading => current.items.push(ChapterItem::Heading {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                        BlockKind::Subheading => {
                            current.items.push(ChapterItem::Subheading {
                                text: block.text.clone(),
                                page: page.index,
                            });
                        }
                        BlockKind::ListItem => current.items.push(ChapterItem::ListItem {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                        BlockKind::Note => current.items.push(ChapterItem::Note {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                        BlockKind::Footnote => current.items.push(ChapterItem::Footnote {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                        BlockKind::Caption => current.items.push(ChapterItem::Caption {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                        _ => current.items.push(ChapterItem::Paragraph {
                            text: block.text.clone(),
                            page: page.index,
                        }),
                    }
                }
                FlowItem::Figure { region } => {
                    let crop_id = (base + region) as u32;
                    let figure = &page.regions[region];
                    let (_, image) = crops
                        .iter()
                        .find(|(id, _)| *id == crop_id)
                        .ok_or_else(|| anyhow::anyhow!("missing crop for region {crop_id}"))?;
                    let png = image.encode_png()?;
                    current.items.push(ChapterItem::Image {
                        id: format!("r{crop_id}"),
                        png,
                        alt: figure_alt(figure, language),
                        page: page.index,
                    });
                }
            }
        }
        base += page.regions.len();
    }

    if !current.items.is_empty() || chapters.is_empty() {
        chapters.push(current);
    }

    Ok(EpubBook {
        title: doc.meta.title.clone(),
        author: doc.meta.author.clone(),
        language: language.to_owned(),
        chapters,
        style: crate::epub::style_sheet(&crate::project::TextStyle::default()),
    })
}

/// Alt text for one crop: the caption when the region has one, otherwise a
/// plain label in the book's language. An image without alt text is invisible
/// to a screen reader, so the fallback is never empty. Languages other than
/// Spanish fall back to English labels.
pub fn figure_alt(region: &Region, language: &str) -> String {
    if let Some(caption) = region
        .caption
        .as_deref()
        .map(str::trim)
        .filter(|caption| !caption.is_empty())
    {
        return caption.to_owned();
    }
    let spanish = language.to_ascii_lowercase().starts_with("es");
    match region.kind {
        RegionKind::Figure => {
            if spanish {
                "Figura"
            } else {
                "Figure"
            }
        }
        RegionKind::Score => {
            if spanish {
                "Sistema musical"
            } else {
                "Music staff"
            }
        }
    }
    .to_owned()
}

pub fn cbz_pages(doc: &Document, crops: &[(u32, Image)]) -> Result<Vec<(String, Vec<u8>)>> {
    let expected: usize = doc.pages.iter().map(|page| page.regions.len()).sum();
    if expected != crops.len() {
        anyhow::bail!(
            "expected one crop per region ({expected}), got {}",
            crops.len()
        );
    }

    crops
        .iter()
        .map(|(id, image)| Ok((format!("crop{id}"), image.encode_png()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BlockKind, ReviewStatus, TextBlock};

    fn page() -> ModelPage {
        ModelPage {
            index: 0,
            size: (100.0, 100.0),
            kind: PageKind::Scanned,
            columns: Vec::new(),
            text: vec![TextBlock {
                id: 0,
                rect: Rect::new(10.0, 20.0, 90.0, 30.0),
                text: "uno dos tres cuatro cinco".to_owned(),
                kind: BlockKind::Prose,
                translation: None,
            }],
            systems: Vec::new(),
            regions: Vec::new(),
            absorbed_blocks: 0,
            absorbed: Vec::new(),
            skew_deg: 0.0,
            findings: Vec::new(),
            review: ReviewStatus::Pending,
            flow: None,
            translation: None,
        }
    }

    #[test]
    fn a_filled_low_text_scan_becomes_one_image() {
        let mut pages = vec![page()];
        image_fallbacks(&mut pages, &[0.2], 0);
        assert_eq!(pages[0].regions.len(), 1);
        assert_eq!(pages[0].regions[0].kind, RegionKind::Figure);
        assert!(pages[0].text.is_empty());
    }

    #[test]
    fn a_title_page_stays_text() {
        let mut pages = vec![page()];
        image_fallbacks(&mut pages, &[0.01], 0);
        assert!(pages[0].regions.is_empty());
        assert!(!pages[0].text.is_empty());
    }

    #[test]
    fn front_matter_is_never_imaged() {
        let mut pages = vec![page()];
        image_fallbacks(&mut pages, &[0.2], 1);
        assert!(pages[0].regions.is_empty());
    }

    #[test]
    fn a_figure_with_no_system_is_never_given_an_angle() {
        let region = Region {
            id: 1,
            kind: RegionKind::Figure,
            rect: Rect::new(0.0, 100.0, 600.0, 500.0),
            system_ids: Vec::new(),
            caption: None,
            source: crate::model::RegionSource::Manual,
            angle_deg: None,
        };
        assert_eq!(region_angle(&page(), &region), 0.0);
    }
}
