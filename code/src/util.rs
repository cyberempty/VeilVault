//! Safe names, atomic writes, randomness, formatting.

use crate::error::{err, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random generator");
    b
}

/// Uniform random number in 0..n (n > 0).
pub fn random_below(n: u64) -> u64 {
    let zone = u64::MAX - (u64::MAX % n);
    loop {
        let v = u64::from_le_bytes(random_bytes::<8>());
        if v < zone {
            return v % n;
        }
    }
}

fn random_tag() -> String {
    random_bytes::<6>().iter().map(|b| format!("{b:02x}")).collect()
}

fn is_reserved(stem: &str) -> bool {
    let s = stem.trim().to_ascii_uppercase();
    matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT")) && matches!(s.as_bytes()[3], b'1'..=b'9'))
}

/// Safe single file/folder name: no path, no invalid or reserved Windows names.
pub fn sanitize_name(name: &str) -> String {
    let base = name.replace('\\', "/");
    let base = base.rsplit('/').next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !c.is_control() && !"<>:\"|?*".contains(*c)).collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).chars().take(200).collect::<String>();
    if cleaned.is_empty() {
        return "extracted_file".into();
    }
    let stem = cleaned.split('.').next().unwrap_or("");
    if is_reserved(stem) {
        return format!("_{cleaned}");
    }
    cleaned
}

/// Free path inside `dir` for `name` (adds " (1)", " (2)"... when it exists).
pub fn unique_path(dir: &Path, name: &str) -> Result<PathBuf> {
    let first = dir.join(name);
    if !first.exists() {
        return Ok(first);
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    for i in 1..10000 {
        let cand = dir.join(format!("{stem} ({i}){ext}"));
        if !cand.exists() {
            return Ok(cand);
        }
    }
    err("Could not find a free file name in the destination folder")
}

/// Write a secret file (key file). On Unix it is readable by its owner only (0600).
pub fn write_secret(path: &Path, data: &[u8]) -> Result<()> {
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    #[cfg(unix)]
    {
        // An already existing file keeps its old mode with open(): tighten it.
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

/// Write through a temporary file renamed at the end: no half-written output.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".vv_{}.tmp", random_tag()));
    let res = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(res?)
}

pub fn tag() -> String {
    random_tag()
}

pub fn format_size(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{} B", n) } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_name("../../evil.txt"), "evil.txt");
        assert_eq!(sanitize_name("C:\\x\\y\\z.exe"), "z.exe");
        assert_eq!(sanitize_name("con.txt"), "_con.txt");
        assert_eq!(sanitize_name("LPT1"), "_LPT1");
        assert_eq!(sanitize_name("a<b>c?.txt  "), "abc.txt");
        assert_eq!(sanitize_name(""), "extracted_file");
        assert_eq!(sanitize_name("..."), "extracted_file");
    }

    #[cfg(unix)]
    #[test]
    fn secret_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let p = std::env::temp_dir().join(format!("vv_secret_{}.key", tag()));
        std::fs::write(&p, b"old").unwrap(); // pre-existing, world-readable
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_secret(&p, &[7u8; 256]).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), vec![7u8; 256]);
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn random_below_in_range() {
        for _ in 0..1000 {
            assert!(random_below(7) < 7);
        }
        assert_eq!(random_below(1), 0);
    }
}
