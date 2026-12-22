//! Error types returned by `topobuf` operations.

use std::{
    collections::TryReserveError,
    error::Error as StdError,
    fmt, io,
    num::{ParseIntError, TryFromIntError},
};

/// Result alias using [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorKind {
    Io,
    BudgetExceeded,
    Format,
    UnsupportedCodec,
    InvalidInput,
}

/// Failure produced while encoding, decoding, validating, or converting TopoBuf data.
#[must_use = "errors should be propagated or inspected"]
pub struct Error {
    kind: ErrorKind,
    message: String,
    source: Option<Box<dyn StdError + Send + Sync + 'static>>,
}

impl Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            source: None,
        }
    }

    fn with_source(
        kind: ErrorKind,
        message: impl Into<String>,
        source: impl StdError + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }

    pub(crate) fn format(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Format, message)
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidInput, message)
    }

    pub(crate) fn budget(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::BudgetExceeded, message)
    }

    pub(crate) fn unsupported_codec(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::UnsupportedCodec, message)
    }

    pub(crate) fn wrap(self, context: impl Into<String>) -> Self {
        Self {
            kind: self.kind,
            message: context.into(),
            source: Some(Box::new(self)),
        }
    }

    /// Returns `true` when the failure came from underlying byte I/O.
    #[must_use]
    pub fn is_io(&self) -> bool {
        self.kind == ErrorKind::Io
    }

    /// Returns `true` when an input or output exceeded a configured [`crate::Limits`] budget.
    #[must_use]
    pub fn is_budget_exceeded(&self) -> bool {
        self.kind == ErrorKind::BudgetExceeded
    }

    /// Returns `true` when a binary frame, index, header, or protobuf payload is malformed.
    #[must_use]
    pub fn is_format(&self) -> bool {
        self.kind == ErrorKind::Format
    }

    /// Returns `true` when a compression codec is unknown or unavailable on this target.
    #[must_use]
    pub fn is_unsupported_codec(&self) -> bool {
        self.kind == ErrorKind::UnsupportedCodec
    }

    /// Returns `true` when caller-supplied data, options, or geometry violated invariants.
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

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::with_source(ErrorKind::Io, "I/O error", source)
    }
}

impl From<prost::DecodeError> for Error {
    fn from(source: prost::DecodeError) -> Self {
        Self::with_source(ErrorKind::Format, "protobuf decode failed", source)
    }
}

impl From<serde_json::Error> for Error {
    fn from(source: serde_json::Error) -> Self {
        Self::with_source(ErrorKind::InvalidInput, "JSON error", source)
    }
}

impl From<TryFromIntError> for Error {
    fn from(source: TryFromIntError) -> Self {
        Self::with_source(ErrorKind::InvalidInput, "integer out of range", source)
    }
}

impl From<TryReserveError> for Error {
    fn from(source: TryReserveError) -> Self {
        Self::with_source(ErrorKind::BudgetExceeded, "allocation failed", source)
    }
}

impl From<hex::FromHexError> for Error {
    fn from(source: hex::FromHexError) -> Self {
        Self::with_source(ErrorKind::InvalidInput, "invalid hex input", source)
    }
}

impl From<ParseIntError> for Error {
    fn from(source: ParseIntError) -> Self {
        Self::with_source(ErrorKind::InvalidInput, "invalid integer", source)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync + 'static>() {}

    #[test]
    fn error_is_send_sync() {
        assert_send_sync::<Error>();
    }

    #[test]
    fn context_preserves_error_kind() {
        let e = Error::budget("too large").wrap("while encoding chunk");
        assert!(e.is_budget_exceeded());
        assert!(!e.is_io());
        assert!(e.source().is_some());
    }
}
