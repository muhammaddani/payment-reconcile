use crate::input::Result;

pub fn currency_and_scale(value: &str) -> Result<(String, usize)> {
    let currency = value.to_ascii_uppercase();
    let scale = match currency.as_str() {
        "EUR" | "GBP" | "IDR" | "MYR" | "PHP" | "SGD" | "THB" | "USD" => 2,
        "JPY" | "KRW" | "VND" => 0,
        _ => return Err(format!("unsupported payout currency '{currency}'").into()),
    };
    Ok((currency, scale))
}

pub fn decimal_minor(value: &str, scale: usize, name: &str) -> Result<i128> {
    let error =
        || format!("{name} must be an exact decimal amount with at most {scale} fractional places");
    let (sign, digits) = match value.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, value.strip_prefix('+').unwrap_or(value)),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((_, "")) => return Err(error().into()),
        Some(parts) => parts,
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(error().into());
    }
    let fraction = fraction.trim_end_matches('0');
    if fraction.len() > scale {
        return Err(error().into());
    }
    let whole = whole.parse::<u64>().map_err(|_| error())?;
    let fraction_value = fraction
        .bytes()
        .fold(0_i128, |sum, digit| sum * 10 + i128::from(digit - b'0'));
    let factor = 10_i128.pow(scale as u32);
    let fraction_factor = 10_i128.pow((scale - fraction.len()) as u32);
    Ok(sign * (i128::from(whole) * factor + fraction_value * fraction_factor))
}
