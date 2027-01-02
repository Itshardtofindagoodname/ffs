//! ffs: compiled shaders on disk. FXC takes about 80 ms of every start.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::OnceLock,
    vec::Vec,
};

/// Without a folder nothing is kept.
pub static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// More than this, and the old ones go. Only someone who writes effects gets there.
const MOST: usize = 100;

fn sum(data: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

fn file(folder: &Path, key: &[u8]) -> PathBuf {
    folder.join(std::format!("{:016x}.dxbc", sum(key)))
}

/// What was compiled from exactly this key. A file that is damaged or cut off counts as none.
pub fn read(folder: &Path, key: &[u8]) -> Option<Vec<u8>> {
    let data = fs::read(file(folder, key)).ok()?;
    let (expected, rest) = data.split_first_chunk()?;
    let code = rest.strip_prefix(key)?;
    (u64::from_le_bytes(*expected) == sum(rest) && code.starts_with(b"DXBC")).then(|| code.to_vec())
}

/// A failure only means that the next start compiles again.
pub fn write(folder: &Path, key: &[u8], code: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let old: Vec<_> = fs::read_dir(folder)?.flatten().map(|f| f.path()).collect();
    if old.len() >= MOST {
        for path in old.iter().filter(|p| p.extension().is_some_and(|e| e == "dxbc")) {
            let _ = fs::remove_file(path);
        }
    }
    let rest = [key, code].concat();
    let path = file(folder, key);
    // Another ffs may read it at this moment, so it appears at once.
    let new = path.with_extension(std::format!("{}-{:?}", std::process::id(), std::thread::current().id()));
    fs::write(&new, [&sum(&rest).to_le_bytes()[..], &rest].concat())?;
    fs::rename(&new, &path).inspect_err(|_| drop(fs::remove_file(&new)))
}
