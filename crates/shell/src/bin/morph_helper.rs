//! Chromium sub-process entry point (renderer, GPU, utility...). On macOS it
//! lives in `Morph Helper*.app` bundles inside the main app.
use cef::{args::Args, *};

fn main() {
    let args = Args::new();
    // Before the framework loads: confine this process (security bite 10).
    // Chromium's launcher says how in our arguments; without its request
    // (`--no-sandbox`) this does nothing. If the sandbox can't be set up, it
    // panics, so a page never runs unconfined by accident. It must live as
    // long as `execute_process`.
    #[cfg(target_os = "macos")]
    let _sandbox = {
        let mut sandbox = cef::sandbox::Sandbox::new();
        sandbox.initialize(args.as_main_args());
        sandbox
    };
    #[cfg(target_os = "macos")]
    let _loader = {
        let exe = std::env::current_exe().expect("current_exe");
        let loader = library_loader::LibraryLoader::new(&exe, true);
        assert!(loader.load(), "failed to load the CEF framework");
        loader
    };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    std::process::exit(code);
}
