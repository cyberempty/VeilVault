use std::fs;
use std::path::{Path, PathBuf};
use veilvault::error::Error;
use veilvault::stego::{self, HideOpts, Method, SizeMode};
use veilvault::vault::Kind;
use veilvault::{folder, util};

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("vvtest_{}", util::tag()));
    fs::create_dir_all(&d).unwrap();
    d
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u8 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u8
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next()).collect()
    }
}

fn png(path: &Path, w: u32, h: u32, alpha: bool) {
    let mut r = Lcg(w as u64 * 31 + h as u64);
    if alpha {
        image::save_buffer(path, &r.bytes((w * h * 4) as usize), w, h, image::ColorType::Rgba8).unwrap();
    } else {
        image::save_buffer(path, &r.bytes((w * h * 3) as usize), w, h, image::ColorType::Rgb8).unwrap();
    }
}

fn jpg(path: &Path, w: u32, h: u32) {
    let mut r = Lcg(5);
    let img = image::RgbImage::from_raw(w, h, r.bytes((w * h * 3) as usize)).unwrap();
    image::DynamicImage::ImageRgb8(img).save_with_format(path, image::ImageFormat::Jpeg).unwrap();
}

fn make_tree(root: &Path) {
    fs::create_dir_all(root.join("docs/empty")).unwrap();
    fs::write(root.join("docs/a.txt"), b"hello ".repeat(100)).unwrap();
    fs::write(root.join("docs/dati è ü.bin"), Lcg(1).bytes(3000)).unwrap();
    fs::write(root.join("top.bin"), b"").unwrap();
    fs::create_dir_all(root.join("img")).unwrap();
    fs::write(root.join("img/x.dat"), Lcg(2).bytes(500)).unwrap();
}

fn snapshot(root: &Path) -> Vec<(String, bool, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, bool, Vec<u8>)>) {
        let mut es: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        es.sort();
        for p in es {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                out.push((rel, true, vec![]));
                walk(base, &p, out);
            } else {
                out.push((rel, false, fs::read(&p).unwrap()));
            }
        }
    }
    let mut v = vec![];
    walk(root, root, &mut v);
    v
}

fn opts<'a>(m: Method, pw: Option<&'a str>, key: Option<&'a [u8]>) -> HideOpts<'a> {
    HideOpts { method: m, password: pw, keyfile: key, fortress: false, size: SizeMode::Original }
}

// ---------------------------------------------------------------- folders
#[test]
fn folder_roundtrip_and_never_overwrites() {
    let d = tmp();
    let src = d.join("src");
    make_tree(&src);
    let (data, skipped) = folder::pack_folder(&src, 1 << 30).unwrap();
    assert_eq!(skipped, 0);
    assert!(folder::is_folder_data(&data));
    let (f, dirs, _) = folder::describe_folder(&data).unwrap();
    assert_eq!((f, dirs), (4, 3));
    let dest = d.join("dest");
    fs::create_dir(&dest).unwrap();
    let out = folder::write_item(true, "src", &data, &dest).unwrap();
    assert_eq!(snapshot(&out), snapshot(&src));
    let out2 = folder::write_item(true, "src", &data, &dest).unwrap();
    assert_eq!(out2.file_name().unwrap(), "src (1)");
    assert!(fs::read_dir(&dest).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
}

#[cfg(unix)]
#[test]
fn symlinks_are_skipped() {
    let d = tmp();
    let s = d.join("s");
    fs::create_dir(&s).unwrap();
    fs::write(s.join("f"), "x").unwrap();
    std::os::unix::fs::symlink(s.join("f"), s.join("link")).unwrap();
    let (data, skipped) = folder::pack_folder(&s, 1 << 30).unwrap();
    assert_eq!(skipped, 1);
    assert_eq!(folder::describe_folder(&data).unwrap().0, 1);
}

/// Names that Linux/macOS allow but that an archive could not restore must be refused
/// when packing, never discovered when opening.
#[cfg(unix)]
#[test]
fn names_that_could_not_be_restored_are_refused_when_packing() {
    for bad in ["notes: final.txt", "what?.txt", "back\\slash", "CON", "nul.txt", "ends.", "ends "] {
        let d = tmp();
        fs::write(d.join(bad), "x").unwrap();
        let e = folder::pack_folder(&d, 1 << 30).unwrap_err().to_string();
        assert!(e.contains("cannot be stored"), "{bad:?}: {e}");
    }
    let d = tmp();
    fs::create_dir(d.join("sub")).unwrap();
    fs::write(d.join("sub").join("bad|name"), "x").unwrap();
    assert!(folder::pack_folder(&d, 1 << 30).is_err(), "nested names are checked too");

    let d = tmp();
    fs::write(d.join("Report.txt"), "1").unwrap();
    fs::write(d.join("report.TXT"), "2").unwrap();
    let e = folder::pack_folder(&d, 1 << 30).unwrap_err().to_string();
    assert!(e.contains("upper/lower case"), "{e}");

    // ordinary names, spaces inside, accents and non-latin text still work and round-trip
    let d = tmp();
    for n in ["plain.txt", "with space.txt", "caf\u{e9}.txt", "\u{65e5}\u{672c}\u{8a9e}.txt", ".hidden"] {
        fs::write(d.join(n), "ok").unwrap();
    }
    let (data, skipped) = folder::pack_folder(&d, 1 << 30).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(folder::describe_folder(&data).unwrap().0, 5);
}

#[test]
fn folder_size_limit() {
    let d = tmp();
    fs::write(d.join("f"), vec![1u8; 5000]).unwrap();
    assert!(folder::pack_folder(&d, 1000).is_err());
}

fn archive(records: &[(u8, &str, &[u8])]) -> Vec<u8> {
    let mut out = folder::MAGIC.to_vec();
    for (k, p, data) in records {
        out.push(*k);
        out.extend_from_slice(&(p.len() as u16).to_le_bytes());
        out.extend_from_slice(p.as_bytes());
        if *k == 2 {
            out.extend_from_slice(&(data.len() as u64).to_le_bytes());
            out.extend_from_slice(data);
        }
    }
    out.push(0);
    out
}

#[test]
fn hostile_archives_rejected_and_nothing_written() {
    let d = tmp();
    let mut bad: Vec<Vec<u8>> = vec![
        archive(&[(2, "../evil.txt", b"x")]),
        archive(&[(2, "/abs.txt", b"x")]),
        archive(&[(2, "C:/win.txt", b"x")]),
        archive(&[(2, "a\\b.txt", b"x")]),
        archive(&[(2, "nul.txt", b"x")]),
        archive(&[(2, "ok.txt", b"x"), (2, "OK.TXT", b"y")]),
        archive(&[(2, "nodir/file.txt", b"x")]),
        archive(&[(1, "d", b""), (2, "d/../../x", b"x")]),
    ];
    let good = archive(&[(2, "a.txt", b"x")]);
    bad.push(good[..good.len() - 3].to_vec());
    let mut trailing = good.clone();
    trailing.extend_from_slice(b"junk");
    bad.push(trailing);
    for (i, blob) in bad.iter().enumerate() {
        let dest = d.join(format!("dest{i}"));
        fs::create_dir(&dest).unwrap();
        assert!(folder::restore_folder(blob, &dest, "x").is_err(), "case {i}");
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0, "case {i} left files");
    }
    assert!(!d.join("evil.txt").exists());
}

// ---------------------------------------------------------------- steganography
#[test]
fn file_all_modes() {
    let d = tmp();
    png(&d.join("c.png"), 300, 300, false);
    jpg(&d.join("c.jpg"), 300, 300);
    let secret = d.join("secret.bin");
    let sdata = Lcg(9).bytes(3000);
    fs::write(&secret, &sdata).unwrap();
    let key = vec![5u8; 256];
    for (m, cover, out) in [(Method::Pixel, "c.png", "o.png"), (Method::Tail, "c.jpg", "o.jpg")] {
        for (pw, k) in [(None, None), (Some("pw"), None), (Some("pw"), Some(&key[..]))] {
            let r = stego::hide(&secret, &d.join(cover), &d.join(out), &opts(m, pw, k)).unwrap();
            let ex = stego::extract(&r.path, pw, k).unwrap();
            assert_eq!((ex.kind, ex.name.as_str(), &ex.data, ex.sealed, ex.method), (Kind::File, "secret.bin", &sdata, pw.is_some(), m));
        }
    }
}

#[test]
fn folder_hidden_and_restored() {
    let d = tmp();
    png(&d.join("big.png"), 900, 900, false);
    jpg(&d.join("c.jpg"), 300, 300);
    let tree = d.join("Tree");
    make_tree(&tree);
    for (m, cover, out) in [(Method::Pixel, "big.png", "f1.png"), (Method::Tail, "c.jpg", "f2.jpg")] {
        for pw in [None, Some("pw")] {
            let r = stego::hide(&tree, &d.join(cover), &d.join(out), &opts(m, pw, None)).unwrap();
            let ex = stego::extract(&r.path, pw, None).unwrap();
            assert_eq!((ex.kind, ex.name.as_str()), (Kind::Folder, "Tree"));
            let dest = d.join(format!("dest_{:?}_{}", m == Method::Pixel, pw.is_some()));
            let got = folder::write_item(true, &ex.name, &ex.data, &dest).unwrap();
            assert_eq!(snapshot(&got), snapshot(&tree));
        }
    }
}

#[test]
fn password_required_wrong_and_inspect() {
    let d = tmp();
    png(&d.join("c.png"), 300, 300, false);
    let secret = d.join("secret.bin");
    fs::write(&secret, Lcg(3).bytes(2000)).unwrap();
    let key = vec![9u8; 256];
    let r = stego::hide(&secret, &d.join("c.png"), &d.join("o.png"), &opts(Method::Pixel, Some("pw"), Some(&key))).unwrap();
    assert!(matches!(stego::extract(&r.path, None, None), Err(Error::PasswordRequired)));
    assert!(matches!(stego::extract(&r.path, Some("pw"), None), Err(Error::KeyFileRequired)));
    assert!(matches!(stego::extract(&r.path, Some("bad"), Some(&key)), Err(Error::WrongKey)));
    let i = stego::inspect(&r.path).unwrap().unwrap();
    assert!(i.sealed && i.method == Method::Pixel && i.name.is_empty());

    let tree = d.join("Tree");
    make_tree(&tree);
    jpg(&d.join("c.jpg"), 300, 300);
    let r = stego::hide(&tree, &d.join("c.jpg"), &d.join("p.jpg"), &opts(Method::Tail, None, None)).unwrap();
    let i = stego::inspect(&r.path).unwrap().unwrap();
    assert_eq!((i.kind, i.name.as_str(), i.files, i.sealed), (Some(Kind::Folder), "Tree", 4, false));
}

#[test]
fn pixel_data_is_spread_over_the_whole_image() {
    let d = tmp();
    png(&d.join("c.png"), 300, 300, false);
    let secret = d.join("s.bin");
    fs::write(&secret, Lcg(4).bytes(3000)).unwrap();
    let before = image::open(d.join("c.png")).unwrap().to_rgb8().into_raw();
    let r = stego::hide(&secret, &d.join("c.png"), &d.join("o.png"), &opts(Method::Pixel, None, None)).unwrap();
    let after = image::open(&r.path).unwrap().to_rgb8().into_raw();
    let diff: Vec<usize> = (0..before.len()).filter(|&i| before[i] != after[i]).collect();
    assert!(diff.iter().all(|&i| (before[i] as i32 - after[i] as i32).abs() == 1));
    let q = before.len() / 4;
    for k in 0..4 {
        assert!(diff.iter().any(|&i| i >= k * q && i < (k + 1) * q), "quarter {k} untouched");
    }
}

#[test]
fn rgba_alpha_untouched() {
    let d = tmp();
    png(&d.join("a.png"), 200, 200, true);
    let secret = d.join("s.bin");
    let sdata = Lcg(6).bytes(3000);
    fs::write(&secret, &sdata).unwrap();
    let before = image::open(d.join("a.png")).unwrap().to_rgba8().into_raw();
    let r = stego::hide(&secret, &d.join("a.png"), &d.join("oa.png"), &opts(Method::Pixel, None, None)).unwrap();
    let out = image::open(&r.path).unwrap();
    assert!(out.color().has_alpha());
    let after = out.to_rgba8().into_raw();
    assert!(before.iter().skip(3).step_by(4).eq(after.iter().skip(3).step_by(4)));
    assert_eq!(stego::extract(&r.path, None, None).unwrap().data, sdata);
}

#[test]
fn small_image_extensions_overwrite_and_twice() {
    let d = tmp();
    png(&d.join("c.png"), 300, 300, false);
    jpg(&d.join("c.jpg"), 300, 300);
    let big = d.join("big.bin");
    fs::write(&big, Lcg(7).bytes(60000)).unwrap();
    let r = stego::hide(&big, &d.join("c.png"), &d.join("x.png"), &opts(Method::Pixel, None, None));
    assert!(matches!(r, Err(Error::ImageTooSmall(_))));

    let s = d.join("s.bin");
    fs::write(&s, Lcg(8).bytes(3000)).unwrap();
    let r = stego::hide(&s, &d.join("c.png"), &d.join("x.jpg"), &opts(Method::Pixel, None, None)).unwrap();
    assert_eq!(r.path.extension().unwrap(), "png");
    let r = stego::hide(&s, &d.join("c.jpg"), &d.join("y.png"), &opts(Method::Tail, None, None)).unwrap();
    assert_eq!(r.path.extension().unwrap(), "jpg");
    let r = stego::hide(&s, &d.join("c.png"), &d.join("z.bmp"), &opts(Method::Pixel, None, None)).unwrap();
    assert_eq!(stego::extract(&r.path, None, None).unwrap().data, fs::read(&s).unwrap());

    assert!(stego::hide(&s, &d.join("c.png"), &d.join("c.png"), &opts(Method::Pixel, None, None)).is_err());
    let t = stego::hide(&s, &d.join("c.jpg"), &d.join("t.jpg"), &opts(Method::Tail, None, None)).unwrap();
    assert!(stego::hide(&s, &t.path, &d.join("t2.jpg"), &opts(Method::Tail, None, None)).is_err());
    assert!(matches!(stego::extract(&d.join("c.png"), None, None), Err(Error::NoHiddenData)));
    assert!(stego::inspect(&d.join("c.png")).unwrap().is_none());
}

#[test]
fn resize_modes_and_plan_size() {
    let d = tmp();
    png(&d.join("photo.png"), 1200, 800, false);
    let s = d.join("s.bin");
    let sdata = Lcg(10).bytes(20000);
    fs::write(&s, &sdata).unwrap();
    for (i, mode) in [SizeMode::Original, SizeMode::MaxSide(600), SizeMode::Smallest].into_iter().enumerate() {
        let o = HideOpts { method: Method::Pixel, password: None, keyfile: None, fortress: false, size: mode };
        let r = stego::hide(&s, &d.join("photo.png"), &d.join(format!("r{i}.png")), &o).unwrap();
        assert_eq!(stego::extract(&r.path, None, None).unwrap().data, sdata);
        if mode == SizeMode::MaxSide(600) {
            assert_eq!(r.dims.unwrap().0, 600);
        }
    }
    assert_eq!(stego::plan_size(4000, 3000, 1000, SizeMode::MaxSide(1600)), (1600, 1200));
    let (w, h) = stego::plan_size(4000, 3000, 500_000, SizeMode::Smallest);
    assert!(stego::lsb_capacity(w, h) >= 500_000 && w < 2000);
    assert_eq!(stego::plan_size(800, 600, 100, SizeMode::MaxSide(1600)), (800, 600));
}

#[test]
fn damaged_plain_payload_detected() {
    let d = tmp();
    jpg(&d.join("c.jpg"), 300, 300);
    let s = d.join("s.bin");
    fs::write(&s, Lcg(11).bytes(3000)).unwrap();
    let r = stego::hide(&s, &d.join("c.jpg"), &d.join("d.jpg"), &opts(Method::Tail, None, None)).unwrap();
    let mut b = fs::read(&r.path).unwrap();
    let n = b.len();
    b[n - 30] ^= 0xFF;
    fs::write(d.join("bad.jpg"), b).unwrap();
    assert!(stego::extract(&d.join("bad.jpg"), None, None).is_err());
}

#[test]
fn old_formats_still_extract() {
    let d = tmp();
    png(&d.join("c.png"), 300, 300, false);
    jpg(&d.join("c.jpg"), 300, 300);
    let mut payload = 5u16.to_be_bytes().to_vec();
    payload.extend_from_slice(b"a.txt");
    payload.extend_from_slice(b"OLDDATA");
    // old sequential pixel format
    let mut header = b"STEGO\x00".to_vec();
    header.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    header.extend_from_slice(&payload);
    let mut raw = image::open(d.join("c.png")).unwrap().to_rgb8().into_raw();
    for (i, bit) in header.iter().flat_map(|b| (0..8).map(move |k| (b >> (7 - k)) & 1)).enumerate() {
        raw[i] = (raw[i] & 0xFE) | bit;
    }
    image::save_buffer(d.join("old.png"), &raw, 300, 300, image::ColorType::Rgb8).unwrap();
    let ex = stego::extract(&d.join("old.png"), None, None).unwrap();
    assert_eq!((ex.name.as_str(), ex.data.as_slice(), ex.method), ("a.txt", &b"OLDDATA"[..], Method::LegacyPixel));
    // old append format
    let mut blob = fs::read(d.join("c.jpg")).unwrap();
    blob.extend_from_slice(b"\x00HIDDEN_FILE_START\x00");
    blob.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    blob.extend_from_slice(&payload);
    blob.extend_from_slice(b"\x00HIDDEN_FILE_END\x00");
    fs::write(d.join("old.jpg"), blob).unwrap();
    let ex = stego::extract(&d.join("old.jpg"), None, None).unwrap();
    assert_eq!((ex.name.as_str(), ex.data.as_slice(), ex.method), ("a.txt", &b"OLDDATA"[..], Method::LegacyTail));
}

#[test]
fn vault_encrypts_folders_and_files_on_disk() {
    use veilvault::vault::{self, SealOpts};
    let d = tmp();
    let tree = d.join("My Folder");
    make_tree(&tree);
    let out = d.join("f.veilvault");
    let rep = vault::encrypt_path(&tree, &out, "pw", None, &SealOpts::default()).unwrap();
    assert_eq!(rep.kind, Kind::Folder);
    let op = vault::open_bytes(&fs::read(&out).unwrap(), "pw", None, false).unwrap();
    assert_eq!((op.kind, op.name.as_str()), (Kind::Folder, "My Folder"));
    let dest = d.join("restored");
    let got = folder::write_item(true, &op.name, &op.data, &dest).unwrap();
    assert_eq!(snapshot(&got), snapshot(&tree));
    // output inside the folder is refused
    assert!(vault::encrypt_path(&tree, &tree.join("docs/x.veilvault"), "pw", None, &SealOpts::default()).is_err());
}
