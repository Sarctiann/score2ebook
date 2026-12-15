//! Live interactive session registry under the config directory.

use std::path::{Path, PathBuf};

use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Edit,
    Launcher,
    Preview,
    Api,
    Desktop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    pub pid: u32,
    pub port: u16,
    pub url: String,
    pub kind: SessionKind,
    pub source: Option<String>,
    /// Unix epoch milliseconds; orders sessions deterministically.
    pub started_at: u64,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// The directory holding one JSON file per live interactive session.
pub fn sessions_dir() -> Option<PathBuf> {
    super::project::settings_path()
        .and_then(|path| path.parent().map(|parent| parent.join("sessions")))
}

/// Holds one session registration file and removes it on drop.
#[derive(Debug)]
pub struct Registration {
    path: PathBuf,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn register(entry: SessionEntry) -> Result<Registration> {
    let dir = sessions_dir().ok_or_else(|| anyhow!("no config directory for sessions"))?;
    register_at(&dir, entry)
}

pub fn register_at(dir: &Path, entry: SessionEntry) -> Result<Registration> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let name = format!("{}-{}-{nonce}.json", entry.pid, entry.started_at);
    let path = dir.join(name);
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(&entry)?;
    fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("moving {} into place", tmp.display()))?;
    Ok(Registration { path })
}

pub fn live_sessions() -> Vec<SessionEntry> {
    sessions_dir().map_or_else(Vec::new, |dir| live_sessions_at(&dir))
}

pub fn live_sessions_at(dir: &Path) -> Vec<SessionEntry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut sessions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let parsed = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<SessionEntry>(&text).ok());
        match parsed {
            Some(session) if is_live(&session) => {
                let name = entry.file_name();
                sessions.push((name, session));
            }
            _ => {
                let _ = fs::remove_file(path);
            }
        }
    }
    sessions.sort_by(|(name_a, a), (name_b, b)| {
        b.started_at
            .cmp(&a.started_at)
            .then_with(|| name_a.cmp(name_b))
    });
    sessions.into_iter().map(|(_, session)| session).collect()
}

/// Whether a process with this pid is still alive. Used to prune stale
/// presence entries left by a crashed client on Unix.
pub fn process_alive(pid: u32) -> bool {
    pid_alive(pid)
}

pub fn is_live(entry: &SessionEntry) -> bool {
    if !pid_alive(entry.pid) {
        return false;
    }
    let address = SocketAddr::from(([127, 0, 0, 1], entry.port));
    TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok()
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: kill(pid, 0) only checks whether the process exists.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if result == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn entry(port: u16, kind: SessionKind, started_at: u64) -> SessionEntry {
        SessionEntry {
            pid: std::process::id(),
            port,
            url: format!("http://127.0.0.1:{port}/edit"),
            kind,
            source: Some("/tmp/book.S2E".to_owned()),
            started_at,
        }
    }

    fn entry_with_pid(pid: u32, port: u16) -> SessionEntry {
        SessionEntry {
            pid,
            port,
            url: format!("http://127.0.0.1:{port}/edit"),
            kind: SessionKind::Api,
            source: None,
            started_at: 50,
        }
    }

    #[cfg(unix)]
    fn dead_pid() -> u32 {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[test]
    fn registration_round_trips_and_removes_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let entry = entry(port, SessionKind::Api, 100);
        let registration = register_at(dir.path(), entry.clone()).unwrap();
        assert_eq!(live_sessions_at(dir.path()), vec![entry]);
        drop(registration);
        assert!(live_sessions_at(dir.path()).is_empty());
    }

    #[test]
    fn live_sessions_sort_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let first = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let second = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let older = entry(first.local_addr().unwrap().port(), SessionKind::Edit, 100);
        let newer = entry(second.local_addr().unwrap().port(), SessionKind::Preview, 200);
        let _a = register_at(dir.path(), older.clone()).unwrap();
        let _b = register_at(dir.path(), newer.clone()).unwrap();
        assert_eq!(live_sessions_at(dir.path()), vec![newer, older]);
    }

    #[cfg(unix)]
    #[test]
    fn stale_and_malformed_entries_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let stale = entry_with_pid(dead_pid(), port);
        let stale_path = dir.path().join("stale.json");
        std::fs::write(&stale_path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let bad_path = dir.path().join("garbage.json");
        std::fs::write(&bad_path, b"{not json").unwrap();
        assert!(live_sessions_at(dir.path()).is_empty());
        assert!(!stale_path.exists());
        assert!(!bad_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_dead_pid_with_a_live_port_is_not_live() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let entry = entry_with_pid(dead_pid(), port);
        assert!(!is_live(&entry));
    }
}
