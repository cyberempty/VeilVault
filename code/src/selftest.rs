//! `veilvault --selftest <report file>`: runs the engine end to end and writes a report.
//! Used to check a build (Windows, macOS, Linux) without a graphical session.

use std::fmt::Write as _;
use std::path::Path;
use veilvault::stego::{self, HideOpts, Method, SizeMode};
use veilvault::vault::{self, Kind, SealOpts};
use veilvault::{folder, rs};

pub fn run(report: &Path) {
    let mut out = String::new();
    let mut ok_all = true;
    let mut check = |name: &str, r: Result<(), String>| {
        match r {
            Ok(()) => writeln!(out, "PASS {name}").unwrap(),
            Err(e) => {
                ok_all = false;
                writeln!(out, "FAIL {name}: {e}").unwrap()
            }
        }
    };
    let dir = std::env::temp_dir().join(format!("vv_selftest_{}", veilvault::util::tag()));
    let _ = std::fs::create_dir_all(&dir);

    check("reed-solomon repairs 16 damaged bytes", (|| {
        let msg: Vec<u8> = (0..200u32).map(|i| (i * 7) as u8).collect();
        let mut cw = rs::encode(&msg);
        for i in 0..16 {
            cw[i * 13] ^= 0x5a;
        }
        (rs::decode(&cw).as_deref() == Some(&msg[..])).then_some(()).ok_or("not repaired".to_string())
    })());

    let tree = dir.join("Cartella di prova");
    let _ = std::fs::create_dir_all(tree.join("sotto/vuota"));
    let _ = std::fs::write(tree.join("a.txt"), b"ciao mondo ".repeat(200));
    let _ = std::fs::write(tree.join("sotto/b.bin"), (0..3000u32).map(|i| (i * 31 >> 3) as u8).collect::<Vec<u8>>());

    check("encrypt folder with password + key (Argon2id, ChaCha20-Poly1305)", (|| {
        let key = vec![42u8; 256];
        let enc = dir.join("c.veilvault");
        vault::encrypt_path(&tree, &enc, "pässword", Some(&key), &SealOpts::default()).map_err(|e| e.to_string())?;
        let op = vault::open_bytes(&std::fs::read(&enc).unwrap(), "pässword", Some(&key), false).map_err(|e| e.to_string())?;
        if op.kind != Kind::Folder || op.name != "Cartella di prova" {
            return Err("wrong metadata".into());
        }
        let dest = dir.join("restored");
        let p = folder::write_item(true, &op.name, &op.data, &dest).map_err(|e| e.to_string())?;
        let same = std::fs::read(p.join("a.txt")).ok() == std::fs::read(tree.join("a.txt")).ok()
            && std::fs::read(p.join("sotto/b.bin")).ok() == std::fs::read(tree.join("sotto/b.bin")).ok()
            && p.join("sotto/vuota").is_dir();
        if !same {
            return Err("restored folder differs".into());
        }
        match vault::open_bytes(&std::fs::read(&enc).unwrap(), "wrong", Some(&key), false) {
            Err(veilvault::error::Error::WrongKey) => Ok(()),
            _ => Err("wrong password was not rejected".into()),
        }
    })());

    let cover = dir.join("cover.png");
    let mut px = vec![0u8; 400 * 300 * 3];
    let mut s = 12345u32;
    for b in px.iter_mut() {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        *b = (s >> 24) as u8;
    }
    let _ = image::save_buffer(&cover, &px, 400, 300, image::ColorType::Rgb8);

    for (label, m, pw) in [("pixel + password", Method::Pixel, Some("pw")), ("pixel, no password", Method::Pixel, None), ("appended + password", Method::Tail, Some("pw"))] {
        check(&format!("hide a folder in an image: {label}"), (|| {
            let out = dir.join(format!("h_{}.png", label.len()));
            let o = HideOpts { method: m, password: pw, keyfile: None, fortress: false, size: SizeMode::Original };
            let r = stego::hide(&tree, &cover, &out, &o).map_err(|e| e.to_string())?;
            let e = stego::extract(&r.path, pw, None).map_err(|e| e.to_string())?;
            (e.kind == Kind::Folder && e.name == "Cartella di prova" && folder::describe_folder(&e.data).map(|d| d.0 == 2).unwrap_or(false))
                .then_some(())
                .ok_or("content differs".to_string())
        })());
    }
    let _ = std::fs::remove_dir_all(&dir);
    writeln!(out, "{}", if ok_all { "ALL PASSED" } else { "SOME FAILED" }).unwrap();
    let _ = std::fs::write(report, out);
}
