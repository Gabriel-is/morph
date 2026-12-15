//! Morph browser process.

mod adblock;
mod app;
mod cdp_socket;
mod config;
mod platform;
mod surface;

use cef::{args::Args, *};
use config::Config;

fn main() {
    let _guard = platform::load_cef(false);
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    platform::install_application();

    let args = Args::new();
    let Some(cmd) = args.as_cmd_line() else {
        eprintln!("morph: failed to parse command line");
        std::process::exit(2);
    };

    // Sub-processes re-enter here on platforms without a separate helper.
    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    if code >= 0 {
        std::process::exit(code);
    }

    let config = match Config::from_command_line(&cmd) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("morph: {e}");
            std::process::exit(2);
        }
    };

    // LAB: CDP on a private unix socket via CEF's in-process DevTools API.
    let sock = CefString::from("cdp-socket");
    if cmd.has_switch(Some(&sock)) != 0 {
        cdp_socket::configure(std::path::PathBuf::from(CefString::from(&cmd.switch_value(Some(&sock))).to_string()));
    }

    // Ad and tracker blocking (docs/design/adblock.md).
    let lists = CefString::from("adblock-lists");
    if cmd.has_switch(Some(&lists)) != 0 {
        let dir = CefString::from(&cmd.switch_value(Some(&lists))).to_string();
        match adblock::init(std::path::Path::new(&dir)) {
            Ok(l) => eprintln!(
                "morph: adblock: {} list{}, {} rules, loaded in {} ms",
                l.lists,
                if l.lists == 1 { "" } else { "s" },
                l.rules,
                l.millis
            ),
            Err(e) => eprintln!("morph: adblock disabled: {e}"),
        }
    }

    let settings = Settings {
        no_sandbox: true as _,
        windowless_rendering_enabled: true as _,
        remote_debugging_port: config.cdp_port as _,
        root_cache_path: CefString::from(config.profile_dir.to_string_lossy().as_ref()),
        cache_path: CefString::from(config.profile_dir.join("default").to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let mut app = app::MorphApp::new(config.clone());
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut());
    let scratch = config.temp_profile.then(|| config.profile_dir.clone());
    if ok != 1 {
        eprintln!("morph: CEF failed to initialize");
        if let Some(dir) = &scratch {
            let _ = std::fs::remove_dir_all(dir);
        }
        std::process::exit(1);
    }
    platform::prepare_surface(config.surface);
    // After initialize, so these replace Chromium's default signal handling.
    app::install_signal_shutdown(scratch.clone());

    eprintln!(
        "morph: {:?} surface, CDP on 127.0.0.1:{}, url {}",
        config.surface, config.cdp_port, config.url
    );
    run_message_loop();
    if adblock::enabled() {
        let (blocked, checked) = adblock::stats();
        eprintln!("morph: adblock blocked {blocked} of {checked} requests");
    }
    shutdown();
    eprintln!("morph: shut down");
    // Our own scratch profile; a caller-supplied --profile-dir is kept.
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
}
