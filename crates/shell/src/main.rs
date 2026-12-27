//! Morph browser process.

/// Log a line to stderr, never panicking. `eprintln!` panics when stderr is
/// a broken pipe (e.g. the process that launched us was killed), and a panic
/// on a shutdown path once left an orphan that never exited. A failed log
/// write is ignored instead.
macro_rules! log {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

mod adblock;
mod app;
mod applinks;
mod approval;
mod cdp_socket;
mod config;
mod hide;
mod import;
mod keychain;
mod lenses;
mod linkparams;
mod cookies;
mod loopback;
mod marks;
mod picker;
mod platform;
mod profile;
mod quit;
mod runtime;
mod session;
mod surface;
mod tabs;

use cef::{args::Args, *};
use config::Config;

fn main() {
    let as_app = profile::opened_as_app();
    let _guard = platform::load_cef(false);
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    platform::install_application();

    let args = Args::new();
    let Some(cmd) = args.as_cmd_line() else {
        log!("morph: failed to parse command line");
        std::process::exit(2);
    };

    // Sub-processes re-enter here on platforms without a separate helper.
    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    if code >= 0 {
        std::process::exit(code);
    }

    let mut config = match Config::from_command_line(&cmd, as_app) {
        Ok(c) => c,
        Err(e) => {
            log!("morph: {e}");
            if as_app {
                platform::tell("Morph can't start", &e);
            }
            std::process::exit(2);
        }
    };

    if let Some(fd) = config.lifeline_fd {
        config.lifeline_fd = Some(app::protect_lifeline(fd)); // before CEF spawns helpers
    }
    let keep_answer = match (config.test_keep_answer, config.surface) {
        (Some(a), _) => cookies::Ask::Test(a),
        (None, config::Surface::Native) => cookies::Ask::Window,
        (None, config::Surface::Offscreen) => cookies::Ask::Nobody,
    };
    cookies::configure(config.cookie_cap_days, config.keep_sites.clone(), &config.profile_dir, keep_answer);
    lenses::configure(config.profile_dir.clone(), keep_answer, config.themes);

    // CDP on a private unix socket, always on (docs/design/security.md, S2 +
    // bite 3). Default path <runtime dir>/<pid>.sock; --cdp-socket overrides.
    // Clients authenticate with the token in <runtime dir>/<pid>.json.
    let run_dir = match runtime::dir() {
        Ok(d) => d,
        Err(e) => {
            log!("morph: {e}");
            std::process::exit(2);
        }
    };
    let stale = runtime::sweep(&run_dir);
    if stale > 0 {
        log!("morph: swept {stale} stale runtime entr{}", if stale == 1 { "y" } else { "ies" });
    }
    let sock = CefString::from("cdp-socket");
    let socket_path = match CefString::from(&cmd.switch_value(Some(&sock))).to_string() {
        p if cmd.has_switch(Some(&sock)) != 0 && !p.is_empty() => std::path::PathBuf::from(p),
        _ => match runtime::socket_path(&run_dir, std::process::id()) {
            Ok(p) => p,
            Err(e) => {
                log!("morph: {e}");
                std::process::exit(2);
            }
        },
    };
    if socket_path.as_os_str().len() > cdp_socket::MAX_PATH {
        log!("morph: socket path {} is longer than {} bytes; refusing", socket_path.display(), cdp_socket::MAX_PATH);
        std::process::exit(2);
    }
    // S1: who may connect without asking. The launcher holding our lifeline
    // owns this instance; anyone else is asked when the window is visible.
    // SAFETY: getppid has no preconditions.
    let owner = config.lifeline_fd.map(|_| unsafe { libc::getppid() });
    approval::configure(config.ask_clients, owner, config.test_approval);
    // Chromium's browser-level CDP, over pipes private to this process.
    if let Err(e) = cdp_socket::open_pipe() {
        log!("morph: {e}");
        std::process::exit(2);
    }
    cdp_socket::configure(socket_path.clone());
    if config.surface == config::Surface::Offscreen {
        cdp_socket::own_tabs();
    }
    let surface = match config.surface {
        config::Surface::Offscreen => "offscreen",
        config::Surface::Native => "headed",
    };
    // Bound now so its URL goes in the discovery file; served once the hub runs.
    let loopback = if config.cdp_loopback {
        match loopback::bind() {
            Ok(port) => Some(loopback::url(port)),
            Err(e) => {
                log!("morph: {e}");
                cdp_socket::cleanup();
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    // Chromium's own sandbox confines every page's process (security bite 10).
    // `--no-sandbox` is for debugging only.
    let sandbox = cmd.has_switch(Some(&CefString::from("no-sandbox"))) == 0;
    if !sandbox {
        log!("morph: WARNING: Chromium's sandbox is OFF (--no-sandbox); a hostile page could take over your account. Debugging only.");
    }
    if let Err(e) = runtime::publish(&run_dir, &socket_path, surface, &config.profile_dir, loopback.as_deref(), sandbox) {
        log!("morph: {e}");
        cdp_socket::cleanup();
        std::process::exit(2);
    }

    // Ad and tracker blocking (docs/design/adblock.md), on with no flags: the
    // built-in tracker list, plus the bundled lists or --adblock-lists. The
    // off switch exists only so tests can show what stock Chromium lets through.
    let off = cmd.has_switch(Some(&CefString::from("test-only-no-tracker-blocking"))) != 0;
    if off {
        log!("morph: WARNING: tracker blocking is OFF (--test-only-no-tracker-blocking); sites can track you");
    } else {
        log!("morph: built-in tracker blocking on, {} rules", adblock::init_floor());
    }
    let lists = CefString::from("adblock-lists");
    let mut own_lists = false;
    if !off && cmd.has_switch(Some(&lists)) != 0 {
        let dir = CefString::from(&cmd.switch_value(Some(&lists))).to_string();
        match adblock::init(std::path::Path::new(&dir)) {
            Ok(l) => {
                own_lists = true;
                log!(
                    "morph: adblock: {} list{}, {} rules, loaded in {} ms",
                    l.lists,
                    if l.lists == 1 { "" } else { "s" },
                    l.rules,
                    l.millis
                );
            }
            Err(e) => log!("morph: adblock: can't use --adblock-lists: {e}"),
        }
    }
    if !off && !own_lists {
        match adblock::init_bundled() {
            Ok((versions, ms)) => log!("morph: adblock: bundled lists ({versions}), loaded in {ms} ms"),
            Err(e) => log!("morph: adblock: no bundled lists, only the built-in trackers are blocked: {e}"),
        }
    }

    if !config.temp_profile && !config.handing_over {
        let fixed = repair_profile(&config.profile_dir, 3);
        if fixed > 0 {
            log!("morph: repaired {fixed} unusable folder{} in the profile", if fixed == 1 { "" } else { "s" });
        }
    }

    if !config.handing_over
        && let Err(e) = keychain::prepare(&config)
    {
        log!("morph: {e}");
        if config.surface == config::Surface::Native && !config.background {
            platform::tell("Morph can't open your profile", &e);
        }
        cdp_socket::cleanup();
        std::process::exit(2);
    }

    if !config.handing_over {
        import::clean(&config.profile_dir);
    }
    if let Some(from) = &config.import_from {
        // Looked at again: the Keychain question may have taken a while.
        let done = if profile::in_use(&config.profile_dir) {
            Err("Morph is running with this profile; quit it before importing".into())
        } else {
            import::run(from, &config.profile_dir)
        };
        match done {
            Ok(n) => log!("morph: imported {} bookmarks and {} visits", n.bookmarks, n.visits),
            Err(e) => {
                log!("morph: import: {e}");
                if config.surface == config::Surface::Native && !config.background {
                    platform::tell("Morph couldn't import", &e);
                }
                cdp_socket::cleanup();
                std::process::exit(2);
            }
        }
    }

    if config.background && std::env::var_os("MORPH_TEST_SHOW").is_none() {
        platform::hide_windows();
    }
    platform::prepare_surface(config.surface, config.background);
    let settings = Settings {
        no_sandbox: !sandbox as _,
        windowless_rendering_enabled: true as _,
        root_cache_path: CefString::from(config.profile_dir.to_string_lossy().as_ref()),
        cache_path: CefString::from(config.profile_dir.join("default").to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let mut app = app::MorphApp::new(config.clone());
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut());
    let scratch = config.temp_profile.then(|| config.profile_dir.clone());
    if ok != 1 {
        let handed_over = get_exit_code() == Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED.get_raw() as i32;
        if handed_over {
            log!("morph: Morph is already running with this profile; using that one ({})", config.url);
        } else {
            log!("morph: CEF failed to initialize");
        }
        cdp_socket::cleanup();
        if let Some(dir) = &scratch {
            let _ = std::fs::remove_dir_all(dir);
        }
        std::process::exit(if handed_over { 0 } else { 1 });
    }
    if config.handing_over {
        // The other Morph quit in the meantime, so this one got the profile,
        // but without its protections set up. Don't browse like that.
        log!("morph: the Morph using this profile just quit; open Morph again");
        cdp_socket::cleanup();
        std::process::exit(1);
    }
    platform::prepare_surface(config.surface, config.background);
    // After initialize, so these replace Chromium's default signal handling.
    app::set_shutdown_policy(app::ShutdownPolicy {
        scratch: scratch.clone(),
        deadline: config.shutdown_deadline,
        stall: config.stall_shutdown,
    });
    app::install_signal_shutdown(config.quit_signal);
    if let Some(fd) = config.lifeline_fd {
        app::watch_lifeline(fd);
    }
    // Every CDP client (unix socket or loopback) goes through the hub, so the
    // hub always knows whether anyone is connected.
    match config.idle_exit {
        Some(idle) if cdp_socket::enabled() => {
            log!("morph: idle exit after {} with no client", config::human(idle));
            app::watch_idle(idle);
        }
        Some(_) => log!("morph: idle exit off: no CDP socket"),
        None => {}
    }
    if config.swept > 0 {
        log!("morph: swept {} stale temp profile{}", config.swept, if config.swept == 1 { "" } else { "s" });
    }

    // Not "CDP on unix socket ...": tools wait for that line, which
    // cdp_socket prints once the socket is really listening.
    let cdp = if loopback.is_some() { "cdp: socket + loopback" } else { "cdp: socket only, no TCP" };
    log!("morph: {:?} surface, {cdp}, url {}", config.surface, config.url);
    run_message_loop();
    session::ended();
    app::loop_ended();
    if adblock::enabled() {
        let (blocked, checked) = adblock::stats();
        log!("morph: adblock blocked {blocked} of {checked} requests");
    }
    shutdown();
    cdp_socket::cleanup();
    log!("morph: shut down");
    // Our own scratch profile; a caller-supplied --profile-dir is kept.
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Make folders in the profile usable again if their owner can't enter them.
/// Morph before 2026-12-23 could leave one that way (see
/// `cdp_socket::configure`), and Chromium then never saves to it. Symlinks
/// aren't followed. Returns how many it fixed.
fn repair_profile(dir: &std::path::Path, depth: u32) -> usize {
    use std::os::unix::fs::PermissionsExt;
    let mut fixed = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // DirEntry's metadata doesn't follow symlinks.
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_dir() {
            continue;
        }
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o700 != 0o700
            && std::fs::set_permissions(entry.path(), std::fs::Permissions::from_mode(mode | 0o700)).is_ok()
        {
            fixed += 1;
        }
        if depth > 1 {
            fixed += repair_profile(&entry.path(), depth - 1);
        }
    }
    fixed
}
