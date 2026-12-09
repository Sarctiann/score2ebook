# Third-party software

score2ebook is AGPL-3.0-only. It is built on the components below; released
binaries also carry the Tesseract licence files inside the bundle, under
`tesseract/LICENSES/` and `tesseract/THIRD-PARTY.md`.

| Component | Licence | Licence text | In a release |
|---|---|---|---|
| MuPDF | AGPL-3.0-only | https://www.gnu.org/licenses/agpl-3.0.html | linked into `s2e` and `s2eUI` |
| Tesseract | Apache-2.0 | https://github.com/tesseract-ocr/tesseract/blob/main/LICENSE | bundled binary |
| tessdata_fast (`spa.traineddata`) | Apache-2.0 | https://github.com/tesseract-ocr/tessdata_fast/blob/master/LICENSE | bundled model |
| Leptonica | BSD-2-Clause | https://github.com/DanBloomberg/leptonica/blob/master/LICENSE | linked into the bundled Tesseract |
| Tauri | MIT or Apache-2.0 | https://github.com/tauri-apps/tauri/blob/dev/LICENSE_APACHE | desktop shell |

The transitive Rust dependencies are pinned in `Cargo.lock` and carry their own
licences in their crates. Distributing this repository and its binaries under
AGPL-3.0 satisfies every licence above; a build without MuPDF (for example an
app-store build) would need the pdfium backend.
