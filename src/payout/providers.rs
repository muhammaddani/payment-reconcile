use std::{
    collections::{BTreeMap, HashSet, btree_map::Entry},
    io::Read,
};

use csv::StringRecord;

use crate::{
    input::{Result, column, number, reader},
    money::{currency_and_scale, decimal_minor},
};

pub(super) struct Payout {
    pub id: String,
    pub reference: String,
    pub currency: String,
    pub amount_minor: i128,
    pub source_records: usize,
}

struct StripeColumns {
    id: usize,
    reference: usize,
    transaction: usize,
    currency: usize,
    gross: usize,
    fee: usize,
    net: usize,
}

impl StripeColumns {
    fn from_headers(headers: &StringRecord) -> Result<Self> {
        Ok(Self {
            id: column(headers, "automatic_payout_id")?,
            reference: column(headers, "payout_reference_token")?,
            transaction: column(headers, "balance_transaction_id")?,
            currency: column(headers, "currency")?,
            gross: column(headers, "gross")?,
            fee: column(headers, "fee")?,
            net: column(headers, "net")?,
        })
    }
}

pub(super) fn stripe_itemized(input: impl Read) -> Result<Vec<Payout>> {
    let mut source = reader(input);
    let columns = StripeColumns::from_headers(source.headers()?)?;
    let mut transaction_ids = HashSet::new();
    let mut payouts = BTreeMap::new();
    let mut record = StringRecord::new();

    while source.read_record(&mut record)? {
        let result = add_stripe_record(&columns, &record, &mut transaction_ids, &mut payouts);
        result.map_err(|error| format!("record {}: {error}", number(&record)))?;
    }

    Ok(payouts.into_values().collect())
}

fn add_stripe_record(
    columns: &StripeColumns,
    record: &StringRecord,
    transaction_ids: &mut HashSet<String>,
    payouts: &mut BTreeMap<String, Payout>,
) -> Result<()> {
    let id = required(record, columns.id, "automatic_payout_id")?;
    let reference = required(record, columns.reference, "payout_reference_token")?;
    let transaction = required(record, columns.transaction, "balance_transaction_id")?;
    if !transaction_ids.insert(transaction.to_owned()) {
        return Err("duplicate balance_transaction_id".into());
    }

    let (currency, scale) = currency_and_scale(&record[columns.currency])?;
    let gross = minor_units(&record[columns.gross], scale, "gross")?;
    let fee = minor_units(&record[columns.fee], scale, "fee")?;
    let net = minor_units(&record[columns.net], scale, "net")?;
    if i128::from(gross) - i128::from(fee) != i128::from(net) {
        return Err("gross minus fee differs from net".into());
    }

    match payouts.entry(id.to_owned()) {
        Entry::Vacant(entry) => {
            entry.insert(Payout {
                id: id.to_owned(),
                reference: reference.to_owned(),
                currency,
                amount_minor: i128::from(net),
                source_records: 1,
            });
        }
        Entry::Occupied(mut entry) => {
            let payout = entry.get_mut();
            if payout.reference != reference || payout.currency != currency {
                return Err("a payout ID appears with different references or currencies".into());
            }
            payout.amount_minor += i128::from(net);
            payout.source_records += 1;
        }
    }

    Ok(())
}

struct XenditColumns {
    id: usize,
    reference: usize,
    transaction_type: usize,
    line_type: usize,
    direction: usize,
    currency: usize,
    amount: usize,
}

impl XenditColumns {
    fn from_headers(headers: &StringRecord) -> Result<Self> {
        Ok(Self {
            id: column(headers, "Transaction ID")?,
            reference: column(headers, "Reference")?,
            transaction_type: column(headers, "Transaction Type")?,
            line_type: column(headers, "Line Type")?,
            direction: column(headers, "Debit or Credit")?,
            currency: column(headers, "Currency")?,
            amount: column(headers, "Amount")?,
        })
    }
}

pub(super) fn xendit_balance(input: impl Read) -> Result<Vec<Payout>> {
    let mut source = reader(input);
    let columns = XenditColumns::from_headers(source.headers()?)?;
    let mut withdrawal_ids = HashSet::new();
    let mut payouts = Vec::new();
    let mut record = StringRecord::new();

    while source.read_record(&mut record)? {
        if &record[columns.transaction_type] != "WITHDRAWAL" {
            continue;
        }
        match &record[columns.line_type] {
            "FEE" | "VAT" | "FEE_REVERSAL" | "VAT_REVERSAL" => continue,
            "TRANSACTION" if &record[columns.direction] == "DEBIT" => {}
            _ => {
                return Err(format!(
                    "record {}: withdrawal reversal or unsupported withdrawal entry requires review",
                    number(&record)
                )
                .into());
            }
        }
        let payout = xendit_withdrawal(&columns, &record)
            .map_err(|error| format!("record {}: {error}", number(&record)))?;
        if !withdrawal_ids.insert(payout.id.clone()) {
            return Err(format!(
                "record {}: duplicate withdrawal Transaction ID",
                number(&record)
            )
            .into());
        }
        payouts.push(payout);
    }

    Ok(payouts)
}

fn xendit_withdrawal(columns: &XenditColumns, record: &StringRecord) -> Result<Payout> {
    let (currency, scale) = currency_and_scale(&record[columns.currency])?;
    let amount = minor_units(&record[columns.amount], scale, "Amount")?;
    Ok(Payout {
        id: required(record, columns.id, "Transaction ID")?.to_owned(),
        reference: required(record, columns.reference, "Reference")?.to_owned(),
        currency,
        amount_minor: i128::from(amount).abs(),
        source_records: 1,
    })
}

fn required<'a>(record: &'a StringRecord, index: usize, name: &str) -> Result<&'a str> {
    let value = &record[index];
    if value.is_empty() {
        return Err(format!("{name} is empty").into());
    }
    Ok(value)
}

fn minor_units(value: &str, scale: usize, name: &str) -> Result<i64> {
    i64::try_from(decimal_minor(value, scale, name)?)
        .map_err(|_| format!("{name} must fit in a signed 64-bit count of minor units").into())
}

#[cfg(test)]
mod tests {
    use super::minor_units;

    #[test]
    fn decimals_are_converted_exactly_without_rounding() {
        assert_eq!(minor_units("13250.25", 2, "Amount").unwrap(), 1325025);
        assert_eq!(minor_units("-10.5", 2, "net").unwrap(), -1050);
        assert_eq!(minor_units("100.00", 0, "net").unwrap(), 100);
        assert!(minor_units("1.001", 2, "net").is_err());
        assert!(minor_units("100.01", 0, "net").is_err());
        assert!(minor_units("1e2", 2, "net").is_err());
        assert!(minor_units("18446744073709551615", 2, "net").is_err());
    }
}
