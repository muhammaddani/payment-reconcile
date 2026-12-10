use std::{error::Error, fs::File, path::Path};

use csv::{Reader, ReaderBuilder, StringRecord, Trim};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn reader(path: &Path) -> Result<Reader<File>> {
    Ok(ReaderBuilder::new().trim(Trim::All).from_path(path)?)
}

pub fn column(headers: &StringRecord, name: &str) -> Result<usize> {
    let mut matches = headers
        .iter()
        .enumerate()
        .filter(|(_, header)| *header == name);
    let (index, _) = matches
        .next()
        .ok_or_else(|| format!("missing column '{name}'"))?;
    if matches.next().is_some() {
        return Err(format!("repeated column '{name}'").into());
    }
    Ok(index)
}

pub fn number(record: &StringRecord) -> u64 {
    record
        .position()
        .expect("CSV records carry a source position")
        .record()
        + 1
}

pub fn read_minor_rows(path: &Path, mut accept: impl FnMut(&str, u64, &str)) -> Result<()> {
    let mut reader = reader(path)?;
    let headers = reader.headers()?;
    let reference_column = column(headers, "reference")?;
    let amount_column = column(headers, "amount_minor")?;
    let currency_column = column(headers, "currency")?;
    let mut record = StringRecord::new();

    while reader.read_record(&mut record)? {
        let record_number = number(&record);
        let reference = &record[reference_column];
        if reference.is_empty() {
            return Err(format!("record {record_number}: reference is empty").into());
        }

        let amount = &record[amount_column];
        let amount_minor = amount
            .parse::<u64>()
            .ok()
            .filter(|_| amount.bytes().all(|byte| byte.is_ascii_digit()))
            .ok_or_else(|| {
                format!(
                    "record {record_number}: amount_minor must be a nonnegative integer that fits in 64 bits"
                )
            })?;
        let currency = &record[currency_column];
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err(format!(
                "record {record_number}: currency must contain three uppercase ASCII letters"
            )
            .into());
        }

        accept(reference, amount_minor, currency);
    }

    Ok(())
}
