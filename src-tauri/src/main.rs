// Prevents an additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if let Err(error) = score2ebook_mcp::run_stdio() {
            eprintln!("error: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    s2e_app_lib::run();
}
