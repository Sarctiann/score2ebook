//! The `.S2E` project container: a ZIP with the source PDF and the project.

use std::borrow::Cow;
use std::io::{Read, Write};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::project::Project;

pub const FORMAT: &str = "score2ebook-project";
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
}

/// The bundle as bytes, for callers with no filesystem (the web client and any
/// future transport). The path-based functions below are thin wrappers.
pub fn write_bundle_bytes(pdf: &[u8], project: &Project) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut zip = ZipWriter::new(std::io::Cursor::new(&mut out));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("manifest.json", deflated)?;
        serde_json::to_writer(
            &mut zip,
            &Manifest {
                format: FORMAT.to_owned(),
                version: VERSION,
            },
        )?;

        zip.start_file("source.pdf", stored)?;
        zip.write_all(pdf)?;

        zip.start_file("project.json", deflated)?;
        serde_json::to_writer_pretty(&mut zip, project)?;
        zip.finish()?;
    }
    Ok(out)
}

/// True when the bytes begin like a ZIP container, which is how a `.S2E`
/// bundle (and an EPUB) starts. The name and extension do not matter: the
/// desktop app accepts a bundle under any name, and a mis-named file must not
/// reach the PDF engine as if it were a PDF.
pub fn is_bundle(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The source PDF inside `bytes`: extracted from a `.S2E` bundle, or `bytes`
/// itself when it is not one.
pub fn pdf_bytes(bytes: &[u8]) -> Result<Cow<'_, [u8]>> {
    if !is_bundle(bytes) {
        return Ok(Cow::Borrowed(bytes));
    }
    Ok(Cow::Owned(read_bundle_bytes(bytes)?.0))
}

/// Reads the source PDF bytes and the project from memory.
pub fn read_bundle_bytes(bytes: &[u8]) -> Result<(Vec<u8>, Project)> {
    let mut zip = ZipArchive::new(std::io::Cursor::new(bytes)).context("opening the bundle")?;

    let manifest: Manifest = {
        let mut entry = zip
            .by_name("manifest.json")
            .context("the bundle has no manifest.json")?;
        serde_json::from_reader(&mut entry).context("parsing manifest.json")?
    };
    if manifest.format != FORMAT {
        bail!("not a score2ebook bundle: format {:?}", manifest.format);
    }
    if manifest.version != VERSION {
        bail!(
            "unsupported bundle version {}, expected {VERSION}",
            manifest.version
        );
    }

    let mut pdf = Vec::new();
    {
        let mut entry = zip
            .by_name("source.pdf")
            .context("the bundle has no source.pdf")?;
        entry.read_to_end(&mut pdf).context("reading source.pdf")?;
    }

    let mut project: Project = {
        let mut entry = zip
            .by_name("project.json")
            .context("the bundle has no project.json")?;
        serde_json::from_reader(&mut entry).context("parsing project.json")?
    };
    crate::project::normalize_block_ids(&mut project.doc);

    Ok((pdf, project))
}

#[cfg(not(target_arch = "wasm32"))]
mod filesystem {
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;

    use anyhow::{Context, Result};

    use super::{read_bundle_bytes, write_bundle_bytes};
    use crate::project::Project;

    /// Writes the bundle through a sibling temp file, so an interrupted save
    /// never leaves a half-written project.
    pub fn write_bundle(path: &Path, pdf: &[u8], project: &Project) -> Result<()> {
        let bytes = write_bundle_bytes(pdf, project)?;
        let tmp = path.with_extension("s2e.tmp");
        {
            let mut file =
                File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
            file.write_all(&bytes)
                .with_context(|| format!("writing {}", tmp.display()))?;
        }
        std::fs::rename(&tmp, path)
            .with_context(|| format!("moving {} into place", path.display()))?;
        Ok(())
    }

    /// Reads the bundle from disk.
    pub fn read_bundle(path: &Path) -> Result<(Vec<u8>, Project)> {
        let bytes =
            std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        read_bundle_bytes(&bytes)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use filesystem::{read_bundle, write_bundle};
