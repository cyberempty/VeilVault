//! Steganography: hide a file or a folder inside a picture.
//!
//! Pixel (LSB): a 96-bit header at the start of the picture ("VVLS", payload length u32,
//! start offset u32, little-endian, bits MSB-first) says where the data begins; the data
//! bits are then spread with a fixed step over the whole picture. Only the R, G, B
//! channels are used (alpha is untouched).
//! Appended: image bytes + payload + length (u64) + the 8-byte marker "VVTAIL\0\1".
//!
//! Payload: "VVP1" + 0 + kind + name + size + data + CRC-32, or "VVP1" + 1 + a .veilvault
//! container (name and type are then encrypted too).
//! Images and payloads of the first (Python) VeilVault and of the old StegoTool can still be
//! extracted, except the very old StegoTool "Fernet" encryption.

use crate::error::{err, Error, Result};
use crate::vault::{self, Kind, SealOpts};
use crate::{folder, util};
use image::imageops::{resize, FilterType};
use image::{ExtendedColorType, ImageEncoder};
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const PAYLOAD_MAGIC: &[u8; 4] = b"VVP1";
const LSB_MAGIC: &[u8; 4] = b"VVLS";
const TAIL_MAGIC: &[u8; 8] = b"VVTAIL\x00\x01";
const HEADER_BITS: usize = 96;
// older formats
const OLD_LSB: &[u8] = b"STEGO\x00";
const OLD_APP: &[u8] = b"\x00HIDDEN_FILE_START\x00";
const OLD_ENC: &[u8] = b"ENCRYPTED_AES256_GCM_";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Pixel,
    Tail,
    LegacyPixel,
    LegacyTail,
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Method::Pixel => "Pixel (LSB)",
            Method::Tail => "Appended to file",
            Method::LegacyPixel => "Pixel (old StegoTool)",
            Method::LegacyTail => "Appended (old StegoTool)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SizeMode {
    Original,
    MaxSide(u32),
    Smallest,
}

// ============================================================== payload
pub fn pack_payload(name: &str, kind: Kind, data: &[u8], password: Option<&str>, keyfile: Option<&[u8]>, fortress: bool) -> Result<Vec<u8>> {
    if let Some(pw) = password {
        let o = SealOpts { fortress, repair: false, shrink: true, note: String::new(), ghost: false };
        let mut p = PAYLOAD_MAGIC.to_vec();
        p.push(1);
        p.extend_from_slice(&vault::seal(data, name, kind, pw, keyfile, &o)?);
        return Ok(p);
    }
    let mut nb = name.as_bytes();
    if nb.len() > 255 {
        let mut e = 255;
        while !name.is_char_boundary(e) {
            e -= 1;
        }
        nb = &name.as_bytes()[..e];
    }
    let mut p = PAYLOAD_MAGIC.to_vec();
    p.push(0);
    p.push(if kind == Kind::File { 1 } else { 2 });
    p.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    p.extend_from_slice(nb);
    p.extend_from_slice(&(data.len() as u64).to_le_bytes());
    p.extend_from_slice(data);
    let crc = crc32fast::hash(&p);
    p.extend_from_slice(&crc.to_le_bytes());
    Ok(p)
}

pub struct Unpacked {
    pub kind: Kind,
    pub name: String,
    pub data: Vec<u8>,
    pub sealed: bool,
}

pub fn unpack_payload(p: &[u8], password: Option<&str>, keyfile: Option<&[u8]>) -> Result<Unpacked> {
    if !p.starts_with(PAYLOAD_MAGIC) {
        return unpack_legacy(p, password, keyfile);
    }
    if p.len() < 6 {
        return err("Hidden data is damaged");
    }
    match p[4] {
        1 => {
            let pw = password.ok_or(Error::PasswordRequired)?;
            let o = vault::open_bytes(&p[5..], pw, keyfile, false)?;
            Ok(Unpacked { kind: o.kind, name: o.name, data: o.data, sealed: true })
        }
        0 => {
            if p.len() < 20 {
                return err("Hidden data is damaged");
            }
            let (body, crc) = p.split_at(p.len() - 4);
            if crc32fast::hash(body) != u32::from_le_bytes(crc.try_into().unwrap()) {
                return err("Hidden data is damaged (checksum failed)");
            }
            let kind = match body[5] {
                1 => Kind::File,
                2 => Kind::Folder,
                _ => return err("Hidden data is damaged"),
            };
            let nl = u16::from_le_bytes([body[6], body[7]]) as usize;
            if 16 + nl > body.len() {
                return err("Hidden data is damaged");
            }
            let name = String::from_utf8(body[8..8 + nl].to_vec()).map_err(|_| Error::Msg("Hidden data is damaged".into()))?;
            let dl = u64::from_le_bytes(body[8 + nl..16 + nl].try_into().unwrap());
            let data = body[16 + nl..].to_vec();
            if dl != data.len() as u64 {
                return err("Hidden data is damaged");
            }
            Ok(Unpacked { kind, name, data, sealed: false })
        }
        _ => err("Unknown hidden data format"),
    }
}

fn unpack_legacy(p: &[u8], password: Option<&str>, keyfile: Option<&[u8]>) -> Result<Unpacked> {
    if p.starts_with(OLD_ENC) {
        return err("This image was made by the very old StegoTool with its own encryption, which this version no longer supports");
    }
    if p.len() < 2 {
        return err("Unrecognized hidden data");
    }
    let n = u16::from_be_bytes([p[0], p[1]]) as usize;
    if 2 + n > p.len() {
        return err("Unrecognized hidden data");
    }
    let name = String::from_utf8(p[2..2 + n].to_vec()).map_err(|_| Error::Msg("Unrecognized hidden data".into()))?;
    let data = &p[2 + n..];
    if name.to_lowercase().ends_with(".coffer") && vault::is_vault_data(data) {
        let pw = password.ok_or(Error::PasswordRequired)?;
        let o = vault::open_bytes(data, pw, keyfile, false)?;
        let nm = if o.name.is_empty() { name[..name.len() - 7].to_string() } else { o.name };
        return Ok(Unpacked { kind: o.kind, name: nm, data: o.data, sealed: true });
    }
    Ok(Unpacked { kind: Kind::File, name, data: data.to_vec(), sealed: false })
}

#[derive(Clone, Debug)]
pub struct Inspection {
    pub method: Method,
    pub size: u64,
    pub sealed: bool,
    pub damaged: bool,
    pub legacy: bool,
    pub kind: Option<Kind>,
    pub name: String,
    pub files: usize,
    pub folders: usize,
}

fn inspect_payload(method: Method, p: &[u8]) -> Inspection {
    let mut i = Inspection { method, size: p.len() as u64, sealed: false, damaged: false, legacy: !p.starts_with(PAYLOAD_MAGIC), kind: None, name: String::new(), files: 0, folders: 0 };
    if p.starts_with(PAYLOAD_MAGIC) && p.len() > 5 && p[4] == 1 {
        i.sealed = true;
        return i;
    }
    match unpack_payload(p, None, None) {
        Ok(u) => {
            i.kind = Some(u.kind);
            i.name = u.name;
            i.size = u.data.len() as u64;
            if u.kind == Kind::Folder {
                if let Ok((f, d, _)) = folder::describe_folder(&u.data) {
                    i.files = f;
                    i.folders = d;
                }
            }
        }
        Err(Error::PasswordRequired) => i.sealed = true,
        Err(_) => i.damaged = true,
    }
    i
}

// ============================================================== pixels
struct Pixels {
    raw: Vec<u8>,
    w: u32,
    h: u32,
    alpha: bool,
}

fn decode_image(bytes: &[u8]) -> Result<Pixels> {
    let img = image::load_from_memory(bytes).map_err(|_| Error::Msg("This file is not a valid image".into()))?;
    let alpha = img.color().has_alpha();
    let (w, h) = (img.width(), img.height());
    let raw = if alpha { img.to_rgba8().into_raw() } else { img.to_rgb8().into_raw() };
    Ok(Pixels { raw, w, h, alpha })
}

fn n_slots(raw_len: usize, alpha: bool) -> usize {
    if alpha { raw_len / 4 * 3 } else { raw_len }
}

fn slot_index(s: usize, alpha: bool) -> usize {
    if alpha { (s / 3) * 4 + s % 3 } else { s }
}

fn write_bits(raw: &mut [u8], alpha: bool, offset: usize, step: usize, data: &[u8]) {
    for (bi, byte) in data.iter().enumerate() {
        for k in 0..8 {
            let bit = (byte >> (7 - k)) & 1;
            let idx = slot_index(offset + (bi * 8 + k) * step, alpha);
            raw[idx] = (raw[idx] & 0xFE) | bit;
        }
    }
}

fn read_bits(raw: &[u8], alpha: bool, offset: usize, step: usize, nbytes: usize) -> Vec<u8> {
    let mut out = vec![0u8; nbytes];
    for (bi, o) in out.iter_mut().enumerate() {
        let mut v = 0u8;
        for k in 0..8 {
            v = (v << 1) | (raw[slot_index(offset + (bi * 8 + k) * step, alpha)] & 1);
        }
        *o = v;
    }
    out
}

/// Largest payload (bytes) a width x height picture can hold.
pub fn lsb_capacity(w: u32, h: u32) -> u64 {
    (w as u64 * h as u64 * 3).saturating_sub(HEADER_BITS as u64) / 8
}

/// Picture size used by the pixel method: never smaller than the payload needs,
/// never larger than the original.
pub fn plan_size(w: u32, h: u32, payload: u64, mode: SizeMode) -> (u32, u32) {
    if mode == SizeMode::Original {
        return (w, h);
    }
    let need_px = ((payload * 8 + HEADER_BITS as u64) as f64 / 3.0).ceil();
    let min_scale = (need_px * 1.05 / (w as f64 * h as f64)).sqrt();
    let mut scale = match mode {
        SizeMode::Smallest => min_scale * 1.1,
        SizeMode::MaxSide(m) => (m as f64 / w.max(h) as f64).min(1.0),
        SizeMode::Original => 1.0,
    };
    scale = scale.max(min_scale).min(1.0);
    (((w as f64 * scale).round() as u32).max(8), ((h as f64 * scale).round() as u32).max(8))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutFormat {
    Png,
    Bmp,
}

fn encode_image(raw: Vec<u8>, w: u32, h: u32, alpha: bool, fmt: OutFormat) -> Result<Vec<u8>> {
    let color = if alpha { ExtendedColorType::Rgba8 } else { ExtendedColorType::Rgb8 };
    let mut out = Vec::new();
    match fmt {
        OutFormat::Png => {
            use image::codecs::png::{CompressionType, FilterType as PF, PngEncoder};
            PngEncoder::new_with_quality(&mut out, CompressionType::Best, PF::Adaptive)
                .write_image(&raw, w, h, color)
                .map_err(|e| Error::Msg(format!("Could not write the image: {e}")))?;
        }
        OutFormat::Bmp => {
            image::codecs::bmp::BmpEncoder::new(&mut Cursor::new(&mut out))
                .write_image(&raw, w, h, color)
                .map_err(|e| Error::Msg(format!("Could not write the image: {e}")))?;
        }
    }
    Ok(out)
}

pub fn embed_pixels(image_bytes: &[u8], payload: &[u8], mode: SizeMode, fmt: OutFormat) -> Result<(Vec<u8>, (u32, u32))> {
    let mut px = decode_image(image_bytes)?;
    let (nw, nh) = plan_size(px.w, px.h, payload.len() as u64, mode);
    if (nw, nh) != (px.w, px.h) {
        px.raw = if px.alpha {
            let b = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(px.w, px.h, px.raw).unwrap();
            resize(&b, nw, nh, FilterType::Lanczos3).into_raw()
        } else {
            let b = image::ImageBuffer::<image::Rgb<u8>, _>::from_raw(px.w, px.h, px.raw).unwrap();
            resize(&b, nw, nh, FilterType::Lanczos3).into_raw()
        };
        px.w = nw;
        px.h = nh;
    }
    let slots = n_slots(px.raw.len(), px.alpha);
    let need = payload.len() * 8;
    let m = slots.saturating_sub(HEADER_BITS);
    if need == 0 || need > m {
        return Err(Error::ImageTooSmall(format!(
            "The image is too small for this content: it holds about {} bytes at most ({} needed). \
             Choose a larger image or the 'Appended' method.",
            m / 8,
            payload.len()
        )));
    }
    let step = m / need;
    let start = util::random_below((m - ((need - 1) * step + 1) + 1) as u64) as usize;
    let mut head = LSB_MAGIC.to_vec();
    head.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    head.extend_from_slice(&(start as u32).to_le_bytes());
    write_bits(&mut px.raw, px.alpha, 0, 1, &head);
    write_bits(&mut px.raw, px.alpha, HEADER_BITS + start, step, payload);
    let dims = (px.w, px.h);
    Ok((encode_image(px.raw, px.w, px.h, px.alpha, fmt)?, dims))
}

fn extract_pixels(px: &Pixels) -> Option<Vec<u8>> {
    let slots = n_slots(px.raw.len(), px.alpha);
    if slots <= HEADER_BITS {
        return None;
    }
    let head = read_bits(&px.raw, px.alpha, 0, 1, 12);
    if &head[..4] != LSB_MAGIC {
        return None;
    }
    let plen = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    let start = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    let m = slots - HEADER_BITS;
    let need = plen.checked_mul(8)?;
    if need == 0 || need > m {
        return None;
    }
    let step = m / need;
    if start + (need - 1) * step >= m {
        return None;
    }
    Some(read_bits(&px.raw, px.alpha, HEADER_BITS + start, step, plen))
}

/// Old sequential format ("STEGO\0" + length, big-endian) of the first versions.
fn extract_old_pixels(bytes: &[u8]) -> Option<Vec<u8>> {
    let raw = image::load_from_memory(bytes).ok()?.to_rgb8().into_raw();
    let hl = OLD_LSB.len() + 4;
    if raw.len() < hl * 8 {
        return None;
    }
    let head = read_bits(&raw, false, 0, 1, hl);
    if &head[..OLD_LSB.len()] != OLD_LSB {
        return None;
    }
    let n = u32::from_be_bytes(head[OLD_LSB.len()..].try_into().unwrap()) as usize;
    if (hl + n) * 8 > raw.len() {
        return None;
    }
    Some(read_bits(&raw, false, 0, 1, hl + n)[hl..].to_vec())
}

// ============================================================== appended
fn tail_payload(d: &[u8]) -> Option<&[u8]> {
    let n = d.len();
    if n < 16 || &d[n - 8..] != TAIL_MAGIC {
        return None;
    }
    let plen = u64::from_le_bytes(d[n - 16..n - 8].try_into().unwrap());
    if plen > (n - 16) as u64 {
        return None;
    }
    Some(&d[n - 16 - plen as usize..n - 16])
}

pub fn append_tail(image_bytes: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    let ok = image::ImageReader::new(Cursor::new(image_bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok()).is_some();
    if !ok {
        return err("This file is not a valid image");
    }
    if tail_payload(image_bytes).is_some() {
        return err("This image already contains hidden content: use another image.");
    }
    let mut out = Vec::with_capacity(image_bytes.len() + payload.len() + 16);
    out.extend_from_slice(image_bytes);
    out.extend_from_slice(payload);
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(TAIL_MAGIC);
    Ok(out)
}

fn extract_old_tail(d: &[u8]) -> Option<Vec<u8>> {
    let s = d.windows(OLD_APP.len()).position(|w| w == OLD_APP)?;
    let i = s + OLD_APP.len();
    if i + 4 > d.len() {
        return None;
    }
    let n = u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
    let i = i + 4;
    (i + n <= d.len()).then(|| d[i..i + n].to_vec())
}

// ============================================================== detection
pub fn find_payload(d: &[u8]) -> Option<(Method, Vec<u8>)> {
    if let Some(p) = tail_payload(d) {
        return Some((Method::Tail, p.to_vec()));
    }
    if let Ok(px) = decode_image(d) {
        if let Some(p) = extract_pixels(&px) {
            return Some((Method::Pixel, p));
        }
    }
    if let Some(p) = extract_old_tail(d) {
        return Some((Method::LegacyTail, p));
    }
    extract_old_pixels(d).map(|p| (Method::LegacyPixel, p))
}

// ============================================================== high level
fn read_limited(p: &Path, what: &str) -> Result<Vec<u8>> {
    if std::fs::metadata(p)?.len() > crate::MAX_BYTES {
        return err(format!("{what} is too large (maximum {} MiB)", crate::MAX_BYTES / 1024 / 1024));
    }
    Ok(std::fs::read(p)?)
}

/// (name, kind, data, skipped links)
pub fn load_secret(p: &Path) -> Result<(String, Kind, Vec<u8>, u32)> {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("data").to_string();
    if p.is_dir() {
        let (d, sk) = folder::pack_folder(p, crate::MAX_BYTES)?;
        Ok((name, Kind::Folder, d, sk))
    } else {
        Ok((name, Kind::File, read_limited(p, "The file to hide")?, 0))
    }
}

pub fn estimate_secret_size(p: &Path) -> Result<u64> {
    if p.is_dir() { Ok(folder::folder_size(p)? + 4096) } else { Ok(std::fs::metadata(p)?.len()) }
}

pub fn estimate_payload_size(secret: u64, name_len: usize, protected: bool) -> u64 {
    if protected { 5 + 125 + 3 + name_len as u64 + secret } else { 5 + 1 + 2 + name_len as u64 + 8 + secret + 4 }
}

pub struct HideOpts<'a> {
    pub method: Method,
    pub password: Option<&'a str>,
    pub keyfile: Option<&'a [u8]>,
    pub fortress: bool,
    pub size: SizeMode,
}

pub struct HideResult {
    pub path: PathBuf,
    pub size: u64,
    pub skipped: u32,
    pub dims: Option<(u32, u32)>,
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

pub fn hide(secret: &Path, image: &Path, out: &Path, o: &HideOpts) -> Result<HideResult> {
    if same_file(image, out) || same_file(secret, out) {
        return err("Choose a name different from the source files");
    }
    let (name, kind, data, skipped) = load_secret(secret)?;
    let payload = pack_payload(&name, kind, &data, o.password, o.keyfile, o.fortress)?;
    drop(data);
    let img = read_limited(image, "The image")?;
    let (bytes, final_path, dims) = if o.method == Method::Pixel {
        let e = ext_of(out);
        let fmt = if e == "bmp" { OutFormat::Bmp } else { OutFormat::Png };
        let fin = if e == "png" || e == "bmp" { out.to_path_buf() } else { out.with_extension("png") };
        let (b, d) = embed_pixels(&img, &payload, o.size, fmt)?;
        (b, fin, Some(d))
    } else {
        let want = ext_of(image);
        let fin = if ext_of(out) == want { out.to_path_buf() } else { out.with_extension(&want) };
        (append_tail(&img, &payload)?, fin, None)
    };
    util::write_atomic(&final_path, &bytes)?;
    Ok(HideResult { path: final_path, size: bytes.len() as u64, skipped, dims })
}

pub struct Extracted {
    pub kind: Kind,
    pub name: String,
    pub data: Vec<u8>,
    pub method: Method,
    pub sealed: bool,
}

pub fn extract(image: &Path, password: Option<&str>, keyfile: Option<&[u8]>) -> Result<Extracted> {
    let (method, payload) = find_payload(&read_limited(image, "The image")?).ok_or(Error::NoHiddenData)?;
    let u = unpack_payload(&payload, password, keyfile)?;
    Ok(Extracted { kind: u.kind, name: u.name, data: u.data, method, sealed: u.sealed })
}

pub fn inspect(image: &Path) -> Result<Option<Inspection>> {
    Ok(find_payload(&read_limited(image, "The image")?).map(|(m, p)| inspect_payload(m, &p)))
}
