//! Errors shown to the user.

use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// A readable message.
    Msg(String),
    /// Wrong password / key file, or the data was modified.
    WrongKey,
    /// The content was protected with a key file but none was given.
    KeyFileRequired,
    /// The content is protected: a password is needed.
    PasswordRequired,
    /// The image holds no hidden data.
    NoHiddenData,
    /// The cover image cannot hold the content.
    ImageTooSmall(String),
    Io(std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::Msg(m.into()))
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Msg(m) => f.write_str(m),
            Error::WrongKey => f.write_str("Wrong password or key file (or the data was modified)"),
            Error::KeyFileRequired => f.write_str("This content also needs the key file that was used to protect it"),
            Error::PasswordRequired => f.write_str("This content is protected: enter the password"),
            Error::NoHiddenData => f.write_str("No hidden file or folder found in this image"),
            Error::ImageTooSmall(m) => f.write_str(m),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
