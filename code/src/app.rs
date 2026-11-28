//! VeilVault graphical interface (egui).
#![allow(deprecated)]

use crate::dialogs;
use eframe::egui::{self, vec2, Align, Align2, Color32, CornerRadius, RichText, Stroke};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use veilvault::error::{Error, Result};
use veilvault::stego::{self, HideOpts, Inspection, Method, SizeMode};
use veilvault::util::{format_size, sanitize_name};
use veilvault::vault::{self, Kind, Opened, SealOpts};
use veilvault::{folder, util, APP_NAME, LEGACY_EXT, VAULT_EXT};

const BG: Color32 = Color32::from_rgb(20, 20, 22);
const SIDE: Color32 = Color32::from_rgb(27, 27, 29);
const CARD: Color32 = Color32::from_rgb(30, 30, 33);
const BORDER: Color32 = Color32::from_rgb(52, 52, 58);
const INPUT_BG: Color32 = Color32::from_rgb(14, 14, 16);
const TEXT: Color32 = Color32::from_rgb(240, 240, 244);
const MUTED: Color32 = Color32::from_rgb(140, 140, 150);
const NEUTRAL: Color32 = Color32::from_rgb(48, 48, 54);
const GREEN: Color32 = Color32::from_rgb(34, 150, 90);
const BLUE: Color32 = Color32::from_rgb(54, 110, 230);
const AMBER: Color32 = Color32::from_rgb(214, 140, 30);
const RED: Color32 = Color32::from_rgb(225, 80, 80);

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

const SIZES: [(&str, SizeMode); 5] = [
    ("Max 1600 px (light)", SizeMode::MaxSide(1600)),
    ("Max 2048 px", SizeMode::MaxSide(2048)),
    ("Max 1280 px (lighter)", SizeMode::MaxSide(1280)),
    ("Smallest possible", SizeMode::Smallest),
    ("Keep original size (heavy)", SizeMode::Original),
];

pub fn run() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([960.0, 880.0])
        .with_min_inner_size([820.0, 560.0])
        .with_drag_and_drop(true);
    if let Ok(img) = image::load_from_memory(ICON_PNG) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(std::sync::Arc::new(egui::IconData { rgba: rgba.into_raw(), width, height }));
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = INPUT_BG;
    v.widgets.noninteractive.fg_stroke.color = TEXT;
    v.widgets.inactive.fg_stroke.color = TEXT;
    v.widgets.hovered.fg_stroke.color = Color32::WHITE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(86, 86, 96));
    v.selection.bg_fill = Color32::from_rgb(60, 90, 170);
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(200, 215, 255));
    let r = CornerRadius::same(8);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.corner_radius = r;
    v.widgets.open.corner_radius = r;
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.item_spacing = vec2(8.0, 7.0);
        s.spacing.interact_size.y = 32.0;
    });
}

// ================================================================ widgets
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(4.0);
}

fn field_label(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).size(12.5).strong().color(MUTED));
}

fn hint(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).size(11.5).color(MUTED));
}

fn btn(ui: &mut egui::Ui, text: &str, fill: Color32, w: f32) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).size(14.0).color(Color32::WHITE)).fill(fill).min_size(vec2(w, 34.0)))
}

fn text_input(ui: &mut egui::Ui, s: &mut String, hint: &str, w: f32) {
    ui.add_sized([w.max(60.0), 34.0], egui::TextEdit::singleline(s).hint_text(hint).align(Align2::LEFT_CENTER));
}

#[derive(PartialEq, Clone, Copy)]
enum Pick {
    None,
    File,
    Folder,
}

/// Path box with "Browse file" / "Browse folder" (or a single "Browse").
fn path_row(ui: &mut egui::Ui, label: &str, s: &mut String, hint: &str, both: bool) -> Pick {
    field_label(ui, label);
    let mut pick = Pick::None;
    ui.horizontal(|ui| {
        let buttons = if both { 2.0 } else { 1.0 };
        let bw = if both { 104.0 } else { 90.0 };
        let w = ui.available_width() - buttons * (bw + 8.0);
        text_input(ui, s, hint, w);
        if btn(ui, if both { "Browse file" } else { "Browse" }, NEUTRAL, bw).clicked() {
            pick = Pick::File;
        }
        if both && btn(ui, "Browse folder", NEUTRAL, bw).clicked() {
            pick = Pick::Folder;
        }
    });
    pick
}

fn password_row(ui: &mut egui::Ui, label: &str, s: &mut String, show: bool) {
    field_label(ui, label);
    ui.add_sized([ui.available_width(), 34.0], egui::TextEdit::singleline(s).password(!show).hint_text("Password").align(Align2::LEFT_CENTER));
}

#[derive(Default)]
struct KeyBox {
    path: String,
}

#[derive(PartialEq, Clone, Copy)]
enum KeyAct {
    None,
    Browse,
    New,
    Clear,
}

impl KeyBox {
    fn ui(&mut self, ui: &mut egui::Ui) -> KeyAct {
        let mut act = KeyAct::None;
        ui.horizontal(|ui| {
            field_label(ui, "Key file (second factor) - optional");
        });
        ui.horizontal(|ui| {
            let w = ui.available_width() - 3.0 * 8.0 - 90.0 - 90.0 - 70.0;
            text_input(ui, &mut self.path, "Paste the key path or browse", w);
            if btn(ui, "Browse", NEUTRAL, 90.0).clicked() {
                act = KeyAct::Browse;
            }
            if btn(ui, "New key", NEUTRAL, 90.0).clicked() {
                act = KeyAct::New;
            }
            if btn(ui, "Clear", NEUTRAL, 70.0).clicked() {
                act = KeyAct::Clear;
            }
        });
        let p = self.path.trim().trim_matches('"');
        if !p.is_empty() {
            match std::fs::metadata(p) {
                Ok(m) if m.is_file() => {
                    let name = Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let (txt, col) = if m.len() == 256 {
                        (format!("{name} | 256 B | valid key"), MUTED)
                    } else {
                        (format!("{name} | {} | unusual size (generated keys are 256 bytes)", format_size(m.len())), AMBER)
                    };
                    ui.label(RichText::new(txt).size(11.5).color(col));
                }
                _ => {
                    ui.label(RichText::new("File not found").size(11.5).color(RED));
                }
            }
        }
        act
    }

    fn bytes(&self) -> Result<Option<Vec<u8>>> {
        let p = self.path.trim().trim_matches('"');
        if p.is_empty() {
            return Ok(None);
        }
        let m = std::fs::metadata(p).map_err(|_| Error::Msg("Key file not found".into()))?;
        if !m.is_file() {
            return Err(Error::Msg("The key must be a file".into()));
        }
        if m.len() == 0 {
            return Err(Error::Msg("Key file is empty".into()));
        }
        if m.len() > 16 * 1024 * 1024 {
            return Err(Error::Msg("Key file is too large".into()));
        }
        Ok(Some(std::fs::read(p)?))
    }

    fn handle(&mut self, act: KeyAct, toasts: &mut Vec<Toast>) {
        match act {
            KeyAct::None => {}
            KeyAct::Clear => self.path.clear(),
            KeyAct::Browse => {
                if let Some(p) = dialogs::pick_file("Select key file", &[("Key files", &["key"]), ("All files", &["*"])]) {
                    self.path = p.display().to_string();
                }
            }
            KeyAct::New => {
                if let Some(p) = dialogs::save_file("Save the new key file", "veilvault.key", &[("Key files", &["key"])]) {
                    match util::write_secret(&p, &util::random_bytes::<256>()) {
                        Ok(()) => {
                            self.path = p.display().to_string();
                            toasts.push(Toast::new("New key created. Keep it apart from your encrypted files: without it nothing can be opened.", Kind2::Ok, 9));
                        }
                        Err(e) => toasts.push(Toast::new(format!("Could not save the key: {e}"), Kind2::Err, 6)),
                    }
                }
            }
        }
    }
}

// ================================================================ state
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Vault,
    Hide,
    Extract,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind2 {
    Ok,
    Warn,
    Err,
}

struct Toast {
    text: String,
    kind: Kind2,
    until: Instant,
}

impl Toast {
    fn new(text: impl Into<String>, kind: Kind2, secs: u64) -> Self {
        Toast { text: text.into(), kind, until: Instant::now() + Duration::from_secs(secs) }
    }
}

struct VaultState {
    path: String,
    pw: String,
    pw2: String,
    show: bool,
    key: KeyBox,
    note: String,
    repair: bool,
    shrink: bool,
    fortress: bool,
    ghost: bool,
    force: bool,
    info_for: String,
    info: String,
}

struct HideState {
    secret: String,
    cover: String,
    out: String,
    out_auto: bool,
    method: Method,
    size: usize,
    protect: bool,
    pw: String,
    pw2: String,
    show: bool,
    fortress: bool,
    key: KeyBox,
}

struct ExtractState {
    image: String,
    dest: String,
    pw: String,
    show: bool,
    key: KeyBox,
}

enum Outcome {
    Encrypted { kind: Kind, name: String, original: u64, encrypted: u64, skipped: u32 },
    Opened { op: Opened, source: String },
    Verified { kind: Kind, name: String, size: usize },
    Saved { kind: Kind, path: PathBuf },
    Hidden { path: PathBuf, size: u64, cover: u64, skipped: u32 },
    Extracted { kind: Kind, path: PathBuf },
    Inspected(Option<Inspection>),
}

struct Preview {
    title: String,
    lines: Vec<String>,
    texture: Option<egui::TextureHandle>,
}

pub struct App {
    page: Page,
    vault: VaultState,
    hide: HideState,
    extract: ExtractState,
    busy: Option<String>,
    tx: Sender<(Page, Result<Outcome>)>,
    rx: Receiver<(Page, Result<Outcome>)>,
    toasts: Vec<Toast>,
    dialog: Option<(String, String)>,
    preview: Option<Preview>,
}

fn clean(s: &str) -> PathBuf {
    PathBuf::from(s.trim().trim_matches('"'))
}

/// The user's Desktop folder, or the home folder when there is none.
fn desktop() -> String {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    let d = home.join("Desktop");
    #[cfg(target_os = "linux")]
    let d = xdg_desktop(&home).unwrap_or(d); // localized name, e.g. "Scrivania"
    if d.is_dir() { d } else { home }.display().to_string()
}

/// Reads XDG_DESKTOP_DIR from ~/.config/user-dirs.dirs (Linux).
#[cfg(target_os = "linux")]
fn xdg_desktop(home: &std::path::Path) -> Option<PathBuf> {
    let cfg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let text = std::fs::read_to_string(cfg.join("user-dirs.dirs")).ok()?;
    let line = text.lines().map(str::trim).find(|l| l.starts_with("XDG_DESKTOP_DIR="))?;
    let v = line.split_once('=')?.1.trim().trim_matches('"');
    let v = match v.strip_prefix("$HOME") {
        Some(rest) => format!("{}{}", home.display(), rest),
        None => v.to_string(),
    };
    Some(PathBuf::from(v)).filter(|p| p.is_absolute())
}

impl App {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        App {
            page: Page::Vault,
            vault: VaultState {
                path: String::new(), pw: String::new(), pw2: String::new(), show: false, key: KeyBox::default(), note: String::new(),
                repair: true, shrink: true, fortress: false, ghost: false, force: false, info_for: String::new(), info: String::new(),
            },
            hide: HideState {
                secret: String::new(), cover: String::new(), out: String::new(), out_auto: true, method: Method::Pixel, size: 0,
                protect: false, pw: String::new(), pw2: String::new(), show: false, fortress: false, key: KeyBox::default(),
            },
            extract: ExtractState { image: String::new(), dest: desktop(), pw: String::new(), show: false, key: KeyBox::default() },
            busy: None,
            tx,
            rx,
            toasts: Vec::new(),
            dialog: None,
            preview: None,
        }
    }

    // ---------------------------------------------------------------- plumbing
    fn toast(&mut self, text: impl Into<String>, kind: Kind2) {
        let secs = if kind == Kind2::Ok { 6 } else { 7 };
        self.toasts.push(Toast::new(text, kind, secs));
    }

    fn spawn(&mut self, ctx: &egui::Context, origin: Page, label: &str, f: impl FnOnce() -> Result<Outcome> + Send + 'static) {
        self.busy = Some(label.to_string());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Error::Msg("Internal error: the operation was stopped".into())));
            let _ = tx.send((origin, r));
            ctx.request_repaint();
        });
    }

    fn handle(&mut self, ctx: &egui::Context, origin: Page, r: Result<Outcome>) {
        self.busy = None;
        match r {
            Ok(Outcome::Encrypted { kind, name, original, encrypted, skipped }) => {
                let mut m = format!("Encrypted {}: {name} ({} -> {})", kind.word(), format_size(original), format_size(encrypted));
                if skipped > 0 {
                    m += &format!(" - {skipped} link(s) skipped");
                }
                self.toast(m, Kind2::Ok);
            }
            Ok(Outcome::Opened { op, source }) => self.after_open(ctx, op, &source),
            Ok(Outcome::Verified { kind, name, size }) => self.toast(format!("Integrity verified: {} '{name}' ({})", kind.word(), format_size(size as u64)), Kind2::Ok),
            Ok(Outcome::Saved { kind, path }) => self.toast(format!("Decrypted {}: {}", kind.word(), file_name(&path)), Kind2::Ok),
            Ok(Outcome::Hidden { path, size, cover, skipped }) => {
                let mut m = format!("Hidden. Saved: {} - {} (original image {})", file_name(&path), format_size(size), format_size(cover));
                if skipped > 0 {
                    m += &format!(" - {skipped} link(s) skipped");
                }
                self.hide.out = path.display().to_string();
                self.toast(m, Kind2::Ok);
            }
            Ok(Outcome::Extracted { kind, path }) => self.toast(format!("Extracted {}: {}", kind.word(), file_name(&path)), Kind2::Ok),
            Ok(Outcome::Inspected(None)) => self.toast("No hidden content found in this image", Kind2::Warn),
            Ok(Outcome::Inspected(Some(i))) => self.dialog = Some(("Inspect image".into(), describe(&i))),
            Err(Error::PasswordRequired) => self.toast("This content is protected: enter the password", Kind2::Warn),
            Err(Error::KeyFileRequired) => self.toast("This content also needs the key file used to protect it", Kind2::Warn),
            Err(Error::WrongKey) => self.toast("Wrong password or key file (or the data was modified)", Kind2::Err),
            Err(Error::NoHiddenData) => self.toast("No hidden file or folder found in this image", Kind2::Warn),
            Err(e) => {
                let title = match origin {
                    Page::Vault => "Encrypt / Decrypt",
                    Page::Hide => "Could not hide the content",
                    Page::Extract => "Could not extract",
                };
                self.dialog = Some((title.into(), e.to_string()));
            }
        }
    }

    /// The content is decrypted and verified in memory; only now we ask where to save it.
    fn after_open(&mut self, ctx: &egui::Context, op: Opened, source: &str) {
        if op.forced {
            self.toast("Integrity check FAILED: the recovered data may be damaged", Kind2::Warn);
        }
        let fallback = Path::new(source).file_stem().and_then(|s| s.to_str()).unwrap_or("decrypted").to_string();
        let name = sanitize_name(if op.name.is_empty() { &fallback } else { &op.name });
        let kind = op.kind;
        if kind == Kind::Folder {
            let Some(dest) = dialogs::pick_folder("Where to rebuild the folder") else {
                return self.toast("Operation cancelled", Kind2::Warn);
            };
            let data = op.data;
            self.spawn(ctx, Page::Vault, "Saving...", move || {
                let p = folder::write_item(true, &name, &data, &dest)?;
                Ok(Outcome::Saved { kind, path: p })
            });
        } else {
            let Some(out) = dialogs::save_file("Save the decrypted file", &name, &[("All files", &["*"])]) else {
                return self.toast("Operation cancelled", Kind2::Warn);
            };
            let data = op.data;
            self.spawn(ctx, Page::Vault, "Saving...", move || {
                util::write_atomic(&out, &data)?;
                Ok(Outcome::Saved { kind, path: out })
            });
        }
    }

    fn key_or_toast(&mut self, which: Page) -> Option<Option<Vec<u8>>> {
        let r = match which {
            Page::Vault => self.vault.key.bytes(),
            Page::Hide => self.hide.key.bytes(),
            Page::Extract => self.extract.key.bytes(),
        };
        match r {
            Ok(k) => Some(k),
            Err(e) => {
                self.toast(e.to_string(), Kind2::Err);
                None
            }
        }
    }

    // ---------------------------------------------------------------- vault actions
    fn vault_path(&mut self) -> Option<PathBuf> {
        let p = clean(&self.vault.path);
        if self.vault.path.trim().is_empty() || !p.exists() {
            self.toast("Select an existing file or folder first", Kind2::Err);
            return None;
        }
        Some(p)
    }

    fn encrypt(&mut self, ctx: &egui::Context) {
        let Some(src) = self.vault_path() else { return };
        let Some(key) = self.key_or_toast(Page::Vault) else { return };
        if self.vault.pw.is_empty() {
            return self.toast("Enter a password", Kind2::Err);
        }
        if self.vault.pw != self.vault.pw2 {
            return self.toast("Passwords do not match", Kind2::Err);
        }
        let name = src.file_name().and_then(|n| n.to_str()).unwrap_or("data").to_string();
        let Some(out) = dialogs::save_file("Save the encrypted file", &format!("{name}.{VAULT_EXT}"), &[("VeilVault files", &[VAULT_EXT])]) else {
            return self.toast("Operation cancelled", Kind2::Warn);
        };
        let out = if out.extension().is_none() { out.with_extension(VAULT_EXT) } else { out };
        if self.vault.pw.chars().count() < 12 {
            self.toast("Weak password: a long passphrase (12+ characters) is safer", Kind2::Warn);
        }
        let v = &self.vault;
        let opts = SealOpts { fortress: v.fortress, repair: v.repair, note: v.note.clone(), ghost: v.ghost, shrink: v.shrink };
        let pw = v.pw.clone();
        self.spawn(ctx, Page::Vault, "Encrypting...", move || {
            let r = vault::encrypt_path(&src, &out, &pw, key.as_deref(), &opts)?;
            Ok(Outcome::Encrypted { kind: r.kind, name: file_name(&out), original: r.size_original, encrypted: r.size_encrypted, skipped: r.skipped })
        });
    }

    fn is_vault_file(p: &Path) -> bool {
        !p.is_dir() && p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case(VAULT_EXT) || e.eq_ignore_ascii_case(LEGACY_EXT)).unwrap_or(false)
    }

    fn decrypt(&mut self, ctx: &egui::Context) {
        let Some(src) = self.vault_path() else { return };
        let Some(key) = self.key_or_toast(Page::Vault) else { return };
        if !Self::is_vault_file(&src) {
            return self.toast(format!("Choose a .{VAULT_EXT} file to decrypt"), Kind2::Err);
        }
        if self.vault.pw.is_empty() {
            return self.toast("Enter the password", Kind2::Err);
        }
        let (pw, force) = (self.vault.pw.clone(), self.vault.force);
        self.spawn(ctx, Page::Vault, "Decrypting...", move || {
            let blob = std::fs::read(&src)?;
            let op = vault::open_bytes(&blob, &pw, key.as_deref(), force)?;
            Ok(Outcome::Opened { op, source: src.display().to_string() })
        });
    }

    fn verify(&mut self, ctx: &egui::Context) {
        let Some(src) = self.vault_path() else { return };
        if !Self::is_vault_file(&src) {
            return self.toast(format!("Choose a .{VAULT_EXT} file"), Kind2::Err);
        }
        if self.vault.pw.is_empty() {
            let info = std::fs::read(&src).map_err(Error::from).and_then(|b| vault::read_info(&b));
            match info {
                Ok(i) if i.valid => {
                    self.dialog = Some((
                        "Verify".into(),
                        format!(
                            "Header is valid (format version {}).\n\nContent size: {}\nFortress: {}\nRepair: {}\nCompressed: {}\nKey file needed: {}\n{}\nEnter the password and press Verify again for the full check.",
                            i.version, format_size(i.size_original), i.fortress, i.repair, i.shrink,
                            if i.version >= 3 { i.keyfile.to_string() } else { "unknown (old format)".into() },
                            if i.note.is_empty() { String::new() } else { format!("Note: {}\n", i.note) }
                        ),
                    ))
                }
                Ok(_) => self.dialog = Some(("Verify".into(), "The header checksum is wrong: the file is corrupt.".into())),
                Err(e) => self.dialog = Some(("Verify".into(), e.to_string())),
            }
            return;
        }
        let Some(key) = self.key_or_toast(Page::Vault) else { return };
        let pw = self.vault.pw.clone();
        self.spawn(ctx, Page::Vault, "Verifying...", move || {
            let op = vault::open_bytes(&std::fs::read(&src)?, &pw, key.as_deref(), false)?;
            Ok(Outcome::Verified { kind: op.kind, name: op.name, size: op.data.len() })
        });
    }

    fn refresh_vault_info(&mut self) {
        if self.vault.info_for == self.vault.path {
            return;
        }
        self.vault.info_for = self.vault.path.clone();
        self.vault.info.clear();
        let p = clean(&self.vault.path);
        let Ok(m) = std::fs::metadata(&p) else { return };
        if m.is_dir() {
            self.vault.info = format!("Folder: {}", file_name(&p));
            return;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_uppercase();
        let mut t = format!("{} | {} | {}", file_name(&p), format_size(m.len()), if ext.is_empty() { "NO EXT".into() } else { ext });
        if Self::is_vault_file(&p) {
            if let Ok(b) = read_head(&p) {
                if let Ok(i) = vault::read_info(&b) {
                    if i.valid {
                        let modes: Vec<&str> = [(i.fortress, "Fortress"), (i.repair, "Repair"), (i.shrink, "Compressed"), (i.keyfile, "Key file needed")]
                            .iter()
                            .filter(|(on, _)| *on)
                            .map(|(_, n)| *n)
                            .collect();
                        if !modes.is_empty() {
                            t += &format!(" | {}", modes.join(", "));
                        }
                        self.vault.note = i.note;
                    }
                }
            }
        }
        self.vault.info = t;
    }

    // ---------------------------------------------------------------- hide actions
    fn suggest_out(&mut self) {
        if !self.hide.out_auto {
            return;
        }
        let c = clean(&self.hide.cover);
        if self.hide.cover.trim().is_empty() {
            return;
        }
        let stem = c.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
        let ext = if self.hide.method == Method::Pixel { "png".to_string() } else { c.extension().and_then(|e| e.to_str()).unwrap_or("png").to_string() };
        self.hide.out = c.with_file_name(format!("{stem}_hidden.{ext}")).display().to_string();
    }

    fn hide_now(&mut self, ctx: &egui::Context) {
        let secret = clean(&self.hide.secret);
        let cover = clean(&self.hide.cover);
        let out = clean(&self.hide.out);
        if self.hide.secret.trim().is_empty() || !secret.exists() {
            return self.toast("Select a valid file or folder to hide", Kind2::Err);
        }
        if self.hide.cover.trim().is_empty() || !cover.is_file() {
            return self.toast("Select a valid cover image", Kind2::Err);
        }
        if self.hide.out.trim().is_empty() {
            return self.toast("Specify where to save the result", Kind2::Err);
        }
        let Some(key) = self.key_or_toast(Page::Hide) else { return };
        let mut password = None;
        if self.hide.protect {
            let pw = self.hide.pw.clone();
            if pw.chars().count() < 4 {
                return self.toast("Password must be at least 4 characters", Kind2::Err);
            }
            if pw != self.hide.pw2 {
                return self.toast("Passwords do not match", Kind2::Err);
            }
            if pw.chars().count() < 12 {
                self.toast("Weak password: a long passphrase (12+ characters) is safer", Kind2::Warn);
            }
            password = Some(pw);
        } else {
            self.toast("The hidden content is NOT protected: anyone who finds it can read it", Kind2::Warn);
        }
        let method = self.hide.method;
        let size = if method == Method::Pixel { SIZES[self.hide.size].1 } else { SizeMode::Original };
        let fortress = self.hide.fortress;
        let key = if password.is_some() { key } else { None };
        let cover_size = std::fs::metadata(&cover).map(|m| m.len()).unwrap_or(0);
        self.spawn(ctx, Page::Hide, "Hiding...", move || {
            let o = HideOpts { method, password: password.as_deref(), keyfile: key.as_deref(), fortress, size };
            let r = stego::hide(&secret, &cover, &out, &o)?;
            Ok(Outcome::Hidden { path: r.path, size: r.size, cover: cover_size, skipped: r.skipped })
        });
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        let secret = clean(&self.hide.secret);
        let cover = clean(&self.hide.cover);
        let mut lines = Vec::new();
        let mut texture = None;
        if cover.is_file() {
            if let Ok(bytes) = std::fs::read(&cover) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let (w, h) = (img.width(), img.height());
                    lines.push(format!("Cover: {}x{} px, {}", w, h, format_size(bytes.len() as u64)));
                    let t = img.thumbnail(380, 380).to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([t.width() as usize, t.height() as usize], t.as_raw());
                    texture = Some(ctx.load_texture("preview", ci, Default::default()));
                    if self.hide.secret.trim().is_empty() || !secret.exists() {
                        lines.push("Select what to hide to see the details.".into());
                    } else if let Ok(sz) = stego::estimate_secret_size(&secret) {
                        let name_len = secret.file_name().map(|n| n.len()).unwrap_or(4);
                        let payload = stego::estimate_payload_size(sz, name_len, self.hide.protect);
                        lines.push(format!("{}: {} (about {} once packed)", if secret.is_dir() { "Folder" } else { "File" }, file_name(&secret), format_size(payload)));
                        lines.push(format!("Method: {} | Password: {}", self.hide.method.label(), if self.hide.protect { "yes" } else { "no" }));
                        if self.hide.method == Method::Pixel {
                            let (nw, nh) = stego::plan_size(w, h, payload, SIZES[self.hide.size].1);
                            let cap = stego::lsb_capacity(nw, nh);
                            lines.push(format!("Output picture: {nw}x{nh} px (original {w}x{h} px)"));
                            lines.push(format!("Capacity: {} -> {}", format_size(cap), if payload <= cap { "fits" } else { "TOO LARGE: choose a bigger image" }));
                            lines.push("The final PNG size is shown after saving.".into());
                        } else {
                            lines.push(format!("Result size: about {}", format_size(bytes.len() as u64 + payload + 16)));
                        }
                    }
                }
            }
        }
        if lines.is_empty() {
            lines.push("Select the cover image first.".into());
        }
        self.preview = Some(Preview { title: "Preview".into(), lines, texture });
    }

    // ---------------------------------------------------------------- extract actions
    fn extract_now(&mut self, ctx: &egui::Context) {
        let img = clean(&self.extract.image);
        if self.extract.image.trim().is_empty() || !img.is_file() {
            return self.toast("Select a valid image", Kind2::Err);
        }
        let dest = clean(&self.extract.dest);
        if self.extract.dest.trim().is_empty() {
            return self.toast("Choose a destination folder", Kind2::Err);
        }
        let Some(key) = self.key_or_toast(Page::Extract) else { return };
        let pw = if self.extract.pw.is_empty() { None } else { Some(self.extract.pw.clone()) };
        self.spawn(ctx, Page::Extract, "Extracting...", move || {
            let e = stego::extract(&img, pw.as_deref(), key.as_deref())?; // verified in memory first
            let p = folder::write_item(e.kind == Kind::Folder, &e.name, &e.data, &dest)?;
            Ok(Outcome::Extracted { kind: e.kind, path: p })
        });
    }

    fn inspect_now(&mut self, ctx: &egui::Context) {
        let img = clean(&self.extract.image);
        if self.extract.image.trim().is_empty() || !img.is_file() {
            return self.toast("Select a valid image", Kind2::Err);
        }
        self.spawn(ctx, Page::Extract, "Searching...", move || Ok(Outcome::Inspected(stego::inspect(&img)?)));
    }

    // ---------------------------------------------------------------- pages
    fn vault_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.refresh_vault_info();
        ui.label(RichText::new("Encrypt / Decrypt").size(22.0).strong().color(Color32::WHITE));
        hint(ui, "Lock a file or a whole folder with a password into a .veilvault file, or unlock one");
        ui.add_space(8.0);
        let mut pick = Pick::None;
        let mut key_act = KeyAct::None;
        let (mut enc, mut dec, mut ver, mut clear) = (false, false, false, false);
        card(ui, |ui| {
            pick = path_row(ui, "File or folder (to decrypt: choose the .veilvault file)", &mut self.vault.path, "Paste the path or browse", true);
            if !self.vault.info.is_empty() {
                hint(ui, &self.vault.info);
            }
        });
        card(ui, |ui| {
            password_row(ui, "Password", &mut self.vault.pw, self.vault.show);
            password_row(ui, "Confirm password (needed to encrypt only)", &mut self.vault.pw2, self.vault.show);
            ui.checkbox(&mut self.vault.show, "Show password");
            ui.add_space(4.0);
            key_act = self.vault.key.ui(ui);
            ui.add_space(4.0);
            field_label(ui, "Note - optional (stored unencrypted in the file header)");
            ui.add_sized([ui.available_width(), 34.0], egui::TextEdit::singleline(&mut self.vault.note).hint_text("Short description").align(Align2::LEFT_CENTER));
        });
        card(ui, |ui| {
            field_label(ui, "Options");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.vault.repair, "Repair");
                ui.checkbox(&mut self.vault.shrink, "Shrink");
                ui.checkbox(&mut self.vault.fortress, "Fortress");
                ui.checkbox(&mut self.vault.ghost, "Ghost flag");
                ui.checkbox(&mut self.vault.force, "Force decrypt");
            });
            hint(ui, "Repair: error correction (Reed-Solomon)  |  Shrink: compress when useful  |  Fortress: 2x Argon2id cost");
            hint(ui, "Ghost flag: only marks the header, it does not make the file deniable  |  Force: salvage data from a damaged file");
        });
        ui.horizontal(|ui| {
            enc = btn(ui, "Encrypt", GREEN, 130.0).clicked();
            dec = btn(ui, "Decrypt", BLUE, 130.0).clicked();
            ver = btn(ui, "Verify", NEUTRAL, 100.0).clicked();
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                clear = btn(ui, "Clear", NEUTRAL, 90.0).clicked();
            });
        });
        match pick {
            Pick::File => {
                if let Some(p) = dialogs::pick_file("Select file", &[("All files", &["*"]), ("VeilVault files", &[VAULT_EXT, LEGACY_EXT])]) {
                    self.vault.path = p.display().to_string();
                }
            }
            Pick::Folder => {
                if let Some(p) = dialogs::pick_folder("Select folder to encrypt") {
                    self.vault.path = p.display().to_string();
                }
            }
            Pick::None => {}
        }
        let mut t = std::mem::take(&mut self.toasts);
        self.vault.key.handle(key_act, &mut t);
        self.toasts.extend(t);
        if clear {
            let v = &mut self.vault;
            v.path.clear();
            v.pw.clear();
            v.pw2.clear();
            v.note.clear();
            v.key.path.clear();
        }
        if enc {
            self.encrypt(ctx);
        } else if dec {
            self.decrypt(ctx);
        } else if ver {
            self.verify(ctx);
        }
    }

    fn hide_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(RichText::new("Hide in Image").size(22.0).strong().color(Color32::WHITE));
        hint(ui, "Hide a file or a whole folder inside a picture so it looks like a normal image");
        ui.add_space(8.0);
        let (mut pick_s, mut pick_c, mut pick_o) = (Pick::None, Pick::None, Pick::None);
        let mut key_act = KeyAct::None;
        let (mut hide, mut prev) = (false, false);
        let before = (self.hide.cover.clone(), self.hide.method);
        card(ui, |ui| {
            pick_s = path_row(ui, "File or folder to hide", &mut self.hide.secret, "Select what to hide...", true);
            pick_c = path_row(ui, "Cover image (PNG, JPG or BMP)", &mut self.hide.cover, "Select image...", false);
            pick_o = path_row(ui, "Save result as", &mut self.hide.out, "Choose path...", false);
        });
        card(ui, |ui| {
            field_label(ui, "Method");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.hide.method, Method::Pixel, RichText::new("  Pixel (LSB)  ").size(14.0));
                ui.selectable_value(&mut self.hide.method, Method::Tail, RichText::new("  Appended to file  ").size(14.0));
            });
            ui.add_space(2.0);
            let pixel = self.hide.method == Method::Pixel;
            ui.add_enabled_ui(pixel, |ui| {
                field_label(ui, "Output image size (smaller = lighter file)");
                egui::ComboBox::from_id_salt("size").width(ui.available_width()).selected_text(SIZES[self.hide.size].0).show_ui(ui, |ui| {
                    for (i, (label, _)) in SIZES.iter().enumerate() {
                        ui.selectable_value(&mut self.hide.size, i, *label);
                    }
                });
            });
            hint(ui, if pixel {
                "The data is spread over the whole picture and saved as PNG. A photo as PNG is much heavier than a JPEG, so the picture is shrunk (never below what your content needs)."
            } else {
                "Your image stays byte-for-byte identical (JPEG stays JPEG): the result weighs about original + hidden content. Easy to detect, so use a password."
            });
        });
        card(ui, |ui| {
            ui.checkbox(&mut self.hide.protect, RichText::new("Protect with a password (name and content encrypted)").size(14.0));
            ui.add_enabled_ui(self.hide.protect, |ui| {
                password_row(ui, "Password", &mut self.hide.pw, self.hide.show);
                password_row(ui, "Confirm password", &mut self.hide.pw2, self.hide.show);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.hide.show, "Show password");
                    ui.checkbox(&mut self.hide.fortress, "Fortress (slower, stronger)");
                });
                ui.add_space(4.0);
                key_act = self.hide.key.ui(ui);
            });
        });
        ui.horizontal(|ui| {
            hide = btn(ui, "Hide", GREEN, 150.0).clicked();
            prev = btn(ui, "Preview", NEUTRAL, 120.0).clicked();
        });
        if self.hide.cover != before.0 || self.hide.method != before.1 {
            if self.hide.cover != before.0 {
                self.hide.out_auto = true;
            }
            self.suggest_out();
        }
        match pick_s {
            Pick::File => {
                if let Some(p) = dialogs::pick_file("Select file to hide", &[("All files", &["*"])]) {
                    self.hide.secret = p.display().to_string();
                }
            }
            Pick::Folder => {
                if let Some(p) = dialogs::pick_folder("Select folder to hide") {
                    self.hide.secret = p.display().to_string();
                }
            }
            Pick::None => {}
        }
        if pick_c != Pick::None {
            if let Some(p) = dialogs::pick_file("Select cover image", &[("Images", &["png", "jpg", "jpeg", "bmp", "webp"]), ("All files", &["*"])]) {
                self.hide.cover = p.display().to_string();
                self.hide.out_auto = true;
                self.suggest_out();
            }
        }
        if pick_o != Pick::None {
            let px = self.hide.method == Method::Pixel;
            let filters: &[(&str, &[&str])] = if px { &[("PNG", &["png"]), ("BMP", &["bmp"])] } else { &[("Image", &["*"])] };
            let name = Path::new(self.hide.out.trim()).file_name().and_then(|n| n.to_str()).unwrap_or("hidden.png").to_string();
            if let Some(p) = dialogs::save_file("Save result as", &name, filters) {
                self.hide.out = p.display().to_string();
                self.hide.out_auto = false;
            }
        }
        let mut t = std::mem::take(&mut self.toasts);
        self.hide.key.handle(key_act, &mut t);
        self.toasts.extend(t);
        if prev {
            self.show_preview(ctx);
        }
        if hide {
            self.hide_now(ctx);
        }
    }

    fn extract_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(RichText::new("Extract from Image").size(22.0).strong().color(Color32::WHITE));
        hint(ui, "Get back a file or folder that was hidden inside a picture (the method is detected by itself)");
        ui.add_space(8.0);
        let (mut pick_i, mut pick_d) = (Pick::None, Pick::None);
        let mut key_act = KeyAct::None;
        let (mut go, mut insp) = (false, false);
        card(ui, |ui| {
            pick_i = path_row(ui, "Image with hidden content", &mut self.extract.image, "Select image...", false);
            pick_d = path_row(ui, "Destination folder", &mut self.extract.dest, "Select folder...", false);
        });
        card(ui, |ui| {
            password_row(ui, "Password (only if the content is protected)", &mut self.extract.pw, self.extract.show);
            ui.checkbox(&mut self.extract.show, "Show password");
            ui.add_space(4.0);
            key_act = self.extract.key.ui(ui);
        });
        ui.horizontal(|ui| {
            go = btn(ui, "Extract", GREEN, 150.0).clicked();
            insp = btn(ui, "Inspect image", NEUTRAL, 140.0).clicked();
        });
        if pick_i != Pick::None {
            if let Some(p) = dialogs::pick_file("Select image with hidden content", &[("Images", &["png", "jpg", "jpeg", "bmp", "webp"]), ("All files", &["*"])]) {
                self.extract.image = p.display().to_string();
            }
        }
        if pick_d != Pick::None {
            if let Some(p) = dialogs::pick_folder("Select destination folder") {
                self.extract.dest = p.display().to_string();
            }
        }
        let mut t = std::mem::take(&mut self.toasts);
        self.extract.key.handle(key_act, &mut t);
        self.toasts.extend(t);
        if go {
            self.extract_now(ctx);
        } else if insp {
            self.inspect_now(ctx);
        }
    }

    // ---------------------------------------------------------------- chrome
    fn section_title(&self, ui: &mut egui::Ui, text: &str) {
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(11.5).strong().color(MUTED));
        ui.add_space(2.0);
    }

    fn nav_button(&mut self, ui: &mut egui::Ui, p: Page, label: &str) {
        let sel = self.page == p;
        let b = egui::Button::new(RichText::new(label).size(14.5).color(if sel { Color32::WHITE } else { TEXT }))
            .fill(if sel { Color32::from_rgb(48, 52, 70) } else { Color32::TRANSPARENT })
            .stroke(if sel { Stroke::new(1.0, Color32::from_rgb(80, 100, 190)) } else { Stroke::NONE })
            .min_size(vec2(ui.available_width(), 38.0));
        if ui.add(b).clicked() {
            self.page = p;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.label(RichText::new(APP_NAME).size(21.0).strong().color(Color32::WHITE));
        ui.label(RichText::new("Protect files. Hide files.").size(11.5).color(MUTED));
        ui.add_space(18.0);
        self.section_title(ui, "ENCRYPTION");
        self.nav_button(ui, Page::Vault, "Encrypt / Decrypt");
        ui.add_space(12.0);
        ui.separator();
        self.section_title(ui, "STEGANOGRAPHY");
        self.nav_button(ui, Page::Hide, "Hide in Image");
        self.nav_button(ui, Page::Extract, "Extract from Image");
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        if self.toasts.len() > 5 {
            let n = self.toasts.len() - 5;
            self.toasts.drain(..n);
        }
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let mut dismiss = None;
        egui::Area::new(egui::Id::new("toasts")).order(egui::Order::Tooltip).anchor(Align2::RIGHT_TOP, vec2(-16.0, 16.0)).show(ctx, |ui| {
            for (i, t) in self.toasts.iter().enumerate() {
                let (col, mark) = match t.kind {
                    Kind2::Ok => (GREEN, "OK"),
                    Kind2::Warn => (AMBER, "!"),
                    Kind2::Err => (RED, "X"),
                };
                let r = egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, col)).corner_radius(10).inner_margin(10).show(ui, |ui| {
                    ui.set_max_width(340.0);
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(mark).strong().color(col));
                        ui.add(egui::Label::new(RichText::new(&t.text).size(13.0).color(TEXT)).wrap());
                    });
                });
                if r.response.interact(egui::Sense::click()).clicked() {
                    dismiss = Some(i);
                }
            }
        });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }

        if let Some((title, text)) = self.dialog.clone() {
            let mut close = false;
            egui::Window::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.add(egui::Label::new(RichText::new(&text).size(14.0)).wrap());
                ui.add_space(10.0);
                if btn(ui, "OK", BLUE, 100.0).clicked() {
                    close = true;
                }
            });
            if close {
                self.dialog = None;
            }
        }

        if self.preview.is_some() {
            let mut close = false;
            let pv = self.preview.as_ref().unwrap();
            egui::Window::new(pv.title.clone()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                if let Some(t) = &pv.texture {
                    ui.vertical_centered(|ui| {
                        ui.image((t.id(), t.size_vec2()));
                    });
                }
                for l in &pv.lines {
                    ui.label(RichText::new(l).size(13.5));
                }
                ui.add_space(8.0);
                if btn(ui, "Close", NEUTRAL, 100.0).clicked() {
                    close = true;
                }
            });
            if close {
                self.preview = None;
            }
        }

        if let Some(label) = &self.busy {
            egui::Window::new("busy").title_bar(false).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(24.0));
                    ui.label(RichText::new(label).size(15.0));
                });
            });
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn dropped(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let Some(p) = files.into_iter().next() else { return };
        let s = p.display().to_string();
        let is_img = p.extension().and_then(|e| e.to_str()).map(|e| matches!(e.to_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp")).unwrap_or(false);
        match self.page {
            Page::Vault => self.vault.path = s,
            Page::Extract => self.extract.image = s,
            Page::Hide => {
                if is_img && !self.hide.secret.trim().is_empty() {
                    self.hide.cover = s;
                    self.hide.out_auto = true;
                    self.suggest_out();
                } else {
                    self.hide.secret = s;
                }
            }
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

fn read_head(p: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut v = Vec::new();
    std::fs::File::open(p)?.take(70_000).read_to_end(&mut v)?;
    Ok(v)
}

fn describe(i: &Inspection) -> String {
    let mut l = vec![format!("Method: {}", i.method.label()), format!("Hidden data: {}", format_size(i.size))];
    if i.damaged {
        l.push("The hidden data looks damaged.".into());
    } else if i.sealed {
        l.push("Protected with a password: name and content are encrypted.".into());
    } else {
        l.push("Protected: no".into());
        let what = if i.kind == Some(Kind::Folder) { "folder" } else { "file" };
        l.push(format!("Hidden {what}: {}", i.name));
        if what == "folder" {
            l.push(format!("Contains {} file(s) and {} folder(s)", i.files, i.folders));
        }
    }
    if i.legacy {
        l.push("(Made by an older format)".into());
    }
    l.join("\n")
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok((origin, r)) = self.rx.try_recv() {
            self.handle(&ctx, origin, r);
        }
        if self.busy.is_none() {
            self.dropped(&ctx);
        }
        egui::Panel::left("nav").exact_size(210.0).resizable(false).frame(egui::Frame::new().fill(SIDE).inner_margin(egui::Margin::symmetric(10, 0))).show(ui, |ui| {
            ui.add_enabled_ui(self.busy.is_none(), |ui| self.sidebar(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(18)).show(ui, |ui| {
            ui.add_enabled_ui(self.busy.is_none() && self.dialog.is_none() && self.preview.is_none(), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    match self.page {
                        Page::Vault => self.vault_page(ui, &ctx),
                        Page::Hide => self.hide_page(ui, &ctx),
                        Page::Extract => self.extract_page(ui, &ctx),
                    }
                });
            });
        });
        self.overlays(&ctx);
    }
}
