//! Recoverable resource-limit checks.
use crate::{Error, Result};

pub(crate) fn require(condition: bool, reason: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::budget(reason))
    }
}

pub(crate) fn exceeded(error: &Error) -> bool {
    error.is_budget_exceeded()
}
