//! Desktop shell: shows the start screen, or opens a session directly when the
//! source and the output are given on the command line. The editor itself is
//! the same server the CLI uses.

mod start;

use std::path::PathBuf;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            start::initial_state,
            start::describe_source,
            start::pick_source,
            start::pick_project,
            start::pick_output,
            start::open_session,
        ])
        .setup(|app| {
            let mut arguments = std::env::args().skip(1);
            let source = arguments.next().map(PathBuf::from);
            let output = arguments.next().map(PathBuf::from);
            if let (Some(source), Some(output)) = (source, output) {
                if source.is_file() {
                    let receiver = start::spawn_session(start::direct_request(source, output));
                    match receiver.recv() {
                        Ok(Ok(port)) => match start::editor_window(app.handle(), port) {
                            Ok(()) => return Ok(()),
                            Err(error) => eprintln!("s2e: {error:#}"),
                        },
                        Ok(Err(error)) => eprintln!("s2e: {error:#}"),
                        Err(_) => {
                            eprintln!("s2e: the editor thread stopped before it was ready");
                        }
                    }
                    app.handle().exit(1);
                    return Ok(());
                }
            }

            if let Err(error) = start::start_window(app.handle()) {
                eprintln!("s2e: {error:#}");
                app.handle().exit(1);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the s2e app");
}
