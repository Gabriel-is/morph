//! Chromium sub-process entry point (renderer, GPU, utility...). On macOS it
//! lives in `Morph Helper*.app` bundles inside the main app.
use cef::{args::Args, *};

fn main() {
    let args = Args::new();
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
