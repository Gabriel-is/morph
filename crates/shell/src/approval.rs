//! Security S1: ask before a client takes control of a visible window.
//!
//! "<client> wants to control Morph. Allow?" The first time a client connects
//! to a headed Morph, the person at the window decides. "Allow" is remembered
//! (in `<config dir>/allowed-clients.json`, 0600); "Don't Allow" and no answer
//! within 60 s refuse the connection and are remembered only until Morph quits,
//! so a mis-click never locks a tool out for good.
//!
//! No prompt:
//! - off-screen (background) instances, unless `--approve-clients=ask`: the
//!   agent that started them owns them;
//! - the process that launched this Morph with a lifeline (`morph-mcp --launch`):
//!   it owns this instance too.
//!
//! A client is identified by its executable and its parent's executable (for
//! morph-mcp, the agent that runs it), from the unix socket's peer pid.
//! Loopback clients have no peer pid we can read, so they are asked every
//! launch and never remembered on disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// How long a connecting client waits for the person to answer.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

struct Settings {
    ask: bool,
    /// The launcher's pid (it holds our lifeline): trusted without asking.
    owner: Option<i32>,
    /// `--test-only-approval=allow|deny`: answer instead of a dialog.
    test_answer: Option<bool>,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
/// Answers given this launch, by client key.
static SESSION: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
/// One prompt at a time; a second client waits, then reuses a matching answer.
static PROMPTING: Mutex<()> = Mutex::new(());

pub fn configure(ask: bool, owner: Option<i32>, test_answer: Option<bool>) {
    if ask {
        let how = match test_answer {
            Some(true) => " (test: auto-allow)",
            Some(false) => " (test: auto-deny)",
            None => "",
        };
        log!("morph: new clients need approval{how}");
    }
    let _ = SETTINGS.set(Settings { ask, owner, test_answer });
}

/// Who is connecting.
pub struct Peer {
    pub pid: Option<i32>,
    /// Shown in the prompt and the log.
    pub label: String,
    /// What a remembered answer is keyed by; None = never remembered on disk.
    pub key: Option<String>,
}

impl Peer {
    /// A unix-socket client, from its pid.
    pub fn from_pid(pid: i32) -> Self {
        let exe = exe_path(pid);
        let parent = parent_pid(pid).and_then(exe_path);
        let name = |p: &Option<String>| p.as_deref().map(file_name).unwrap_or("an unknown program").to_string();
        let label = match &parent {
            Some(_) => format!("{} (pid {pid}, run by {})", name(&exe), name(&parent)),
            None => format!("{} (pid {pid})", name(&exe)),
        };
        let key = exe.map(|e| format!("{e} via {}", parent.unwrap_or_default()));
        Peer { pid: Some(pid), label, key }
    }

    /// A loopback (TCP) client.
    pub fn loopback(remote: std::net::SocketAddr) -> Self {
        Peer { pid: None, label: format!("a program on the loopback port (from {remote})"), key: None }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Does this client need asking at all? Cheap; no prompt.
pub fn needs_asking(peer: &Peer) -> bool {
    let Some(s) = SETTINGS.get() else { return false };
    if !s.ask || (peer.pid.is_some() && peer.pid == s.owner) {
        return false;
    }
    let key = session_key(peer);
    if SESSION.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&key)) {
        return false;
    }
    !peer.key.as_ref().is_some_and(|k| remembered().contains(k))
}

/// May this client control Morph? Blocks (up to `ANSWER_TIMEOUT`) while the
/// person decides. Call from connection threads only, never the UI thread.
pub fn approve(peer: &Peer) -> bool {
    let Some(s) = SETTINGS.get() else { return true };
    if !s.ask || (peer.pid.is_some() && peer.pid == s.owner) {
        return true;
    }
    let _one_at_a_time = PROMPTING.lock().unwrap_or_else(|e| e.into_inner());
    let key = session_key(peer);
    if let Some(&answer) = SESSION.lock().unwrap().as_ref().and_then(|m| m.get(&key)) {
        return answer;
    }
    if peer.key.as_ref().is_some_and(|k| remembered().contains(k)) {
        return true;
    }
    let answer = match s.test_answer {
        Some(a) => a,
        None => {
            let asked = std::time::Instant::now();
            match crate::platform::ask_allow(&peer.label, ANSWER_TIMEOUT) {
                Some(answer) => answer,
                // Quitting took the question down. That says nothing about the
                // client, and the quit may be called off: ask again next time.
                None if asked.elapsed() < ANSWER_TIMEOUT => {
                    log!("morph: {} asked to control Morph: not answered", peer.label);
                    return false;
                }
                None => false,
            }
        }
    };
    log!("morph: {} asked to control Morph: {}", peer.label, if answer { "allowed" } else { "refused" });
    SESSION.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, answer);
    if answer {
        if let Some(k) = &peer.key {
            remember(k);
        }
    }
    answer
}

fn session_key(peer: &Peer) -> String {
    peer.key.clone().unwrap_or_else(|| "loopback".into())
}

// ----------------------------------------------------- remembered answers ---

fn allow_file() -> Option<PathBuf> {
    crate::profile::config_dir().map(|d| d.join("allowed-clients.json"))
}

/// Remembered "Allow" answers. Ignored unless the file is ours and private.
fn remembered() -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let Some(path) = allow_file() else { return vec![] };
    let Ok(meta) = std::fs::symlink_metadata(&path) else { return vec![] };
    // SAFETY: getuid has no preconditions.
    if !meta.is_file() || meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o077 != 0 {
        log!("morph: ignoring {}: not a private file owned by you", path.display());
        return vec![];
    }
    let Ok(text) = std::fs::read_to_string(&path) else { return vec![] };
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

/// Add a client to the remembered list (written 0600, replaced atomically).
fn remember(key: &str) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let (Some(dir), Some(path)) = (crate::profile::config_dir(), allow_file()) else { return };
    let mut list = remembered();
    if list.iter().any(|k| k == key) {
        return;
    }
    list.push(key.to_string());
    let mut builder = std::fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    let _ = builder.recursive(true).create(&dir);
    let tmp = dir.join(format!(".allowed-clients.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| f.write_all(serde_json::to_string_pretty(&list).unwrap_or_default().as_bytes()))
        .and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        log!("morph: cannot remember the answer in {}: {e}", path.display());
    }
}

// ------------------------------------------------------- process identity ---

/// The executable of `pid` (macOS `proc_pidpath`).
pub fn exe_path(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: proc_pidpath writes at most buf.len() bytes into our buffer.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}

/// The parent of `pid` (macOS `proc_pidinfo(PROC_PIDTBSDINFO)`).
fn parent_pid(pid: i32) -> Option<i32> {
    // SAFETY: proc_bsdinfo is plain data; proc_pidinfo fills it.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
    (n == size && info.pbi_ppid > 1).then_some(info.pbi_ppid as i32)
}

/// The pid at the other end of a unix socket (macOS `LOCAL_PEERPID`).
pub fn peer_pid(stream: &std::os::unix::net::UnixStream) -> Option<i32> {
    use std::os::fd::AsRawFd;
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: getsockopt writes a pid_t into our local.
    let ok = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len) } == 0;
    (ok && pid > 0).then_some(pid)
}
