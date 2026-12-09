use xtask::{assets, fetch, release};

use std::io::Read;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

const DEFAULT_DEST: &str = "dist/ocr";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("fetch-ocr") => {
            let mut target = None;
            let mut dest = PathBuf::from(DEFAULT_DEST);
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--target" => target = args.next(),
                    "--dest" => dest = PathBuf::from(args.next().context("--dest needs a path")?),
                    other => bail!("unknown argument {other}"),
                }
            }
            let triple = target
                .or_else(|| assets::host_triple().map(str::to_owned))
                .context("unsupported host; pass --target with one of the supported triples")?;
            fetch_ocr(&triple, &dest)
        }
        Some("release") => {
            let mut bump = release::Bump::Patch;
            let mut explicit = None;
            let mut dry_run = false;
            let mut no_hook = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--version" => {
                        explicit = Some(args.next().context("--version needs a value")?)
                    }
                    "--dry-run" => dry_run = true,
                    "--no-hook" => no_hook = true,
                    "patch" => bump = release::Bump::Patch,
                    "minor" => bump = release::Bump::Minor,
                    "major" => bump = release::Bump::Major,
                    other => bail!("unknown release argument {other}"),
                }
            }
            let root = std::env::current_dir().context("reading the working directory")?;
            release::run(&root, explicit.as_deref(), bump, dry_run, no_hook)
        }
        other => bail!(
            "usage: cargo xtask fetch-ocr [--target TRIPLE] [--dest DIR] | \
             cargo xtask release [patch|minor|major] [--version X.Y.Z] \
             [--dry-run] [--no-hook] (got {other:?})"
        ),
    }
}

fn fetch_ocr(triple: &str, dest: &std::path::Path) -> Result<()> {
    let asset = assets::asset_for(triple)
        .with_context(|| format!("no prebuilt tesseract for {triple}"))?;
    let archive = download(&format!(
        "{}/{}/{}",
        assets::RELEASE_BASE,
        assets::TESSERACT_RELEASE,
        asset.file
    ))?;
    assets::verify(&archive, asset.sha256)?;
    let traineddata = download(assets::SPA_URL)?;
    assets::verify(&traineddata, assets::SPA_SHA256)?;
    fetch::write_layout(dest, &archive, &traineddata)?;
    println!("wrote {} for {triple}", dest.display());
    Ok(())
}

fn download(url: &str) -> Result<Vec<u8>> {
    let response = ureq::get(url)
        .call()
        .with_context(|| format!("downloading {url}"))?;
    let mut bytes = Vec::new();
    response.into_reader().read_to_end(&mut bytes)?;
    Ok(bytes)
}
