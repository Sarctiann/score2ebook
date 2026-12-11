//! Writes the synthetic scanned page to a path, for the browser OCR check.
//!
//! Usage: `cargo run -p score2ebook-testkit --example gen_scan -- <out.pdf>`

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: gen_scan <out.pdf>");
    let fixture = score2ebook_testkit::build_scanned_fixture();
    std::fs::copy(fixture.path(), &out).expect("writing the fixture");
    println!("{out}");
}
