//! Reject silent decimal precision loss in JSON numeric attributes.
use crate::Result;
use crate::error::{ResultExt, ensure};
use serde_json::Value;

// Normalize decimal value without expanding arbitrarily large exponents.
fn decimal(text: &str) -> Result<(bool, String, i64)> {
    let (negative, text) = text.strip_prefix('-').map_or((false, text), |s| (true, s));
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let exponent: i64 = exponent
        .parse()
        .context("decimal exponent outside supported range")?;
    let fractional = mantissa.split_once('.').map_or(0, |(_, f)| f.len());
    let mut digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    ensure!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "invalid numeric attribute"
    );
    digits = digits.trim_start_matches('0').to_owned();
    if digits.is_empty() {
        return Ok((negative, "0".into(), 0));
    }
    let trailing = digits.len() - digits.trim_end_matches('0').len();
    digits.truncate(digits.len() - trailing);
    let power = exponent
        .checked_sub(i64::try_from(fractional)?)
        .and_then(|v| v.checked_add(trailing as i64))
        .context("decimal exponent overflow")?;
    Ok((negative, digits, power))
}

pub fn float64(value: &Value) -> Result<f64> {
    let n = value.as_number().context("expected numeric attribute")?;
    let f = n
        .as_f64()
        .context("attribute cannot be represented by Float64")?;
    ensure!(f.is_finite(), "non-finite attribute");
    let canonical = serde_json::Number::from_f64(f).context("non-finite attribute")?;
    ensure!(
        decimal(&n.to_string())? == decimal(&canonical.to_string())?,
        "numeric attribute would lose decimal precision; supply a decimal string or an exact supported integer"
    );
    Ok(f)
}

pub fn float32(value: &Value) -> Result<f32> {
    let f = float64(value)?;
    let narrow = f as f32;
    ensure!(narrow.is_finite(), "Float32 attribute overflow");
    let canonical = Value::from(narrow);
    ensure!(
        f.to_bits() == f64::from(narrow).to_bits()
            || decimal(&value.to_string())? == decimal(&canonical.to_string())?
            || decimal(&value.to_string())? == decimal(&narrow.to_string())?,
        "attribute would lose precision when converted to Float32"
    );
    Ok(narrow)
}
