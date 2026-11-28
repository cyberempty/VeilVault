//! .veilvault container: ChaCha20-Poly1305 + Argon2id, optional zlib and Reed-Solomon.
//!
//! header : magic(6) | version u16 | content size u64 | salt(32) | nonce(12) | note len u16 | note |
//!          timestamp u64 | flags u8 | checksum(8) = SHA-256(everything before it)[..8]
//! body   : ChaCha20-Poly1305 of  [kind u8][name len u16][name] + content  (zlib-compressed when
//!          flag 8 is set); the header (up to the flags) is the associated data.
//!          With the Reed-Solomon flag the body is stored as frames: u16 length + RS(255,223) block.
//! flags  : 1 fortress, 2 repair, 4 ghost (marker only), 8 compressed, 16 key file used
//! Files of previous releases (magic "Coffer", versions 2 and 3) can still be opened.

use crate::error::{err, Error, Result};
use crate::{folder, rs, util};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{AeadInOut, ChaCha20Poly1305, KeyInit};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression, Decompress, FlushDecompress, Status};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

pub const MAGIC: &[u8; 6] = b"VVault";
pub const LEGACY_MAGIC: &[u8; 6] = b"Coffer";
const VERSION: u16 = 3;
const ARGON_T: u32 = 3;
const ARGON_M_KIB: u32 = 64 * 1024;
const ARGON_P: u32 = 4;
const TAG: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    File,
    Folder,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub version: u16,
    pub size_original: u64,
    pub note: String,
    pub timestamp: u64,
    pub valid: bool,
    pub fortress: bool,
    pub repair: bool,
    pub ghost: bool,
    pub shrink: bool,
    pub keyfile: bool,
}

pub struct Opened {
    pub kind: Kind,
    /// Original name ("" for very old files that did not store it).
    pub name: String,
    pub data: Vec<u8>,
    /// True when the integrity check failed and the data was recovered anyway.
    pub forced: bool,
    pub info: Info,
}

#[derive(Clone)]
pub struct SealOpts {
    pub fortress: bool,
    pub repair: bool,
    pub note: String,
    pub ghost: bool,
    pub shrink: bool,
}

impl Default for SealOpts {
    fn default() -> Self {
        SealOpts { fortress: false, repair: true, note: String::new(), ghost: false, shrink: true }
    }
}

pub fn is_vault_data(d: &[u8]) -> bool {
    d.len() >= 6 && (&d[..6] == MAGIC || &d[..6] == LEGACY_MAGIC)
}

struct Header {
    info: Info,
    salt: [u8; 32],
    nonce: [u8; 12],
    core: Vec<u8>,
    body: usize,
}

fn bad_file() -> Error {
    Error::Msg("Invalid or truncated VeilVault file".into())
}

fn parse_header(d: &[u8]) -> Result<Header> {
    if !is_vault_data(d) {
        return err("This is not a VeilVault file");
    }
    let mut pos = 6usize;
    let take = |pos: &mut usize, n: usize| -> Result<&[u8]> {
        if *pos + n > d.len() {
            return Err(bad_file());
        }
        let s = &d[*pos..*pos + n];
        *pos += n;
        Ok(s)
    };
    let version = u16::from_le_bytes(take(&mut pos, 2)?.try_into().unwrap());
    if version != 2 && version != 3 {
        return err(format!("Unsupported version: {version}"));
    }
    let size_original = u64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap());
    let salt: [u8; 32] = take(&mut pos, 32)?.try_into().unwrap();
    let nonce: [u8; 12] = take(&mut pos, 12)?.try_into().unwrap();
    let nlen = u16::from_le_bytes(take(&mut pos, 2)?.try_into().unwrap()) as usize;
    let note = String::from_utf8(take(&mut pos, nlen)?.to_vec()).map_err(|_| bad_file())?;
    let timestamp = u64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap());
    let flags = take(&mut pos, 1)?[0];
    let core_end = pos;
    let stored = take(&mut pos, 8)?;
    let valid = Sha256::digest(&d[..core_end])[..8] == *stored;
    let info = Info {
        version,
        size_original,
        note,
        timestamp,
        valid,
        fortress: flags & 1 != 0,
        repair: flags & 2 != 0,
        ghost: flags & 4 != 0,
        shrink: flags & 8 != 0,
        keyfile: flags & 16 != 0,
    };
    Ok(Header { info, salt, nonce, core: d[..core_end].to_vec(), body: pos })
}

/// Header check only (no password needed).
pub fn read_info(blob: &[u8]) -> Result<Info> {
    Ok(parse_header(blob)?.info)
}

fn derive_key(password: &str, keyfile: Option<&[u8]>, salt: &[u8; 32], fortress: bool) -> Result<[u8; 32]> {
    let secret: Vec<u8> = match keyfile {
        Some(k) => {
            let mut h = Sha256::new();
            h.update(password.as_bytes());
            h.update(k);
            h.finalize().to_vec()
        }
        None => password.as_bytes().to_vec(),
    };
    let k = if fortress { 2 } else { 1 };
    let params = Params::new(ARGON_M_KIB * k, ARGON_T * k, ARGON_P, Some(32)).map_err(|e| Error::Msg(e.to_string()))?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(&secret, salt, &mut key)
        .map_err(|e| Error::Msg(e.to_string()))?;
    Ok(key)
}

fn zlib(data: &[u8], level: u32) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::new(level));
    e.write_all(data).expect("memory write");
    e.finish().expect("memory write")
}

fn worth_compressing(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(1 << 20)];
    !sample.is_empty() && (zlib(sample, 1).len() as f64) < 0.95 * sample.len() as f64
}

/// Decompress as much as possible of a damaged zlib stream.
fn salvage_decompress(data: &[u8]) -> Vec<u8> {
    let mut d = Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    for chunk in data.chunks(1024) {
        let mut input = chunk;
        while !input.is_empty() {
            out.reserve(64 * 1024);
            let (bi, bo) = (d.total_in(), d.total_out());
            match d.decompress_vec(input, &mut out, FlushDecompress::None) {
                Ok(st) => {
                    let used = (d.total_in() - bi) as usize;
                    input = &input[used..];
                    if st == Status::StreamEnd {
                        return out;
                    }
                    if used == 0 && d.total_out() == bo {
                        break;
                    }
                }
                Err(_) => return out,
            }
        }
    }
    out
}

fn clip_name(name: &str) -> &str {
    let mut end = name.len().min(255);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Encrypts `data` (a file's bytes or a folder archive) into a container.
pub fn seal(data: &[u8], name: &str, kind: Kind, password: &str, keyfile: Option<&[u8]>, o: &SealOpts) -> Result<Vec<u8>> {
    let name_b = clip_name(name).as_bytes();
    let mut plain = Vec::with_capacity(data.len() + name_b.len() + 3);
    plain.push(if kind == Kind::File { 1 } else { 2 });
    plain.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
    plain.extend_from_slice(name_b);
    plain.extend_from_slice(data);
    let use_shrink = o.shrink && worth_compressing(&plain);
    if use_shrink {
        plain = zlib(&plain, 6);
    }

    let salt = util::random_bytes::<32>();
    let nonce = util::random_bytes::<12>();
    let key = derive_key(password, keyfile, &salt, o.fortress)?;

    let note_b = {
        let mut end = o.note.len().min(65535);
        while !o.note.is_char_boundary(end) {
            end -= 1;
        }
        o.note[..end].as_bytes()
    };
    let flags = (o.fortress as u8) | ((o.repair as u8) << 1) | ((o.ghost as u8) << 2) | ((use_shrink as u8) << 3) | ((keyfile.is_some() as u8) << 4);
    let mut header = Vec::new();
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&VERSION.to_le_bytes());
    header.extend_from_slice(&(data.len() as u64).to_le_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);
    header.extend_from_slice(&(note_b.len() as u16).to_le_bytes());
    header.extend_from_slice(note_b);
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    header.extend_from_slice(&ts.to_le_bytes());
    header.push(flags);
    let aad = header.clone();
    header.extend_from_slice(&Sha256::digest(&header)[..8]);

    let cipher = ChaCha20Poly1305::new_from_slice(&key).map_err(|_| Error::Msg("cipher setup failed".into()))?;
    let mut ct = plain;
    cipher.encrypt_in_place(&nonce.into(), &aad, &mut ct).map_err(|_| Error::Msg("encryption failed".into()))?;

    let mut out = header;
    if o.repair {
        for chunk in ct.chunks(rs::CHUNK) {
            let enc = rs::encode(chunk);
            out.extend_from_slice(&(enc.len() as u16).to_le_bytes());
            out.extend_from_slice(&enc);
        }
    } else {
        out.extend_from_slice(&ct);
    }
    Ok(out)
}

/// Raw ChaCha20 keystream (counter 1, like the AEAD data) without the tag check.
fn raw_chacha(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    use chacha20::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
    let mut c = chacha20::ChaCha20::new(&(*key).into(), &(*nonce).into());
    c.seek(64u64);
    c.apply_keystream(data);
}

pub fn open_bytes(blob: &[u8], password: &str, keyfile: Option<&[u8]>, force: bool) -> Result<Opened> {
    let h = parse_header(blob)?;
    if !h.info.valid && !force {
        return err("Corrupt header (try Force decrypt)");
    }
    if h.info.keyfile && keyfile.is_none() && !force {
        return Err(Error::KeyFileRequired);
    }
    let key = derive_key(password, keyfile, &h.salt, h.info.fortress)?;
    let body = &blob[h.body..];

    let mut ct: Vec<u8> = Vec::with_capacity(body.len());
    if h.info.repair {
        let mut i = 0usize;
        while i + 2 <= body.len() {
            let n = u16::from_le_bytes([body[i], body[i + 1]]) as usize;
            let end = (i + 2 + n).min(body.len());
            let chunk = &body[i + 2..end];
            i += 2 + n;
            match rs::decode(chunk) {
                Some(m) => ct.extend_from_slice(&m),
                None if force => ct.extend_from_slice(&chunk[..chunk.len().saturating_sub(rs::NSYM)]),
                None => return err("Data damaged beyond repair (try Force decrypt)"),
            }
        }
    } else {
        ct.extend_from_slice(body);
    }

    let cipher = ChaCha20Poly1305::new_from_slice(&key).map_err(|_| Error::Msg("cipher setup failed".into()))?;
    let aad: &[u8] = if h.info.version >= 3 { &h.core } else { &[] };
    let mut plain = ct.clone();
    let mut forced = false;
    if cipher.decrypt_in_place(&h.nonce.into(), aad, &mut plain).is_err() {
        if !force {
            return Err(Error::WrongKey);
        }
        let n = ct.len().saturating_sub(TAG);
        plain = ct[..n].to_vec();
        raw_chacha(&key, &h.nonce, &mut plain);
        forced = true;
    }

    if h.info.shrink {
        plain = if forced {
            salvage_decompress(&plain)
        } else {
            let mut out = Vec::new();
            ZlibDecoder::new(&plain[..]).read_to_end(&mut out).map_err(|_| Error::Msg("Damaged content".into()))?;
            out
        };
    }

    let (mut kind, mut name, mut data) = (Kind::File, String::new(), plain);
    if h.info.version >= 3 {
        let parsed = (|| -> Option<(Kind, String, usize)> {
            if data.len() < 3 {
                return None;
            }
            let k = match data[0] {
                1 => Kind::File,
                2 => Kind::Folder,
                _ => return None,
            };
            let nl = u16::from_le_bytes([data[1], data[2]]) as usize;
            if 3 + nl > data.len() {
                return None;
            }
            Some((k, String::from_utf8(data[3..3 + nl].to_vec()).ok()?, 3 + nl))
        })();
        match parsed {
            Some((k, n, start)) => {
                kind = k;
                name = n;
                data.drain(..start);
            }
            None if forced => name = "recovered_data.bin".into(),
            None => return err("Damaged content"),
        }
    }
    Ok(Opened { kind, name, data, forced, info: h.info })
}

pub struct EncryptReport {
    pub kind: Kind,
    pub size_original: u64,
    pub size_encrypted: u64,
    pub skipped: u32,
}

/// Encrypts a file or a whole folder into `out`.
pub fn encrypt_path(src: &Path, out: &Path, password: &str, keyfile: Option<&[u8]>, o: &SealOpts) -> Result<EncryptReport> {
    let name = src.file_name().and_then(|n| n.to_str()).unwrap_or("data");
    let (data, kind, skipped) = if src.is_dir() {
        if let (Ok(s), Some(p)) = (src.canonicalize(), out.parent().and_then(|p| p.canonicalize().ok())) {
            if p.starts_with(&s) {
                return err("Save the encrypted file OUTSIDE the folder you are encrypting");
            }
        }
        let (d, sk) = folder::pack_folder(src, crate::MAX_BYTES)?;
        (d, Kind::Folder, sk)
    } else {
        if std::fs::metadata(src)?.len() > crate::MAX_BYTES {
            return err(format!("The file is too large (maximum {} MiB)", crate::MAX_BYTES / 1024 / 1024));
        }
        (std::fs::read(src)?, Kind::File, 0)
    };
    let blob = seal(&data, name, kind, password, keyfile, o)?;
    util::write_atomic(out, &blob)?;
    Ok(EncryptReport { kind, size_original: data.len() as u64, size_encrypted: blob.len() as u64, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Vec<u8> {
        let mut v: Vec<u8> = (0..5000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        v.extend(std::iter::repeat(b"hello ".iter().copied()).take(2000).flatten());
        v
    }

    fn quick() -> SealOpts {
        SealOpts { repair: false, ..Default::default() }
    }

    #[test]
    fn roundtrips() {
        let d = data();
        for o in [quick(), SealOpts { shrink: false, repair: false, ..Default::default() }, SealOpts::default(),
                  SealOpts { fortress: true, note: "n".into(), ..Default::default() }] {
            let b = seal(&d, "secret_name.txt", Kind::File, "pw", None, &o).unwrap();
            let op = open_bytes(&b, "pw", None, false).unwrap();
            assert_eq!((op.kind, op.name.as_str(), &op.data), (Kind::File, "secret_name.txt", &d));
        }
        let key = [7u8; 256];
        let b = seal(&d, "x", Kind::Folder, "pw", Some(&key), &quick()).unwrap();
        assert_eq!(open_bytes(&b, "pw", Some(&key), false).unwrap().kind, Kind::Folder);
    }

    #[test]
    fn name_is_encrypted_and_header_authenticated() {
        let d = data();
        let o = SealOpts { shrink: false, repair: false, note: "abc".into(), ..Default::default() };
        let b = seal(&d, "secret_name.txt", Kind::File, "pw", None, &o).unwrap();
        assert!(!b.windows(11).any(|w| w == b"secret_name"));
        assert_eq!(&b[..6], b"VVault");
        let mut t = b.clone();
        let i = t.windows(3).position(|w| w == b"abc").unwrap();
        t[i] ^= 1;
        assert!(open_bytes(&t, "pw", None, false).is_err());
    }

    #[test]
    fn wrong_password_and_key() {
        let key = [1u8; 256];
        let b = seal(&data(), "a", Kind::File, "pw", Some(&key), &quick()).unwrap();
        assert!(matches!(open_bytes(&b, "nope", Some(&key), false), Err(Error::WrongKey)));
        assert!(matches!(open_bytes(&b, "pw", None, false), Err(Error::KeyFileRequired)));
        assert!(matches!(open_bytes(&b, "pw", Some(&[2u8; 256]), false), Err(Error::WrongKey)));
    }

    #[test]
    fn repair_fixes_corruption() {
        let d = data();
        let o = SealOpts { shrink: false, repair: true, ..Default::default() };
        let mut b = seal(&d, "a", Kind::File, "pw", None, &o).unwrap();
        let off = parse_header(&b).unwrap().body;
        for i in [10usize, 11, 12, 300, 301, 900] {
            b[off + i] ^= 0xff;
        }
        assert_eq!(open_bytes(&b, "pw", None, false).unwrap().data, d);
    }

    #[test]
    fn force_salvages() {
        let d = data();
        let o = SealOpts { shrink: false, repair: false, ..Default::default() };
        let mut b = seal(&d, "keep.txt", Kind::File, "pw", None, &o).unwrap();
        let off = parse_header(&b).unwrap().body;
        b[off + 400] ^= 1;
        assert!(matches!(open_bytes(&b, "pw", None, false), Err(Error::WrongKey)));
        let op = open_bytes(&b, "pw", None, true).unwrap();
        assert!(op.forced && op.name == "keep.txt" && op.data.len() == d.len());
        assert!(op.data.iter().zip(&d).filter(|(a, b)| a != b).count() <= 1);
    }

    #[test]
    fn info_and_garbage() {
        let b = seal(&data(), "a", Kind::File, "pw", None, &SealOpts { note: "hi".into(), fortress: true, ..Default::default() }).unwrap();
        let i = read_info(&b).unwrap();
        assert!(i.valid && i.fortress && i.note == "hi" && i.version == 3 && i.repair);
        assert!(read_info(b"xx").is_err());
        assert!(read_info(&b[..20]).is_err());
    }
}
