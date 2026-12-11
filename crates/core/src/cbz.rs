//! CBZ writer: the same crops, in reading order.

#[cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports)]
use std::fs::File;
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use anyhow::Result;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Writes `images` (already in reading order) as `0001.png`, `0002.png`, …
/// followed by `ComicInfo.xml`.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_cbz(images: &[(String, Vec<u8>)], out: &Path) -> Result<()> {
    let bytes = cbz_bytes(images)?;
    std::fs::write(out, bytes)?;
    Ok(())
}

/// The whole comic archive in memory.
pub fn cbz_bytes(images: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut zip = ZipWriter::new(std::io::Cursor::new(&mut out));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (index, (_, png)) in images.iter().enumerate() {
        zip.start_file(format!("{:04}.png", index + 1), stored)?;
        zip.write_all(png)?;
    }

    zip.start_file("ComicInfo.xml", deflated)?;
    zip.write_all(comic_info(images.len()).as_bytes())?;

    zip.finish()?;
    Ok(out)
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
