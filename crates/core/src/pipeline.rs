//! The pipeline: PDF in, decisions out.

use anyhow::Result;

use crate::classify::{classify, probe};
use crate::columns::detect_columns;
use crate::epub::{Chapter, ChapterItem, EpubBook};
use crate::model::{BlockKind, Document, Meta, Page as ModelPage, PageKind, Rect, Region};
use crate::pdf::{Gray8, PdfDoc};
use crate::raster::page_raster;
use crate::regions::{attach_captions, build_regions};
use crate::render::{crop_from_page, encode_png, render_region};
use crate::selection::PageSelection;
use crate::staves::find_staves;
use crate::systems::{group_systems, merge_across_gutter, merge_short_systems};
use crate::textflow::{absorb, anchor_figures, build_blocks, order, FlowItem};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub dpi: f32,
    pub target_width_px: u32,
    pub screen_px_height: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            dpi: 300.0,
            target_width_px: 1400,
            screen_px_height: 1872,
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
    if let Some(selection) = selection {
        selection.validate(pdf.page_count()? as u32)?;
    }

    let mut pages = Vec::new();

    for index in 0..pdf.page_count()? {
        if selection.is_some_and(|selection| !selection.contains(index as u32)) {
            continue;
        }

        let page = pdf.page(index)?;
        let size = page.size();
        let probed = probe(pdf, index)?;
        let kind = classify(&probed);

        if kind == PageKind::Scanned {
            pages.push(ModelPage {
                index: index as u32,
                size,
                kind,
                columns: Vec::new(),
                text: Vec::new(),
                systems: Vec::new(),
                regions: Vec::new(),
                absorbed_blocks: 0,
            });
            continue;
        }

        let raster = page_raster(pdf, index, 200.0)?;
        let columns = detect_columns(&raster, size);
        let px_per_pt = opts.target_width_px as f32 / columns.first().map_or(1.0, |c| c.width());

        let mut systems = Vec::new();
        for column in &columns {
            let staves = find_staves(&raster, *column);
            systems.extend(group_systems(staves, *column, &raster));
        }
        systems = merge_across_gutter(systems);

        let raw_blocks = build_blocks(page.words()?, size);
        systems = merge_short_systems(systems, opts.screen_px_height, px_per_pt, &raw_blocks);

        // One region per system. A system that crosses the gutter gets the union
        // of the columns it touches, not a single column's clamp.
        let mut regions: Vec<Region> = Vec::new();
        for system in &systems {
            let (cx, _) = system.rect.centre();
            let column = columns
                .iter()
                .find(|column| cx >= column.x0 && cx <= column.x1)
                .or_else(|| columns.first())
                .copied()
                .unwrap_or(Rect::new(0.0, 0.0, size.0, size.1));

            let system_slice = std::slice::from_ref(system);
            for mut region in build_regions(system_slice, &raw_blocks, column, &raster) {
                region.id = regions.len() as u32 + 1;
                region.system_ids = vec![region.system_ids.first().copied().unwrap_or(0)];
                regions.push(region);
            }
        }

        attach_captions(&mut regions, &raw_blocks);

        let raw_count = raw_blocks.len() as u32;
        let absorbed = absorb(raw_blocks, &regions);
        let absorbed_blocks = raw_count - absorbed.len() as u32;

        let reading_order = order(&absorbed, &columns);
        let text: Vec<_> = reading_order
            .into_iter()
            .map(|index| absorbed[index].clone())
            .collect();

        pages.push(ModelPage {
            index: index as u32,
            size,
            kind,
            columns,
            text,
            systems,
            regions,
            absorbed_blocks,
        });
    }

    Ok(Document {
        source: String::new(),
        meta: Meta {
            title: String::new(),
            author: None,
        },
        chapters: crate::chapters::marks(&pages),
        pages,
    })
}

pub fn render_all(pdf: &PdfDoc, doc: &Document, opts: &Options) -> Result<Vec<(u32, Gray8)>> {
    let mut crops = Vec::new();
    let mut id = 0u32;
    let scale = opts.dpi / 72.0;

    for page in &doc.pages {
        if page.regions.is_empty() {
            continue;
        }

        // One page render for every crop on the page. Skewed systems still take
        // the per-region path, because their matrix is not an axis-aligned crop.
        let page_image = pdf
            .page(page.index as usize)?
            .pixmap([scale, 0.0, 0.0, scale, 0.0, 0.0])?;

        for region in &page.regions {
            let angle = region
                .system_ids
                .first()
                .and_then(|index| page.systems.get(*index as usize))
                .map_or(0.0, |system| system.angle_deg);

            let image = if angle.abs() > 0.01 {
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
                    &page_image,
                    scale,
                    region.rect,
                    opts.target_width_px,
                    opts.dpi,
                )?
            };

            crops.push((id, image));
            id += 1;
        }
    }

    Ok(crops)
}

pub fn build_epub(doc: &Document, crops: &[(u32, Gray8)]) -> Result<EpubBook> {
    let expected: usize = doc.pages.iter().map(|page| page.regions.len()).sum();
    if expected != crops.len() {
        anyhow::bail!(
            "expected one crop per region ({expected}), got {}",
            crops.len()
        );
    }

    let running_headers = running_headers(doc);

    let mut chapters: Vec<Chapter> = Vec::new();
    let mut current = Chapter {
        title: doc.meta.title.clone(),
        items: Vec::new(),
    };
    let mut base = 0usize;

    for page in &doc.pages {
        let order: Vec<usize> = (0..page.text.len()).collect();
        for item in anchor_figures(&page.text, &order, &page.regions) {
            match item {
                FlowItem::Text { block } => {
                    let block = &page.text[block];
                    match block.kind {
                        BlockKind::Heading if running_headers.contains(&normalise(&block.text)) => {
                            // A heading repeated across pages is a running
                            // header, not a chapter: it would make one chapter
                            // per page and a useless table of contents.
                        }
                        BlockKind::Heading => {
                            if !current.items.is_empty() {
                                chapters.push(current);
                            }
                            current = Chapter {
                                title: block.text.clone(),
                                items: vec![ChapterItem::Heading {
                                    text: block.text.clone(),
                                    page: page.index,
                                }],
                            };
                        }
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
                    let (_, image) = crops
                        .iter()
                        .find(|(id, _)| *id == crop_id)
                        .ok_or_else(|| anyhow::anyhow!("missing crop for region {crop_id}"))?;
                    let png = encode_png(image)?;
                    current.items.push(ChapterItem::Image {
                        id: format!("r{crop_id}"),
                        png,
                        alt: "Sistema musical".to_owned(),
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
        chapters,
    })
}

/// Normalised heading text of every heading that appears on three or more
/// pages: a running header, never a chapter start.
fn running_headers(doc: &Document) -> std::collections::HashSet<String> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for page in &doc.pages {
        for block in &page.text {
            if block.kind == BlockKind::Heading {
                *counts.entry(normalise(&block.text)).or_default() += 1;
            }
        }
    }

    counts
        .into_iter()
        .filter(|(_, count)| *count >= 3)
        .map(|(text, _)| text)
        .collect()
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn cbz_pages(doc: &Document, crops: &[(u32, Gray8)]) -> Result<Vec<(String, Vec<u8>)>> {
    let expected: usize = doc.pages.iter().map(|page| page.regions.len()).sum();
    if expected != crops.len() {
        anyhow::bail!(
            "expected one crop per region ({expected}), got {}",
            crops.len()
        );
    }

    crops
        .iter()
        .map(|(id, image)| Ok((format!("crop{id}"), encode_png(image)?)))
        .collect()
}
