//! The `.S2E` project container: a ZIP with the source PDF and the project.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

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

/// Writes the bundle through a sibling temp file, so an interrupted save never
/// leaves a half-written project.
pub fn write_bundle(path: &Path, pdf: &[u8], project: &Project) -> Result<()> {
    let tmp = path.with_extension("s2e.tmp");
    {
        let file = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        let mut zip = ZipWriter::new(file);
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
    std::fs::rename(&tmp, path).with_context(|| format!("moving {} into place", path.display()))?;
    Ok(())
}

/// Reads the source PDF bytes and the project. Only the three known entries
/// are touched, so no path comes from the archive.
pub fn read_bundle(path: &Path) -> Result<(Vec<u8>, Project)> {
    let file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let mut zip =
        ZipArchive::new(file).with_context(|| format!("opening {} as a bundle", path.display()))?;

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
