use std::io::Read;

use csv::StringRecord;
use regex::Regex;
use serde::Deserialize;

use crate::{
    input::{Result, column, number, reader_with_delimiter, unsigned_minor},
    money,
};

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
enum Delimiter {
    #[default]
    Comma,
    Semicolon,
    Tab,
}

impl Delimiter {
    fn byte(&self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum AmountFormat {
    MinorUnits,
    DecimalPoint,
    DecimalComma,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Direction {
    column: String,
    credit: String,
    debit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default)]
    delimiter: Delimiter,
    reference_column: String,
    reference_pattern: Option<String>,
    amount_column: String,
    currency: String,
    amount_format: AmountFormat,
    #[serde(default)]
    grouped: bool,
    direction: Option<Direction>,
}

pub enum BankReference<'a> {
    Known(&'a str),
    Review { record: u64, reason: ReferenceIssue },
}

pub enum ReferenceIssue {
    Missing,
    Ambiguous,
}

impl ReferenceIssue {
    pub fn status(self) -> &'static str {
        match self {
            Self::Missing => "missing_bank_reference",
            Self::Ambiguous => "ambiguous_bank_reference",
        }
    }
}

impl Profile {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let profile: Self = serde_json::from_slice(bytes)?;
        if profile.reference_column.trim().is_empty()
            || profile.amount_column.trim().is_empty()
            || profile.reference_column == profile.amount_column
        {
            return Err(
                "reference_column and amount_column must be distinct nonempty names".into(),
            );
        }
        if profile.grouped && matches!(profile.amount_format, AmountFormat::MinorUnits) {
            return Err("grouped amounts require decimal-point or decimal-comma".into());
        }
        if profile
            .reference_pattern
            .as_deref()
            .is_some_and(|pattern| pattern.trim().is_empty())
        {
            return Err("reference_pattern must be nonempty when supplied".into());
        }
        if profile.direction.as_ref().is_some_and(|direction| {
            direction.column.trim().is_empty()
                || direction.column == profile.reference_column
                || direction.column == profile.amount_column
                || direction.credit.trim().is_empty()
                || direction.debit.trim().is_empty()
                || direction.credit == direction.debit
        }) {
            return Err(
                "direction needs a separate column and distinct nonempty credit and debit values"
                    .into(),
            );
        }
        money::currency_and_scale(&profile.currency)?;
        Ok(profile)
    }

    pub fn read_deposits(
        &self,
        source: impl Read,
        mut accept: impl FnMut(BankReference<'_>, u64, &str),
    ) -> Result<()> {
        let pattern = self
            .reference_pattern
            .as_deref()
            .map(|pattern| Regex::new(&format!(r"\A(?:{pattern})\z")))
            .transpose()
            .map_err(|error| format!("invalid reference_pattern: {error}"))?;
        let mut reader = reader_with_delimiter(source, self.delimiter.byte());
        let headers = reader.headers()?;
        let reference_column = column(headers, &self.reference_column)?;
        let amount_column = column(headers, &self.amount_column)?;
        let direction = self
            .direction
            .as_ref()
            .map(|rule| column(headers, &rule.column).map(|index| (index, rule)))
            .transpose()?;
        let (currency, scale) = money::currency_and_scale(&self.currency)?;
        let mut record = StringRecord::new();

        while reader.read_record(&mut record)? {
            let record_number = number(&record);
            if let Some((index, rule)) = direction {
                match &record[index] {
                    value if value == rule.debit => continue,
                    value if value == rule.credit => {}
                    _ => {
                        return Err(format!(
                            "record {record_number}: unknown bank direction value"
                        )
                        .into());
                    }
                }
            }

            let reference =
                bank_reference(&record[reference_column], pattern.as_ref(), record_number)?;
            let amount = self
                .amount_minor(&record[amount_column], scale)
                .map_err(|error| format!("record {record_number}: {error}"))?;
            accept(reference, amount, &currency);
        }

        Ok(())
    }

    fn amount_minor(&self, value: &str, scale: usize) -> Result<u64> {
        let (decimal_separator, group_separator) = match self.amount_format {
            AmountFormat::MinorUnits => return unsigned_minor(value),
            AmountFormat::DecimalPoint => ('.', ','),
            AmountFormat::DecimalComma => (',', '.'),
        };

        let (whole, fraction) = value
            .split_once(decimal_separator)
            .map_or((value, None), |(whole, fraction)| (whole, Some(fraction)));
        if fraction.is_some_and(|part| !part.bytes().all(|byte| byte.is_ascii_digit())) {
            return Err("invalid bank decimal places".into());
        }
        let mut whole = whole.to_owned();
        if whole.contains(group_separator) {
            let mut groups = whole.split(group_separator);
            let first = groups.next().unwrap_or_default();
            if !self.grouped
                || first.is_empty()
                || first.len() > 3
                || !groups.all(|group| {
                    group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit())
                })
                || !first.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err("invalid bank amount grouping".into());
            }
            whole.retain(|character| character != group_separator);
        }
        if let Some(fraction) = fraction {
            whole.push('.');
            whole.push_str(fraction);
        }
        let amount = money::decimal_minor(&whole, scale, "bank amount")?;
        u64::try_from(amount)
            .map_err(|_| "bank deposit amount must be a nonnegative 64-bit integer".into())
    }
}

fn bank_reference<'a>(
    value: &'a str,
    pattern: Option<&Regex>,
    record: u64,
) -> Result<BankReference<'a>> {
    let Some(pattern) = pattern else {
        return if value.is_empty() {
            Err(format!("record {record}: bank reference is empty").into())
        } else {
            Ok(BankReference::Known(value))
        };
    };

    let mut candidates = value
        .split(|character: char| !(character.is_alphanumeric() || matches!(character, '-' | '_')))
        .filter(|token| {
            !token.is_empty()
                && pattern
                    .find(token)
                    .is_some_and(|matched| matched.as_str() == *token)
        });
    let reason = match candidates.next() {
        Some(reference) if candidates.any(|candidate| candidate != reference) => {
            ReferenceIssue::Ambiguous
        }
        Some(reference) => return Ok(BankReference::Known(reference)),
        None => ReferenceIssue::Missing,
    };
    Ok(BankReference::Review { record, reason })
}
