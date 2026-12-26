mod providers;

use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

use clap::ValueEnum;
use csv::Writer;
use serde::{Deserialize, Serialize};

use crate::{
    bank::{BankReference, Profile, ReferenceIssue},
    input::{Result, Source, read_minor_rows},
};

use providers::Payout;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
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

struct ReviewDeposit {
    record: u64,
    reason: ReferenceIssue,
    amount_minor: u64,
    currency: String,
}

pub fn run(
    format: PayoutFormat,
    provider: Source<'_, impl Read>,
    bank: Source<'_, impl Read>,
    profile: Option<&Profile>,
    output: impl Write,
) -> Result<bool> {
    let payouts = match format {
        PayoutFormat::XenditBalance => providers::xendit_balance(provider.data),
        PayoutFormat::StripeItemized => providers::stripe_itemized(provider.data),
    }
    .map_err(|error| format!("provider report ({}): {error}", provider.path.display()))?;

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

    let mut accept = |reference: &str, amount_minor, currency: &str| {
        let entry = references.entry(reference.to_owned()).or_default();
        entry.deposit = (entry.bank_records == 0).then(|| Deposit {
            amount_minor,
            currency: currency.to_owned(),
        });
        entry.bank_records += 1;
    };
    let mut review = Vec::new();
    match profile {
        Some(profile) => {
            profile.read_deposits(
                bank.data,
                |reference, amount_minor, currency| match reference {
                    BankReference::Known(reference) => accept(reference, amount_minor, currency),
                    BankReference::Review { record, reason } => review.push(ReviewDeposit {
                        record,
                        reason,
                        amount_minor,
                        currency: currency.to_owned(),
                    }),
                },
            )
        }
        None => read_minor_rows(bank.data, accept),
    }
    .map_err(|error| format!("bank deposits ({}): {error}", bank.path.display()))?;

    write_report(references, review, output)
        .map_err(|error| format!("writing payout report: {error}").into())
}

fn write_report(
    references: BTreeMap<String, Reference>,
    review: Vec<ReviewDeposit>,
    output: impl Write,
) -> Result<bool> {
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

    let mut has_issues = !review.is_empty();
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
    for entry in review {
        report.write_record([
            &format!("bank-record:{}", entry.record),
            "",
            entry.reason.status(),
            "0",
            "1",
            "",
            &entry.currency,
            "",
            &entry.amount_minor.to_string(),
            "",
        ])?;
    }
    report.flush()?;
    Ok(has_issues)
}
