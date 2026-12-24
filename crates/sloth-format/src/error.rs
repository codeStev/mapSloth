//! Errors reading or writing format files.

use std::fmt;

use zip::result::ZipError;

/// Why a file could not be read or written.
#[derive(Debug)]
pub enum FormatError {
    /// File system error.
    Io(std::io::Error),
    /// Not a valid zip container.
    Container(String),
    /// The container has no manifest of this name (`map.json`,
    /// `collection.json`): it is another kind of file.
    MissingManifest(&'static str),
    /// The manifest is not valid JSON or doesn't match the schema.
    Json(serde_json::Error),
    /// The schema version is missing, malformed or from an unsupported major version.
    UnsupportedVersion(String),
    /// The manifest unpacks to more than this many bytes.
    TooLarge(u64),
    /// The map wouldn't load again once written (e.g. a number that isn't
    /// finite, which JSON can't hold); nothing was written.
    Unwritable(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Container(e) => write!(f, "not a valid container: {e}"),
            Self::MissingManifest(name) => write!(f, "the container has no {name}"),
            Self::Json(e) => write!(f, "invalid content: {e}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported schema version: {v}"),
            Self::TooLarge(limit) => write!(f, "the content is larger than {limit} bytes"),
            Self::Unwritable(e) => write!(
                f,
                "the map holds a value that can't be saved ({e}); undo the last changes and save again"
            ),
        }
    }
}

impl std::error::Error for FormatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for FormatError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for FormatError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<ZipError> for FormatError {
    fn from(e: ZipError) -> Self {
        match e {
            ZipError::Io(e) => Self::Io(e),
            other => Self::Container(other.to_string()),
        }
    }
}
