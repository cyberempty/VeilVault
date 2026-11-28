//! VeilVault engine: encryption, folder archives, steganography.

pub mod error;
pub mod folder;
pub mod rs;
pub mod stego;
pub mod util;
pub mod vault;

pub const APP_NAME: &str = "VeilVault";
pub const VAULT_EXT: &str = "veilvault";
pub const LEGACY_EXT: &str = "coffer";
/// Largest folder / file that is handled in memory.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
