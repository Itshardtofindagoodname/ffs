fn main() {
    println!("cargo:rerun-if-changed=public/ffs.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("public/ffs.ico").compile().expect("the icon");
        // The console of Windows itself swallows sixel and kitty pictures. This newer one is loaded from next to ffs.
        println!("cargo:rerun-if-changed=packaging/windows/console");
        if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
            let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
            let target = out.ancestors().nth(3).expect("inside the target folder");
            for (dir, name) in [
                (target.to_owned(), "conpty.dll"),
                (target.to_owned(), "OpenConsole.exe"),
                (target.join("deps"), "conpty.dll"),
                (target.join("deps"), "OpenConsole.exe"),
            ] {
                // Fails while an ffs from this folder runs, which has the same files.
                let _ = std::fs::copy(std::path::Path::new("packaging/windows/console").join(name), dir.join(name));
            }
        }
    }
}
