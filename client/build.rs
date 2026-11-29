fn main() {
    #[cfg(windows)]
    {
        // `cfg(windows)` in a build script is the machine doing the building, which is not the
        // machine being built for: cross-compiling to wasm from Windows still takes this branch,
        // and a Windows resource is no use to a wasm module.
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.compile().unwrap();
        }
    }
}
