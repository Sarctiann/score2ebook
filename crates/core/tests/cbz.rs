use std::io::Read;

use score2ebook_core::cbz::write_cbz;
use score2ebook_core::pdf::Gray8;
use score2ebook_core::render::encode_png;
use zip::ZipArchive;

fn sample_png(value: u8) -> Vec<u8> {
    encode_png(&Gray8 {
        width: 2,
        height: 2,
        data: vec![value; 4],
    })
    .unwrap()
}

fn write_sample_cbz(count: usize) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.cbz");
    let images: Vec<(String, Vec<u8>)> = (0..count)
        .map(|index| (format!("page{index}"), sample_png(index as u8)))
        .collect();
    write_cbz(&images, &path).unwrap();
    (dir, path)
}

#[test]
fn cbz_orders_pages_and_includes_comic_info() {
    let (_dir, path) = write_sample_cbz(3);
    let mut zip = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(zip.len(), 4);
    assert_eq!(zip.by_index(0).unwrap().name(), "0001.png");
    assert_eq!(zip.by_index(2).unwrap().name(), "0003.png");
    assert_eq!(zip.by_index(3).unwrap().name(), "ComicInfo.xml");
}

#[test]
fn cbz_keeps_page_order_and_png_bytes() {
    let (_dir, path) = write_sample_cbz(3);
    let mut zip = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();

    let mut second = Vec::new();
    zip.by_name("0002.png")
        .unwrap()
        .read_to_end(&mut second)
        .unwrap();
    assert_eq!(second, sample_png(1));
}

#[test]
fn empty_book_still_writes_a_valid_archive() {
    let (_dir, path) = write_sample_cbz(0);
    let mut zip = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(zip.len(), 1);
    assert_eq!(zip.by_index(0).unwrap().name(), "ComicInfo.xml");
}
