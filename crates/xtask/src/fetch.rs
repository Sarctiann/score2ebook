use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};

pub fn tsv_config() -> &'static str {
    "tessedit_create_tsv 1\n"
}

pub fn third_party() -> &'static str {
    "This distribution bundles Tesseract 5.5.3 and the Spanish model from\n\
     tessdata_fast 4.1.0, both Apache-2.0. See LICENSES/ for their texts.\n\
     Binaries: https://github.com/mikhailgarber/tesseract-portable\n"
}

/// Writes `bin/tesseract[.exe]`, `LICENSES/` and `BUILDINFO.json`; everything
/// else in the archive is skipped.
pub fn extract_tesseract(archive: &[u8], dest: &Path) -> Result<()> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let mut saw_binary = false;

    for entry in tar.entries().context("reading the tesseract archive")? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let keep = path.starts_with("bin")
            || path.starts_with("LICENSES")
            || path == Path::new("BUILDINFO.json");
        if !keep || path.ends_with("/") {
            continue;
        }
        if path.starts_with("bin") {
            saw_binary =
                path == Path::new("bin/tesseract") || path == Path::new("bin/tesseract.exe");
        }
        let target = dest.join(&path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        entry
            .unpack(&target)
            .with_context(|| format!("extracting {}", path.display()))?;
    }

    if !saw_binary {
        bail!("the archive has no bin/tesseract binary");
    }
    Ok(())
}

pub fn write_layout(dest: &Path, archive: &[u8], traineddata: &[u8]) -> Result<()> {
    extract_tesseract(archive, dest)?;
    let tessdata = dest.join("tessdata");
    fs::create_dir_all(tessdata.join("configs"))?;
    fs::write(tessdata.join("spa.traineddata"), traineddata)?;
    fs::write(tessdata.join("configs").join("tsv"), tsv_config())?;
    fs::write(dest.join("THIRD-PARTY.md"), third_party())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_bin_and_licenses_and_ignores_the_rest() {
        let mut archive = Vec::new();
        {
            let encoder =
                flate2::write::GzEncoder::new(&mut archive, flate2::Compression::fast());
            let mut builder = tar::Builder::new(encoder);
            for (path, body) in [
                ("bin/tesseract", "binary"),
                ("LICENSES/README.txt", "licence"),
                ("BUILDINFO.json", "{}"),
                ("src/main.c", "ignored"),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(body.len() as u64);
                header.set_mode(0o755);
                header.set_cksum();
                builder
                    .append_data(&mut header, path, body.as_bytes())
                    .unwrap();
            }
            builder.finish().unwrap();
        }

        let dest = tempfile::tempdir().unwrap();
        extract_tesseract(&archive, dest.path()).unwrap();
        assert!(dest.path().join("bin").join("tesseract").is_file());
        assert!(dest.path().join("LICENSES").join("README.txt").is_file());
        assert!(dest.path().join("BUILDINFO.json").is_file());
        assert!(!dest.path().join("src").exists());
    }

    #[test]
    fn the_tsv_config_is_the_one_tesseract_needs() {
        assert_eq!(tsv_config(), "tessedit_create_tsv 1\n");
    }

    #[test]
    fn a_missing_binary_is_an_error() {
        let mut archive = Vec::new();
        {
            let encoder =
                flate2::write::GzEncoder::new(&mut archive, flate2::Compression::fast());
            let mut builder = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "LICENSES/x", &b"x"[..])
                .unwrap();
            builder.finish().unwrap();
        }
        let dest = tempfile::tempdir().unwrap();
        let error = extract_tesseract(&archive, dest.path()).unwrap_err();
        assert!(format!("{error:#}").contains("bin/tesseract"));
    }
}
