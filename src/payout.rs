mod providers;

use std::{collections::BTreeMap, io::Write, path::Path};

use clap::ValueEnum;
use csv::Writer;

use crate::input::{Result, read_minor_rows};

use providers::Payout;

#[derive(Clone, Copy, ValueEnum)]
pub enum PayoutFormat {
    /// Withdrawal principal rows from the Xendit Balance Report.
    XenditBalance,
    /// Itemized automatic payouts with the bank reference token column.
    StripeItemized,
}

#[derive(Default)]
struct Reference {
    payout: Option<Payout>,
    deposit: Option<Deposit>,
    bank_records: usize,
}

struct Deposit {
    amount_minor: u64,
    currency: String,
}

pub fn run(format: PayoutFormat, provider: &Path, bank: &Path, output: impl Write) -> Result<bool> {
    let payouts = match format {
        PayoutFormat::XenditBalance => providers::xendit_balance(provider),
        PayoutFormat::StripeItemized => providers::stripe_itemized(provider),
    }
    .map_err(|error| format!("provider report ({}): {error}", provider.display()))?;

    let mut references = BTreeMap::<String, Reference>::new();
    for payout in payouts {
        let reference = payout.reference.clone();
        if payout.amount_minor <= 0 {
            return Err("provider payout total must be positive".into());
        }
        if references
            .entry(reference)
            .or_default()
            .payout
            .replace(payout)
            .is_some()
        {
            return Err("more than one provider payout uses the same bank reference".into());
        }
    }

    read_minor_rows(bank, |reference, amount_minor, currency| {
        let entry = references.entry(reference.to_owned()).or_default();
        entry.deposit = (entry.bank_records == 0).then(|| Deposit {
            amount_minor,
            currency: currency.to_owned(),
        });
        entry.bank_records += 1;
    })
    .map_err(|error| format!("bank deposits ({}): {error}", bank.display()))?;

    write_report(references, output)
        .map_err(|error| format!("writing payout report: {error}").into())
}

fn write_report(references: BTreeMap<String, Reference>, output: impl Write) -> Result<bool> {
    let mut report = Writer::from_writer(output);
    report.write_record([
        "reference",
        "provider_payout_id",
        "status",
        "provider_records",
        "bank_records",
        "provider_currency",
        "bank_currency",
        "expected_minor",
        "received_minor",
        "delta_minor",
    ])?;

    let mut has_issues = false;
    for (reference, entry) in references {
        let payout = entry.payout.as_ref();
        let deposit = entry.deposit.as_ref();
        let (status, delta) = if entry.bank_records > 1 {
            ("duplicate_bank_reference", None)
        } else {
            match (payout, deposit) {
                (Some(payout), Some(deposit)) if payout.currency == deposit.currency => {
                    let delta = i128::from(deposit.amount_minor) - payout.amount_minor;
                    let status = if delta == 0 {
                        "matched"
                    } else {
                        "amount_mismatch"
                    };
                    (status, Some(delta))
                }
                (Some(_), Some(_)) => ("currency_mismatch", None),
                (Some(_), None) => ("missing_deposit", None),
                (None, Some(_)) => ("missing_payout", None),
                (None, None) => unreachable!("a reference has a payout or bank deposit"),
            }
        };
        has_issues |= status != "matched";
        report.write_record([
            reference.as_str(),
            payout.map_or("", |entry| entry.id.as_str()),
            status,
            &payout.map_or(0, |entry| entry.source_records).to_string(),
            &entry.bank_records.to_string(),
            payout.map_or("", |entry| entry.currency.as_str()),
            deposit.map_or("", |entry| entry.currency.as_str()),
            &payout
                .map(|entry| entry.amount_minor.to_string())
                .unwrap_or_default(),
            &deposit
                .map(|entry| entry.amount_minor.to_string())
                .unwrap_or_default(),
            &delta.map(|value| value.to_string()).unwrap_or_default(),
        ])?;
    }
    report.flush()?;
    Ok(has_issues)
}
