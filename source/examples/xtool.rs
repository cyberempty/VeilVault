//! Developer tool used to cross-check the Rust engine against the Python version.
use std::path::Path;
use veilvault::stego::{self, HideOpts, Method, SizeMode};
use veilvault::vault::{self, SealOpts};
use veilvault::{folder, rs};

fn arg(a: &[String], i: usize) -> Option<&str> {
    a.get(i).map(|s| s.as_str()).filter(|s| *s != "-")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn run(a: &[String]) -> veilvault::error::Result<String> {
    let key = |i: usize| -> veilvault::error::Result<Option<Vec<u8>>> { arg(a, i).map(|p| Ok(std::fs::read(p)?)).transpose() };
    match a[1].as_str() {
        "seal" => {
            let k = key(5)?;
            let o = SealOpts { repair: a[6] == "1", shrink: a[7] == "1", fortress: a[8] == "1", note: "x".into(), ghost: false };
            vault::encrypt_path(Path::new(&a[2]), Path::new(&a[3]), &a[4], k.as_deref(), &o)?;
            Ok(a[3].clone())
        }
        "open" => {
            let k = key(5)?;
            let op = vault::open_bytes(&std::fs::read(&a[2])?, &a[4], k.as_deref(), false)?;
            let p = folder::write_item(op.kind == vault::Kind::Folder, &op.name, &op.data, Path::new(&a[3]))?;
            Ok(p.display().to_string())
        }
        "hide" => {
            let k = key(7)?;
            let m = if a[5] == "pixel" { Method::Pixel } else { Method::Tail };
            let o = HideOpts { method: m, password: arg(a, 6), keyfile: k.as_deref(), fortress: false, size: SizeMode::Original };
            Ok(stego::hide(Path::new(&a[2]), Path::new(&a[3]), Path::new(&a[4]), &o)?.path.display().to_string())
        }
        "extract" => {
            let k = key(5)?;
            let e = stego::extract(Path::new(&a[2]), arg(a, 4), k.as_deref())?;
            let p = folder::write_item(e.kind == vault::Kind::Folder, &e.name, &e.data, Path::new(&a[3]))?;
            Ok(p.display().to_string())
        }
        "rsenc" => Ok(hex(&rs::encode(&unhex(&a[2])))),
        "rsdec" => Ok(rs::decode(&unhex(&a[2])).map(|d| hex(&d)).unwrap_or_else(|| "FAIL".into())),
        _ => Err(veilvault::error::Error::Msg("unknown command".into())),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match run(&a) {
        Ok(s) => println!("OK {s}"),
        Err(e) => println!("ERR {e}"),
    }
}
