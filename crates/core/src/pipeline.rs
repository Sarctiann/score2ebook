//! The pipeline: PDF in, decisions out.

use anyhow::Result;

use crate::classify::{classify, probe};
use crate::columns::detect_columns;
use crate::epub::{Chapter, ChapterItem, EpubBook};
use crate::model::{BlockKind, Document, Meta, Page as ModelPage, PageKind, Region};
use crate::pdf::{Gray8, PdfDoc};
use crate::raster::page_raster;
use crate::regions::{attach_captions, build_regions};
use crate::render::{encode_png, render_region};
use crate::staves::find_staves;
use crate::systems::{group_systems, merge_short_systems};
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
    let mut pages = Vec::new();

    for index in 0..pdf.page_count() {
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
            let grouped = group_systems(staves, *column, &raster);
            systems.extend(merge_short_systems(grouped, opts.screen_px_height, px_per_pt));
        }

        let raw_blocks = build_blocks(page.words()?, size);

        let mut regions: Vec<Region> = Vec::new();
        for column in &columns {
            let mut in_column = Vec::new();
            let mut local_to_global = Vec::new();
            for (global, system) in systems.iter().enumerate() {
                let (cx, _) = system.rect.centre();
                if cx >= column.x0 && cx <= column.x1 {
                    in_column.push(system.clone());
                    local_to_global.push(global as u32);
                }
            }
            if in_column.is_empty() {
                continue;
            }

            let mut column_regions = build_regions(&in_column, &raw_blocks, *column, &raster);
            let offset = regions.len() as u32;
            for region in &mut column_regions {
                region.id += offset;
                region.system_ids = region
                    .system_ids
                    .iter()
                    .map(|id| local_to_global[*id as usize])
                    .collect();
            }
            regions.extend(column_regions);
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
        pages,
    })
}

pub fn render_all(pdf: &PdfDoc, doc: &Document, opts: &Options) -> Result<Vec<(u32, Gray8)>> {
    let mut crops = Vec::new();
    let mut id = 0u32;

    for page in &doc.pages {
        for region in &page.regions {
            let angle = region
                .system_ids
                .first()
                .and_then(|index| page.systems.get(*index as usize))
                .map_or(0.0, |system| system.angle_deg);
            let image = render_region(
                pdf,
                page.index as usize,
                region.rect,
                angle,
                opts.target_width_px,
            )?;
            crops.push((id, image));
            id += 1;
        }
    }

    Ok(crops)
}

pub fn build_epub(doc: &Document, crops: &[(u32, Gray8)]) -> EpubBook {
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
                        BlockKind::Heading => {
                            if !current.items.is_empty() {
                                chapters.push(current);
                            }
                            current = Chapter {
                                title: block.text.clone(),
                                items: vec![ChapterItem::Heading(block.text.clone())],
                            };
                        }
                        BlockKind::Caption => {
                            current.items.push(ChapterItem::Caption(block.text.clone()))
                        }
                        _ => current.items.push(ChapterItem::Paragraph(block.text.clone())),
                    }
                }
                FlowItem::Figure { region } => {
                    let crop_id = (base + region) as u32;
                    let Some((_, image)) = crops.iter().find(|(id, _)| *id == crop_id) else {
                        continue;
                    };
                    let Ok(png) = encode_png(image) else {
                        continue;
                    };
                    current.items.push(ChapterItem::Image {
                        id: format!("r{crop_id}"),
                        png,
                        alt: "Sistema musical".to_owned(),
                    });
                }
            }
        }
        base += page.regions.len();
    }

    if !current.items.is_empty() || chapters.is_empty() {
        chapters.push(current);
    }

    EpubBook {
        title: doc.meta.title.clone(),
        author: doc.meta.author.clone(),
        chapters,
    }
}

pub fn cbz_pages(doc: &Document, crops: &[(u32, Gray8)]) -> Vec<(String, Vec<u8>)> {
    let _ = doc;
    crops
        .iter()
        .map(|(id, image)| (format!("crop{id}"), encode_png(image).unwrap_or_default()))
        .filter(|(_, png)| !png.is_empty())
        .collect()
}
