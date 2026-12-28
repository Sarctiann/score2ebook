use std::io::Read;
use std::path::{Path, PathBuf};

use score2ebook_core::epub::{write_epub, Chapter, ChapterItem, EpubBook};
use score2ebook_core::pdf::Gray8;
use score2ebook_core::render::encode_png;
use zip::ZipArchive;

fn sample_png() -> Vec<u8> {
    encode_png(&Gray8 {
        width: 2,
        height: 2,
        data: vec![0, 255, 255, 0],
    })
    .unwrap()
}

fn write_sample_epub() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");

    let book = EpubBook {
        title: "Synthetic".to_owned(),
        author: Some("Test".to_owned()),
        language: "es".to_owned(),
        chapters: vec![
            Chapter {
                title: "One".to_owned(),
                items: vec![
                    ChapterItem::Heading {
                        text: "One".to_owned(),
                        page: 0,
                    },
                    // A private-use glyph from a music font must not survive.
                    ChapterItem::Paragraph {
                        text: "Cifrado \u{E0A2} listo".to_owned(),
                        page: 0,
                    },
                    ChapterItem::Paragraph {
                        text: "a < b & c".to_owned(),
                        page: 0,
                    },
                    ChapterItem::Caption {
                        text: "Ejemplo 3-31".to_owned(),
                        page: 1,
                    },
                    ChapterItem::Image {
                        id: "r1".to_owned(),
                        png: sample_png(),
                        alt: "Sistema musical".to_owned(),
                        page: 1,
                    },
                ],
            },
            Chapter {
                title: "Two".to_owned(),
                items: vec![ChapterItem::Paragraph {
                    text: "Segundo".to_owned(),
                    page: 2,
                }],
            },
        ],
        style: String::new(),
    };

    write_epub(&book, &path).unwrap();
    (dir, path)
}

fn entry_names(path: &Path) -> Vec<String> {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    (0..zip.len())
        .map(|index| zip.by_index(index).unwrap().name().to_owned())
        .collect()
}

fn read_entry(path: &Path, name: &str) -> String {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name(name).unwrap();
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn epub_contains_mimetype_first_and_uncompressed() {
    let (_dir, path) = write_sample_epub();
    let file = std::fs::File::open(&path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name(), "mimetype");
    assert_eq!(
        zip.by_index(0).unwrap().compression(),
        zip::CompressionMethod::Stored
    );
}

#[test]
fn epub_declares_nav_opf_and_one_xhtml_per_chapter() {
    let (_dir, path) = write_sample_epub();
    let names = entry_names(&path);
    assert!(names.contains(&"OEBPS/content.opf".to_owned()));
    assert!(names.contains(&"OEBPS/nav.xhtml".to_owned()));
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("OEBPS/text/ch"))
            .count(),
        2
    );
}

#[test]
fn images_are_referenced_from_xhtml_and_present() {
    let (_dir, path) = write_sample_epub();
    let names = entry_names(&path);
    let ch1 = read_entry(&path, "OEBPS/text/ch1.xhtml");
    assert!(ch1.contains("img/"));
    assert!(names
        .iter()
        .any(|name| name.starts_with("OEBPS/img/") && name.ends_with(".png")));
}

#[test]
fn chapter_xhtml_anchors_each_source_page_once_and_in_order() {
    use score2ebook_core::epub::{chapter_xhtml, Chapter, ChapterItem};

    let chapter = Chapter {
        title: "One".to_owned(),
        items: vec![
            // The first item of the page is an image: the anchor must still
            // exist before it, not only before prose.
            ChapterItem::Image {
                id: "r1".to_owned(),
                png: sample_png(),
                alt: "Sistema musical".to_owned(),
                page: 3,
            },
            ChapterItem::Paragraph {
                text: "a".to_owned(),
                page: 3,
            },
            ChapterItem::Paragraph {
                text: "b".to_owned(),
                page: 4,
            },
        ],
    };

    let html = chapter_xhtml(&chapter, "es");
    assert_eq!(html.matches("id=\"p3\"").count(), 1, "{html}");
    assert_eq!(html.matches("id=\"p4\"").count(), 1, "{html}");
    assert!(html.find("id=\"p3\"").unwrap() < html.find("id=\"p4\"").unwrap());
}

#[test]
fn opf_declares_dcterms_modified() {
    let (_dir, path) = write_sample_epub();
    let opf = read_entry(&path, "OEBPS/content.opf");
    assert!(opf.contains("dcterms:modified"), "{opf}");
}

#[test]
fn no_private_use_characters_leak_into_text() {
    let (_dir, path) = write_sample_epub();
    for name in entry_names(&path)
        .iter()
        .filter(|name| name.ends_with(".xhtml"))
    {
        let html = read_entry(&path, name);
        assert!(
            !html.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)),
            "{name} leaked a private-use glyph"
        );
    }
}

#[test]
fn text_is_html_escaped() {
    let (_dir, path) = write_sample_epub();
    let ch1 = read_entry(&path, "OEBPS/text/ch1.xhtml");
    assert!(ch1.contains("a &lt; b &amp; c"), "{ch1}");
    assert!(!ch1.contains("a < b & c"));
}

fn semantic_block(
    kind: score2ebook_core::model::BlockKind,
    text: &str,
) -> score2ebook_core::model::TextBlock {
    score2ebook_core::model::TextBlock {
        id: 0,
        rect: score2ebook_core::model::Rect::new(40.0, 100.0, 300.0, 120.0),
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

#[test]
fn translation_marker_renders_escaped_as_normal_caption_text() {
    use score2ebook_core::epub::{chapter_xhtml, Chapter};

    let chapter = Chapter {
        title: "One".to_owned(),
        items: vec![ChapterItem::Caption {
            text: "<<traducción>> Ejemplo 3-31".to_owned(),
            page: 0,
        }],
    };
    let html = chapter_xhtml(&chapter, "en");
    assert!(
        html.contains("<p class=\"caption\">&lt;&lt;traducción&gt;&gt; Ejemplo 3-31</p>"),
        "{html}"
    );
    assert!(!html.contains("<<traducción>>"), "{html}");
}

#[test]
fn semantic_blocks_render_as_semantic_html() {
    use score2ebook_core::model::{BlockKind, Document, Meta, Page, PageKind};

    let doc = Document {
        source: "synthetic".to_owned(),
        meta: Meta {
            title: "t".to_owned(),
            author: None,
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: Vec::new(),
            text: vec![
                semantic_block(BlockKind::Subheading, "Escalas"),
                semantic_block(BlockKind::ListItem, "uno"),
                semantic_block(BlockKind::ListItem, "dos"),
                semantic_block(BlockKind::Note, "nota"),
                semantic_block(BlockKind::Footnote, "pie"),
            ],
            systems: Vec::new(),
            regions: Vec::new(),
            absorbed_blocks: 0,
            absorbed: Vec::new(),
            skew_deg: 0.0,
            findings: Vec::new(),
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }],
        chapters: Vec::new(),
    };

    let book = score2ebook_core::pipeline::build_epub(&doc, &[], "es").unwrap();
    let html = score2ebook_core::epub::chapter_xhtml(&book.chapters[0], "es");

    assert!(html.contains("<h3>Escalas</h3>"), "{html}");
    assert!(html.contains("<ul>"), "{html}");
    assert!(html.contains("<li>uno</li>"), "{html}");
    assert!(html.contains("<li>dos</li>"), "{html}");
    assert!(
        html.contains("<aside class=\"note\">nota</aside>"),
        "{html}"
    );
    assert!(html.contains("<p class=\"footnote\">pie</p>"), "{html}");
}

#[test]
fn the_epub_follows_the_page_flow() {
    use score2ebook_core::model::{
        BlockKind, Document, FlowRef, Meta, Page, PageKind, ReviewStatus,
    };

    let mut first = semantic_block(BlockKind::Prose, "first");
    first.id = 1;
    let mut second = semantic_block(BlockKind::Prose, "second");
    second.id = 2;
    let doc = Document {
        source: "synthetic".to_owned(),
        meta: Meta {
            title: "t".to_owned(),
            author: None,
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: Vec::new(),
            text: vec![first, second],
            systems: Vec::new(),
            regions: Vec::new(),
            absorbed_blocks: 0,
            absorbed: Vec::new(),
            skew_deg: 0.0,
            findings: Vec::new(),
            review: ReviewStatus::Pending,
            flow: Some(vec![FlowRef::Text { block: 2 }, FlowRef::Text { block: 1 }]),
            translation: None,
            text_repair: None,
        }],
        chapters: Vec::new(),
    };

    let book = score2ebook_core::pipeline::build_epub(&doc, &[], "es").unwrap();
    let html = score2ebook_core::epub::chapter_xhtml(&book.chapters[0], "es");
    let second_at = html.find("second").unwrap();
    let first_at = html.find("first").unwrap();
    assert!(second_at < first_at, "{html}");
}

/// The command that runs epubcheck, when one is installed.
///
/// The release ships a jar and some distributions ship a wrapper script, so
/// both are accepted: `EPUBCHECK` names either one, and a bare `epubcheck` on
/// `PATH` is the fallback. The repository carries no binaries, so a machine
/// without it skips the check instead of failing.
fn epubcheck_command() -> Option<Vec<String>> {
    let candidate = std::env::var_os("EPUBCHECK")
        .map(PathBuf::from)
        .or_else(|| {
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path)
                .map(|dir| dir.join("epubcheck"))
                .find(|candidate| candidate.is_file())
        })?;
    let mut command = Vec::new();
    if candidate
        .extension()
        .is_some_and(|extension| extension == "jar")
    {
        command.push("java".to_owned());
        command.push("-jar".to_owned());
    }
    command.push(candidate.display().to_string());
    Some(command)
}

#[test]
fn the_epub_passes_epubcheck() {
    let Some(command) = epubcheck_command() else {
        eprintln!("skipping: no epubcheck found (set EPUBCHECK to its jar or script)");
        return;
    };
    let (_dir, path) = write_sample_epub();
    let output = std::process::Command::new(&command[0])
        .args(&command[1..])
        .arg(&path)
        .output()
        .expect("running epubcheck");
    assert!(
        output.status.success(),
        "epubcheck rejected the book\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_package_declares_the_book_language_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    let book = EpubBook {
        title: "Synthetic".to_owned(),
        author: None,
        language: "pt-BR".to_owned(),
        chapters: vec![Chapter {
            title: "Um".to_owned(),
            items: vec![ChapterItem::Paragraph {
                text: "Olá".to_owned(),
                page: 0,
            }],
        }],
        style: String::new(),
    };
    write_epub(&book, &path).unwrap();

    let opf = read_entry(&path, "OEBPS/content.opf");
    assert!(opf.contains("<dc:language>pt-BR</dc:language>"), "{opf}");
    let nav = read_entry(&path, "OEBPS/nav.xhtml");
    assert!(nav.contains("lang=\"pt-BR\""), "{nav}");
    let chapter = read_entry(&path, "OEBPS/text/ch1.xhtml");
    assert!(chapter.contains("lang=\"pt-BR\""), "{chapter}");
}
