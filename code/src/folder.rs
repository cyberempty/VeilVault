//! Folder archive: a folder becomes ONE byte stream handled like a file.
//!
//!   magic   89 "VVDIR" 1A 0A
//!   folder  : 1 (u8) | path length (u16) | path (UTF-8)
//!   file    : 2 (u8) | path length (u16) | path | size (u64) | data
//!   end     : 0 (u8)
//!
//! Paths use "/", items are stored in pre-order sorted by name, integers are
//! little-endian. Links, junctions and special files are skipped. Restoring first
//! validates the WHOLE archive, builds in a hidden staging folder and renames at the
//! end: nothing is ever overwritten and nothing is written outside the destination.

use crate::error::{err, Result};
use crate::util::{sanitize_name, unique_path};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"\x89VVDIR\x1a\n";
const K_END: u8 = 0;
const K_DIR: u8 = 1;
const K_FILE: u8 = 2;
const MAX_ENTRIES: usize = 2_000_000;
const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 128;

pub fn is_folder_data(d: &[u8]) -> bool {
    d.starts_with(MAGIC)
}

fn is_link(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true; // reparse point: junction, etc.
        }
    }
    false
}

/// Total size of the regular files in a folder (links skipped).
pub fn folder_size(root: &Path) -> Result<u64> {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir)? {
            let e = e?;
            let m = fs::symlink_metadata(e.path())?;
            if is_link(&m) {
                continue;
            }
            if m.is_dir() {
                stack.push(e.path());
            } else if m.is_file() {
                total += m.len();
            }
        }
    }
    Ok(total)
}

/// Returns (archive, skipped links).
pub fn pack_folder(root: &Path, max_bytes: u64) -> Result<(Vec<u8>, u32)> {
    struct Ctx {
        out: Vec<u8>,
        skipped: u32,
        total: u64,
        count: usize,
        max: u64,
    }
    fn walk(c: &mut Ctx, dir: &Path, rel: &str, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return err("Folder tree is too deep");
        }
        let mut entries: Vec<(String, PathBuf, fs::Metadata)> = Vec::new();
        for e in fs::read_dir(dir)? {
            let e = e?;
            let m = fs::symlink_metadata(e.path())?;
            let name = match e.file_name().into_string() {
                Ok(n) => n,
                Err(n) => return err(format!("File name is not valid text: {n:?}")),
            };
            entries.push((name, e.path(), m));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        // Linux and macOS allow names that an archive must refuse, so that it can be
        // restored on any system (Windows included). Stop now, with a clear message,
        // instead of producing a file that could never be opened again.
        let mut lower: HashSet<String> = HashSet::new();
        for (name, _, m) in &entries {
            if is_link(m) {
                continue;
            }
            if !valid_part(name) {
                return err(format!(
                    "\"{name}\" cannot be stored: it contains a character not allowed on Windows (: \" < > | ? * \\), \
                     ends with a dot or a space, or is a reserved name (CON, NUL, ...). Rename it and try again."
                ));
            }
            if !lower.insert(name.to_lowercase()) {
                return err(format!(
                    "\"{name}\" differs from another item in the same folder only by upper/lower case. \
                     Rename one of them and try again."
                ));
            }
        }
        for (name, path, m) in entries {
            if is_link(&m) {
                c.skipped += 1;
                continue;
            }
            let rel_path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            let pb = rel_path.as_bytes();
            if pb.len() > MAX_PATH_BYTES {
                return err("A path inside the folder is too long");
            }
            c.count += 1;
            if c.count > MAX_ENTRIES {
                return err("Too many items in the folder");
            }
            if m.is_dir() {
                c.out.push(K_DIR);
                c.out.extend_from_slice(&(pb.len() as u16).to_le_bytes());
                c.out.extend_from_slice(pb);
                walk(c, &path, &rel_path, depth + 1)?;
            } else if m.is_file() {
                c.total += m.len();
                if c.total > c.max {
                    return err(format!(
                        "The folder is too large (maximum {} MiB). Compress it or split it into smaller folders.",
                        c.max / 1024 / 1024
                    ));
                }
                let data = fs::read(&path)?;
                if data.len() as u64 != m.len() {
                    return err(format!("File changed while reading: {name}"));
                }
                c.out.push(K_FILE);
                c.out.extend_from_slice(&(pb.len() as u16).to_le_bytes());
                c.out.extend_from_slice(pb);
                c.out.extend_from_slice(&(data.len() as u64).to_le_bytes());
                c.out.extend_from_slice(&data);
            } else {
                c.skipped += 1;
            }
        }
        Ok(())
    }
    let mut c = Ctx { out: MAGIC.to_vec(), skipped: 0, total: 0, count: 0, max: max_bytes };
    walk(&mut c, root, "", 0)?;
    c.out.push(K_END);
    Ok((c.out, c.skipped))
}

fn valid_part(p: &str) -> bool {
    if p.is_empty() || p == "." || p == ".." || p != p.trim() || p.ends_with('.') {
        return false;
    }
    if p.chars().any(|c| c.is_control() || "<>:\"|?*\\".contains(c)) {
        return false;
    }
    let stem = p.split('.').next().unwrap_or("");
    let s = stem.trim().to_ascii_uppercase();
    let reserved = matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT")) && matches!(s.as_bytes()[3], b'1'..=b'9'));
    !reserved && p.len() <= 255
}

pub struct Item {
    pub is_dir: bool,
    pub path: String,
    pub offset: usize,
    pub size: usize,
}

/// Validates the WHOLE archive before anything is written.
pub fn parse_folder(data: &[u8]) -> Result<Vec<Item>> {
    if !is_folder_data(data) {
        return err("Not a folder archive");
    }
    let n = data.len();
    let mut pos = MAGIC.len();
    let mut items: Vec<Item> = Vec::new();
    let mut dirs: HashSet<String> = HashSet::new();
    dirs.insert(String::new());
    let mut seen: HashSet<String> = HashSet::new();
    let damaged = || crate::error::Error::Msg("Folder archive is damaged".into());
    loop {
        if pos >= n {
            return err("Folder archive is truncated");
        }
        let kind = data[pos];
        pos += 1;
        if kind == K_END {
            break;
        }
        if (kind != K_DIR && kind != K_FILE) || pos + 2 > n {
            return Err(damaged());
        }
        let plen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if plen > MAX_PATH_BYTES || pos + plen > n {
            return Err(damaged());
        }
        let path = std::str::from_utf8(&data[pos..pos + plen]).map_err(|_| damaged())?.to_string();
        pos += plen;
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() > MAX_DEPTH || !parts.iter().all(|p| valid_part(p)) {
            return err(format!("Unsafe path inside the folder: {path:?}"));
        }
        let parent = parts[..parts.len() - 1].join("/").to_lowercase();
        let key = path.to_lowercase();
        if !dirs.contains(&parent) || !seen.insert(key.clone()) {
            return err("Folder archive is inconsistent");
        }
        if items.len() >= MAX_ENTRIES {
            return err("Too many items in the folder");
        }
        if kind == K_DIR {
            dirs.insert(key);
            items.push(Item { is_dir: true, path, offset: 0, size: 0 });
        } else {
            if pos + 8 > n {
                return Err(damaged());
            }
            let size = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap());
            pos += 8;
            if size > (n - pos) as u64 {
                return err("Folder archive is truncated");
            }
            items.push(Item { is_dir: false, path, offset: pos, size: size as usize });
            pos += size as usize;
        }
    }
    if pos != n {
        return err("Unexpected data after the folder archive");
    }
    Ok(items)
}

/// (files, folders, total bytes)
pub fn describe_folder(data: &[u8]) -> Result<(usize, usize, u64)> {
    let items = parse_folder(data)?;
    let files = items.iter().filter(|i| !i.is_dir).count();
    let bytes = items.iter().filter(|i| !i.is_dir).map(|i| i.size as u64).sum();
    Ok((files, items.len() - files, bytes))
}

/// Rebuilds the folder inside `dest_dir`; returns its final path.
pub fn restore_folder(data: &[u8], dest_dir: &Path, name: &str) -> Result<PathBuf> {
    let items = parse_folder(data)?; // everything is verified before writing
    let name = sanitize_name(name);
    let stage = dest_dir.join(format!(".vv_restore_{}", crate::util::tag()));
    fs::create_dir(&stage)?;
    let res = (|| -> Result<PathBuf> {
        for it in &items {
            let target = it.path.split('/').fold(stage.clone(), |p, part| p.join(part));
            if it.is_dir {
                fs::create_dir_all(&target)?;
            } else {
                fs::write(&target, &data[it.offset..it.offset + it.size])?;
            }
        }
        let final_path = unique_path(dest_dir, &name)?;
        fs::rename(&stage, &final_path)?;
        Ok(final_path)
    })();
    if res.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    res
}

/// Writes an opened file or rebuilds an opened folder inside `dest_dir`.
pub fn write_item(is_folder: bool, name: &str, data: &[u8], dest_dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dest_dir)?;
    if is_folder {
        let n = if name.is_empty() { "extracted_folder" } else { name };
        return restore_folder(data, dest_dir, n);
    }
    let n = if name.is_empty() { "extracted_file" } else { name };
    let target = unique_path(dest_dir, &sanitize_name(n))?;
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&target)?;
    std::io::Write::write_all(&mut f, data)?;
    Ok(target)
}

