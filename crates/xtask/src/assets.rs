use anyhow::{bail, Result};
use sha2::{Digest, Sha256};

pub const TESSERACT_RELEASE: &str = "5.5.3_5";
pub const TESSDATA_RELEASE: &str = "tessdata_fast-4.1.0";
pub const RELEASE_BASE: &str =
    "https://github.com/mikhailgarber/tesseract-portable/releases/download";

pub struct Asset {
    pub triple: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
}

pub const ASSETS: [Asset; 5] = [
    Asset {
        triple: "aarch64-apple-darwin",
        file: "tesseract-5.5.3_5-arm64-osx-portable.tar.gz",
        sha256: "b2bfb0a1b2dc4343847e952d84e8ef579428f20b56c38e0179c4f37b1b754673",
    },
    Asset {
        triple: "x86_64-apple-darwin",
        file: "tesseract-5.5.3_5-x64-osx-portable.tar.gz",
        sha256: "78522ad767df065a0364e886009bd3b0572ceb4f6dcec37aa7f17ca9af10d890",
    },
    Asset {
        triple: "aarch64-unknown-linux-gnu",
        file: "tesseract-5.5.3_5-arm64-linux-portable.tar.gz",
        sha256: "e19156c7fd34b998ea287848af7747c2d90a0e7c605d852aca19851242793820",
    },
    Asset {
        triple: "x86_64-unknown-linux-gnu",
        file: "tesseract-5.5.3_5-x64-linux-portable.tar.gz",
        sha256: "52c198f697eb8c9e49f20597f319bf384f15b5f8361dc1aa1b8b3254e04b610c",
    },
    Asset {
        triple: "x86_64-pc-windows-msvc",
        file: "tesseract-5.5.3_5-x64-windows-static.tar.gz",
        sha256: "be50ebf6b9cb5c58b440e3531fd4b5ca4ff476cf9505305b776ed6691fc9e3c1",
    },
];

pub const SPA_URL: &str =
    "https://github.com/mikhailgarber/tesseract-portable/releases/download/tessdata_fast-4.1.0/spa.traineddata";
pub const SPA_SHA256: &str =
    "6f2e04d02774a18f01bed44b1111f2cd7f3ba7ac9dc4373cd3f898a40ea6b464";

pub fn asset_for(triple: &str) -> Option<&'static Asset> {
    ASSETS.iter().find(|asset| asset.triple == triple)
}

pub fn host_triple() -> Option<&'static str> {
    let triple = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        _ => return None,
    };
    Some(triple)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn verify(bytes: &[u8], expected: &str) -> Result<()> {
    let actual = sha256_hex(bytes);
    if actual != expected {
        bail!("checksum mismatch: expected {expected}, got {actual}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_every_supported_triple() {
        assert_eq!(
            asset_for("aarch64-apple-darwin").unwrap().file,
            "tesseract-5.5.3_5-arm64-osx-portable.tar.gz"
        );
        assert_eq!(
            asset_for("x86_64-apple-darwin").unwrap().file,
            "tesseract-5.5.3_5-x64-osx-portable.tar.gz"
        );
        assert_eq!(
            asset_for("aarch64-unknown-linux-gnu").unwrap().file,
            "tesseract-5.5.3_5-arm64-linux-portable.tar.gz"
        );
        assert_eq!(
            asset_for("x86_64-unknown-linux-gnu").unwrap().file,
            "tesseract-5.5.3_5-x64-linux-portable.tar.gz"
        );
        assert_eq!(
            asset_for("x86_64-pc-windows-msvc").unwrap().file,
            "tesseract-5.5.3_5-x64-windows-static.tar.gz"
        );
        assert!(asset_for("aarch64-pc-windows-msvc").is_none());
    }

    #[test]
    fn sha256_matches_a_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_checksum_mismatch_is_an_error() {
        let error = verify(b"abc", "00").unwrap_err();
        assert!(format!("{error:#}").contains("checksum mismatch"));
    }
}
