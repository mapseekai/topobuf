//! Typed, recoverable resource-limit failures.
use crate::Result;
use std::{error::Error, fmt};

#[derive(Debug)]
pub struct BudgetExceeded(pub &'static str);
impl fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl Error for BudgetExceeded {}

pub fn require(condition: bool, reason: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(BudgetExceeded(reason).into())
    }
}

pub(crate) fn exceeded(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<BudgetExceeded>())
}
