//! Finding Morph instances (docs/design/security.md, bite 4): discovery
//! files in the runtime dir, `--instance`, and `--launch`.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Instance {
    pub pid: i32,
    pub socket: String,
    pub token: String,
    pub surface: String,
    pub started: u64,
}

/// $MORPH_RUNTIME_DIR, or ~/Library/Application Support/Morph/run (same rule
/// as the shell).
pub fn runtime_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MORPH_RUNTIME_DIR") {
        return Some(d.into());
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Morph/run"))
}

pub fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

pub fn read(path: &Path) -> Result<Instance> {
    use std::os::unix::fs::MetadataExt;
    // Only trust discovery files that are ours and private.
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    // SAFETY: geteuid has no preconditions.
    if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        bail!("{} is not a private file owned by you; ignoring it", path.display());
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let v: Value = serde_json::from_str(&text).with_context(|| format!("{} is not a Morph discovery file", path.display()))?;
    let get = |k: &str| v[k].as_str().map(str::to_string).ok_or_else(|| anyhow!("{} has no {k}", path.display()));
    Ok(Instance {
        pid: v["pid"]
            .as_i64()
            .and_then(|p| i32::try_from(p).ok())
            .filter(|p| *p > 0)
            .ok_or_else(|| anyhow!("{} has no valid pid", path.display()))?,
        socket: get("socket")?,
        token: get("token")?,
        surface: v["surface"].as_str().unwrap_or("?").to_string(),
        started: v["started"].as_u64().unwrap_or(0),
    })
}

/// Live instances, oldest first.
pub fn list() -> Vec<Instance> {
    let Some(dir) = runtime_dir() else { return vec![] };
    let Ok(entries) = std::fs::read_dir(&dir) else { return vec![] };
    let mut out: Vec<Instance> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| read(&p).ok())
        .filter(|i| alive(i.pid))
        .collect();
    out.sort_by_key(|i| i.started);
    out
}

/// The instance serving `socket` (for `--cdp unix:<path>`).
pub fn for_socket(socket: &str) -> Result<Instance> {
    let want = std::fs::canonicalize(socket).unwrap_or_else(|_| socket.into());
    list()
        .into_iter()
        .find(|i| std::fs::canonicalize(&i.socket).unwrap_or_else(|_| i.socket.clone().into()) == want)
        .ok_or_else(|| anyhow!("no running Morph serves {socket} (no matching discovery file)"))
}

/// `--instance <pid | path to .json | path to .sock>`.
pub fn select(spec: &str) -> Result<Instance> {
    if let Ok(pid) = spec.parse::<i32>() {
        return list().into_iter().find(|i| i.pid == pid).ok_or_else(|| anyhow!("no running Morph with pid {pid}"));
    }
    if spec.ends_with(".json") {
        return read(Path::new(spec));
    }
    for_socket(spec)
}

/// No flag: exactly one running instance, or a helpful error.
pub fn only() -> Result<Instance> {
    let all = list();
    match all.len() {
        0 => bail!(
            "no running Morph found in {}. Start one (morph --headed ...) or use morph-mcp --launch",
            runtime_dir().map(|d| d.display().to_string()).unwrap_or_default()
        ),
        1 => Ok(all.into_iter().next().unwrap()),
        n => {
            let rows: Vec<String> = all.iter().map(|i| format!("  pid {} ({})", i.pid, i.surface)).collect();
            bail!("{n} Morph instances are running; pick one with --instance <pid>:\n{}", rows.join("\n"))
        }
    }
}

/// `--launch`: start a private Morph whose lifeline is held by this process,
/// so it dies with the bridge. Returns once its discovery file is up.
pub fn launch(shell_args: &[String]) -> Result<Instance> {
    use std::os::unix::process::CommandExt;
    let bin = match std::env::var_os("MORPH_BIN") {
        Some(b) => PathBuf::from(b),
        None => {
            // target/<profile>/morph-mcp -> target/bundle/morph.app/Contents/MacOS/morph
            let exe = std::env::current_exe()?;
            exe.parent().and_then(|p| p.parent()).map(|t| t.join("bundle/morph.app/Contents/MacOS/morph")).unwrap_or_default()
        }
    };
    if !bin.exists() {
        bail!("Morph binary not found at {} (set MORPH_BIN)", bin.display());
    }
    let mut fds = [0i32; 2];
    // SAFETY: pipe writes two fds into our array.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        bail!("cannot create lifeline pipe");
    }
    let (read_end, write_end) = (fds[0], fds[1]);
    // Our write end must not leak into the child, or EOF would never come.
    // SAFETY: fcntl on our own fd.
    unsafe { libc::fcntl(write_end, libc::F_SETFD, libc::FD_CLOEXEC) };
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg("--cdp-port=0").arg("--lifeline-fd=3").args(shell_args);
    // Never let Morph write to our stdout: that's the MCP channel.
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
    // SAFETY: only async-signal-safe dup2 between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(read_end, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().with_context(|| format!("cannot launch {}", bin.display()))?;
    // SAFETY: closing the child's end in the parent.
    unsafe { libc::close(read_end) };
    // The write end (`write_end`) stays open for the bridge's whole life: we
    // never close it, and it's close-on-exec, so it dies with this process.
    let _ = write_end;
    let pid = child.id() as i32;
    eprintln!("morph-mcp: launched Morph pid {pid}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        // try_wait reaps it if it died: a zombie would still answer kill(pid, 0).
        if let Ok(Some(status)) = child.try_wait() {
            bail!("launched Morph (pid {pid}) exited during startup ({status})");
        }
        if let Some(i) = list().into_iter().find(|i| i.pid == pid) {
            if Path::new(&i.socket).exists() {
                // Reap it whenever it eventually exits (no zombie).
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(i);
            }
        }
        if std::time::Instant::now() > deadline {
            bail!("launched Morph (pid {pid}) did not publish its socket within 30 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
