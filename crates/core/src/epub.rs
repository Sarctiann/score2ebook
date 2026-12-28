//! EPUB 3 writer. Minimal, e-ink oriented: serif, generous line height, images
//! at full width.

#[cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports)]
use std::fs::File;
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use anyhow::Result;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub struct EpubBook {
    pub title: String,
    pub author: Option<String>,
    /// BCP-47 tag: the package's `dc:language` and every document's `xml:lang`.
    pub language: String,
    pub chapters: Vec<Chapter>,
    /// The stylesheet written into the archive.
    pub style: String,
}

pub struct Chapter {
    pub title: String,
    pub items: Vec<ChapterItem>,
}

pub enum ChapterItem {
    Paragraph {
        text: String,
        page: u32,
    },
    Heading {
        text: String,
        page: u32,
    },
    Subheading {
        text: String,
        page: u32,
    },
    ListItem {
        text: String,
        page: u32,
    },
    Note {
        text: String,
        page: u32,
    },
    Footnote {
        text: String,
        page: u32,
    },
    Caption {
        text: String,
        page: u32,
    },
    Code {
        text: String,
        page: u32,
    },
    Image {
        id: String,
        png: Vec<u8>,
        alt: String,
        page: u32,
    },
}

impl ChapterItem {
    /// Physical PDF page this item came from.
    pub fn page(&self) -> u32 {
        match self {
            ChapterItem::Paragraph { page, .. }
            | ChapterItem::Heading { page, .. }
            | ChapterItem::Subheading { page, .. }
            | ChapterItem::ListItem { page, .. }
            | ChapterItem::Note { page, .. }
            | ChapterItem::Footnote { page, .. }
            | ChapterItem::Caption { page, .. }
            | ChapterItem::Code { page, .. }
            | ChapterItem::Image { page, .. } => *page,
        }
    }
}

impl EpubBook {
    pub fn image(&self, id: &str) -> Option<&[u8]> {
        self.chapters
            .iter()
            .flat_map(|chapter| &chapter.items)
            .find_map(|item| match item {
                ChapterItem::Image {
                    id: item_id, png, ..
                } if item_id == id => Some(png.as_slice()),
                _ => None,
            })
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_epub(book: &EpubBook, out: &Path) -> Result<()> {
    let bytes = epub_bytes(book)?;
    std::fs::write(out, bytes)?;
    Ok(())
}

/// The whole book as an EPUB file in memory.
pub fn epub_bytes(book: &EpubBook) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut zip = ZipWriter::new(std::io::Cursor::new(&mut out));

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // The mimetype entry must be first and uncompressed.
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;

    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(container_xml().as_bytes())?;

    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(content_opf(book).as_bytes())?;

    zip.start_file("OEBPS/nav.xhtml", deflated)?;
    zip.write_all(nav_xhtml(book).as_bytes())?;

    zip.start_file("OEBPS/style.css", deflated)?;
    zip.write_all(book.style.as_bytes())?;

    for (index, chapter) in book.chapters.iter().enumerate() {
        zip.start_file(format!("OEBPS/text/ch{}.xhtml", index + 1), deflated)?;
        zip.write_all(chapter_xhtml(chapter, &book.language).as_bytes())?;

        for item in &chapter.items {
            if let ChapterItem::Image { id, png, .. } = item {
                zip.start_file(format!("OEBPS/img/{id}.png"), stored)?;
                zip.write_all(png)?;
            }
        }
    }

    zip.finish()?;
    Ok(out)
}

/// The EPUB stylesheet for one text style. Sizes stay relative so the reader's
/// own font size still rules.
pub fn style_sheet(style: &crate::project::TextStyle) -> String {
    let mut css = format!(
        "body {{ font-family: serif; line-height: {}; margin: 0 4%; }}\n\
         h1 {{ font-size: 1.3em; }}\n\
         h2 {{ margin: 1.6em 0 .5em; }}\n\
         h3 {{ margin: 1.3em 0 .4em; }}\n\
         p {{ margin: .45em 0; text-align: justify; }}\n",
        style.line_height
    );

    css.push_str(&entry_rule("h2", &style.h2, &style.divider));
    css.push_str(&entry_rule("h3", &style.h3, &style.divider));
    css.push_str(&entry_rule("aside.note", &style.note, &style.divider));
    css.push_str(&entry_rule("p.footnote", &style.footnote, &style.divider));
    css.push_str(&entry_rule("p.caption", &style.caption, &style.divider));
    css.push_str("pre { margin: .8em 0; white-space: pre-wrap; }\n");
    css.push_str("pre code { font-family: monospace; font-size: 0.9em; }\n");
    css.push_str("ul { margin: .6em 0 .4em 1.1em; padding: 0; }\n");
    css.push_str("li { margin: .25em 0; text-align: left; }\n");
    css.push_str("img { width: 100%; height: auto; }\n");
    css
}

fn entry_rule(
    selector: &str,
    entry: &crate::project::TextStyleEntry,
    divider: &crate::project::DividerStyle,
) -> String {
    let mut css = format!(
        "{selector} {{ font-size: {}em; font-weight: {}; font-style: {}; color: {}; }}\n",
        entry.size,
        if entry.bold { "700" } else { "400" },
        if entry.italic { "italic" } else { "normal" },
        entry.color
    );
    if entry.divider {
        css.push_str(&format!(
            "{selector}::after {{ content: \"\"; display: block; width: {}%; height: {}px; background: {}; margin: .4em auto 0; }}\n",
            divider.width, divider.weight, divider.color
        ));
    }
    css
}

fn container_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#
    .to_owned()
}

fn content_opf(book: &EpubBook) -> String {
    let mut manifest = String::new();
    let mut spine = String::new();

    manifest.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
    manifest.push_str("    <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n");

    for (index, chapter) in book.chapters.iter().enumerate() {
        manifest.push_str(&format!(
            "    <item id=\"ch{}\" href=\"text/ch{}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            index + 1,
            index + 1
        ));
        spine.push_str(&format!("    <itemref idref=\"ch{}\"/>\n", index + 1));

        for item in &chapter.items {
            if let ChapterItem::Image { id, .. } = item {
                manifest.push_str(&format!(
                    "    <item id=\"img-{id}\" href=\"img/{id}.png\" media-type=\"image/png\"/>\n"
                ));
            }
        }
    }

    let creator = book
        .author
        .as_ref()
        .map(|author| format!("    <dc:creator>{}</dc:creator>\n", escape(author)))
        .unwrap_or_default();

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="bookid">urn:score2ebook:{}</dc:identifier>
    <dc:title>{}</dc:title>
    <dc:language>{}</dc:language>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
{}  </metadata>
  <manifest>
{}  </manifest>
  <spine>
{}  </spine>
</package>
"#,
        escape(&book.title),
        escape(&book.title),
        escape(&book.language),
        creator,
        manifest,
        spine
    )
}

fn nav_xhtml(book: &EpubBook) -> String {
    let mut items = String::new();
    for (index, chapter) in book.chapters.iter().enumerate() {
        items.push_str(&format!(
            "      <li><a href=\"text/ch{}.xhtml\">{}</a></li>\n",
            index + 1,
            escape(&chapter.title)
        ));
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="{}">
  <head><title>{}</title></head>
  <body>
    <nav epub:type="toc" id="toc">
      <h1>{}</h1>
      <ol>
{}      </ol>
    </nav>
  </body>
</html>
"#,
        escape(&book.language),
        escape(&book.title),
        escape(&book.title),
        items
    )
}

pub fn chapter_xhtml(chapter: &Chapter, language: &str) -> String {
    let mut body = String::new();
    let mut anchored: Option<u32> = None;
    let mut in_list = false;

    for item in &chapter.items {
        let page = item.page();
        let page_changed = anchored != Some(page);

        if let ChapterItem::ListItem { text, .. } = item {
            let anchor_inside = page_changed && in_list;
            if !in_list {
                if page_changed {
                    body.push_str(&format!("    <span id=\"p{page}\"></span>\n"));
                    anchored = Some(page);
                }
                body.push_str("    <ul>\n");
                in_list = true;
            } else if anchor_inside {
                anchored = Some(page);
            }
            body.push_str("    <li>");
            if anchor_inside {
                body.push_str(&format!("<span id=\"p{page}\"></span>"));
            }
            body.push_str(&format!("{}</li>\n", escape(text)));
            continue;
        }

        if in_list {
            body.push_str("    </ul>\n");
            in_list = false;
        }

        if page_changed {
            body.push_str(&format!("    <span id=\"p{page}\"></span>\n"));
            anchored = Some(page);
        }

        match item {
            ChapterItem::Heading { text, .. } => {
                body.push_str(&format!("    <h2>{}</h2>\n", escape(text)));
            }
            ChapterItem::Subheading { text, .. } => {
                body.push_str(&format!("    <h3>{}</h3>\n", escape(text)));
            }
            ChapterItem::Paragraph { text, .. } => {
                body.push_str(&format!("    <p>{}</p>\n", escape(text)));
            }
            ChapterItem::Note { text, .. } => {
                body.push_str(&format!(
                    "    <aside class=\"note\">{}</aside>\n",
                    escape(text)
                ));
            }
            ChapterItem::Footnote { text, .. } => {
                body.push_str(&format!("    <p class=\"footnote\">{}</p>\n", escape(text)));
            }
            ChapterItem::Caption { text, .. } => {
                body.push_str(&format!("    <p class=\"caption\">{}</p>\n", escape(text)));
            }
            ChapterItem::Code { text, .. } => {
                body.push_str(&format!("    <pre><code>{}</code></pre>\n", escape(text)));
            }
            ChapterItem::Image { id, alt, .. } => {
                body.push_str(&format!(
                    "    <p><img src=\"../img/{id}.png\" alt=\"{}\"/></p>\n",
                    escape(alt)
                ));
            }
            ChapterItem::ListItem { .. } => unreachable!("handled above"),
        }
    }

    if in_list {
        body.push_str("    </ul>\n");
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" lang="{}">
  <head>
    <title>{}</title>
    <link rel="stylesheet" type="text/css" href="../style.css"/>
  </head>
  <body>
{}  </body>
</html>
"#,
        escape(language),
        escape(&chapter.title),
        body
    )
}

/// Escapes for XML and drops private-use glyphs: notation must never travel as
/// text.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ('\u{E000}'..='\u{F8FF}').contains(&ch) {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}
