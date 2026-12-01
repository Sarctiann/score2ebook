//! CBZ writer: the same crops, in reading order.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use anyhow::Result;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Writes `images` (already in reading order) as `0001.png`, `0002.png`, …
/// followed by `ComicInfo.xml`.
pub fn write_cbz(images: &[(String, Vec<u8>)], out: &Path) -> Result<()> {
    let file = File::create(out)?;
    let mut zip = ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (index, (_, png)) in images.iter().enumerate() {
        zip.start_file(format!("{:04}.png", index + 1), stored)?;
        zip.write_all(png)?;
    }

    zip.start_file("ComicInfo.xml", deflated)?;
    zip.write_all(comic_info(images.len()).as_bytes())?;

    zip.finish()?;
    Ok(())
}

fn comic_info(page_count: usize) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <Title>score2ebook</Title>
  <PageCount>{page_count}</PageCount>
</ComicInfo>
"#
    )
}
