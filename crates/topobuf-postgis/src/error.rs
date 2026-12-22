//! Error types returned by `topobuf-postgis`.

use std::{error::Error as StdError, fmt, io, num::TryFromIntError};

/// Result alias using [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorKind {
    Database,
    Tls,
    Topobuf,
    Io,
    InvalidInput,
}

/// Failure produced while connecting to PostGIS, inspecting schema metadata, or exporting rows.
#[must_use = "errors should be propagated or inspected"]
pub struct Error {
    kind: ErrorKind,
    message: String,
    source: Option<Box<dyn StdError + Send + Sync + 'static>>,
}

impl Error {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::InvalidInput,
            message: message.into(),
            source: None,
        }
    }

    pub(crate) fn wrap(self, context: impl Into<String>) -> Self {
        Self {
            kind: self.kind,
            message: context.into(),
            source: Some(Box::new(self)),
        }
    }

    /// Returns `true` when the failure came from PostgreSQL or connection parsing.
    #[must_use]
    pub fn is_database(&self) -> bool {
        self.kind == ErrorKind::Database
    }

    /// Returns `true` when TLS setup or handshake failed.
    #[must_use]
    pub fn is_tls(&self) -> bool {
        self.kind == ErrorKind::Tls
    }

    /// Returns `true` when the failure originated in `topobuf` encoding or validation.
    #[must_use]
    pub fn is_topobuf(&self) -> bool {
        self.kind == ErrorKind::Topobuf
    }

    /// Returns `true` when local temporary storage or output I/O failed.
    #[must_use]
    pub fn is_io(&self) -> bool {
        self.kind == ErrorKind::Io
    }

    /// Returns `true` when export options, identifiers, or query columns were invalid.
    #[must_use]
    pub fn is_invalid_input(&self) -> bool {
        self.kind == ErrorKind::InvalidInput
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("Error");
        s.field("kind", &self.kind).field("message", &self.message);
        if let Some(source) = &self.source {
            s.field("source", source);
        }
        s.finish()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(source) = &self.source {
            write!(f, ": {source}")?;
        }
        Ok(())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn StdError + 'static))
    }
}

impl From<topobuf::Error> for Error {
    fn from(source: topobuf::Error) -> Self {
        Self {
            kind: ErrorKind::Topobuf,
            message: "topobuf error".into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<postgres::Error> for Error {
    fn from(source: postgres::Error) -> Self {
        Self {
            kind: ErrorKind::Database,
            message: "PostgreSQL error".into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<native_tls::Error> for Error {
    fn from(source: native_tls::Error) -> Self {
        Self {
            kind: ErrorKind::Tls,
            message: "TLS error".into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self {
            kind: ErrorKind::Io,
            message: "I/O error".into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<TryFromIntError> for Error {
    fn from(source: TryFromIntError) -> Self {
        Self {
            kind: ErrorKind::InvalidInput,
            message: "integer out of range".into(),
            source: Some(Box::new(source)),
        }
    }
}

pub(crate) trait ResultExt<T> {
    fn context<C: Into<String>>(self, message: C) -> Result<T>;
    fn with_context<C: Into<String>, F: FnOnce() -> C>(self, f: F) -> Result<T>;
}

impl<T, E: Into<Error>> ResultExt<T> for std::result::Result<T, E> {
    fn context<C: Into<String>>(self, message: C) -> Result<T> {
        self.map_err(|e| e.into().wrap(message))
    }

    fn with_context<C: Into<String>, F: FnOnce() -> C>(self, f: F) -> Result<T> {
        self.map_err(|e| e.into().wrap(f()))
    }
}

impl<T> ResultExt<T> for Option<T> {
    fn context<C: Into<String>>(self, message: C) -> Result<T> {
        self.ok_or_else(|| Error::invalid(message))
    }

    fn with_context<C: Into<String>, F: FnOnce() -> C>(self, f: F) -> Result<T> {
        self.ok_or_else(|| Error::invalid(f()))
    }
}

macro_rules! bail {
    ($($arg:tt)*) => {
        return Err($crate::error::Error::invalid(format!($($arg)*)))
    };
}

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err($crate::error::Error::invalid(format!($($arg)*)));
        }
    };
}

pub(crate) use {bail, ensure};
