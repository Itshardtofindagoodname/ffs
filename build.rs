use std::io::Write;
use std::path::Path;

/// Packs the files in this folder of assets, for `font::unpack`.
fn pack(folder: &Path, to: &Path) {
    println!("cargo:rerun-if-changed={}", folder.display());
    std::fs::create_dir_all(to).expect("a folder for packed files");
    for file in std::fs::read_dir(folder).expect("the assets").flatten() {
        let to = to.join(file.file_name());
        if file.path().is_dir() {
            pack(&file.path(), &to);
            continue;
        }
        let out = std::fs::File::create(to).expect("a packed file");
        let mut out = flate2::write::ZlibEncoder::new(out, flate2::Compression::best());
        out.write_all(&std::fs::read(file.path()).expect("an asset")).expect("a packed file");
        out.finish().expect("a packed file");
    }
}

fn main() {
    let packed = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo")).join("packed");
    for folder in ["fonts/more", "remote"] {
        pack(&Path::new("assets").join(folder), &packed.join(folder));
    }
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
