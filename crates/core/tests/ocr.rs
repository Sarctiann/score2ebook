use score2ebook_core::ocr::{parse_tsv, parse_tsv_with, words};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::page_raster;

#[test]
fn tsv_keeps_confident_words_and_converts_pixels_to_points() {
    let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t100\t200\t50\t20\t95.0\tmusica\n\
5\t1\t1\t1\t1\t2\t160\t200\t40\t20\t30.0\tbasura\n\
5\t1\t1\t1\t1\t3\t200\t200\t20\t4\t90.0\t.\n";

    let words = parse_tsv(tsv, 2.0);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].text, "musica");
    assert_eq!(
        words[0].rect,
        score2ebook_core::model::Rect::new(50.0, 100.0, 75.0, 110.0)
    );
}

#[test]
fn a_header_only_tsv_is_empty() {
    assert!(parse_tsv("level\tpage_num\n", 2.0).is_empty());
}

#[test]
fn tesseract_reads_a_rendered_page() {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ChapterPage);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let raster = page_raster(&pdf, 0, 200.0).unwrap();

    let recognized = words(&raster, "spa").unwrap();
    assert!(
        recognized
            .iter()
            .any(|word| word.text.to_lowercase().contains("musica")),
        "{:?}",
        recognized
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_low_confidence_roman_numeral_is_recovered() {
    let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t100\t200\t60\t20\t42.0\tIl-V-1.\n\
5\t1\t1\t1\t1\t2\t200\t200\t40\t20\t90.0\tV-7\n";
    let words = parse_tsv(tsv, 1.0);
    assert_eq!(words.len(), 2);
    assert_eq!(words[0].text, "II-V-I.");
    assert_eq!(words[1].text, "V-7");
}

#[test]
fn a_targeted_pass_keeps_words_the_page_pass_drops() {
    let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t10\t20\t60\t20\t30.0\tbaja\n";

    assert!(parse_tsv(tsv, 2.0).is_empty());
    let kept = parse_tsv_with(tsv, 2.0, 25.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].text, "baja");
}
