use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

use csv::Writer;

use crate::input::{Result, Source, read_minor_rows};

type Ledger = BTreeMap<String, Reference>;

#[derive(Default)]
struct Reference {
    invoices: Transactions,
    settlements: Transactions,
}

#[derive(Default)]
struct Transactions {
    count: usize,
    single: Option<Transaction>,
}

impl Transactions {
    fn insert(&mut self, transaction: Transaction) {
        self.single = (self.count == 0).then_some(transaction);
        self.count += 1;
    }
}

struct Transaction {
    amount_minor: u64,
    currency: String,
}

pub fn run(
    invoices: Source<'_, impl Read>,
    settlements: Source<'_, impl Read>,
    output: impl Write,
) -> Result<bool> {
    let mut ledger = Ledger::new();
    read_input(invoices.data, &mut ledger, |reference| {
        &mut reference.invoices
    })
    .map_err(|error| format!("invoices ({}): {error}", invoices.path.display()))?;
    read_input(settlements.data, &mut ledger, |reference| {
        &mut reference.settlements
    })
    .map_err(|error| format!("settlements ({}): {error}", settlements.path.display()))?;
    write_report(&ledger, output).map_err(|error| format!("writing report: {error}").into())
}

fn read_input(
    source: impl Read,
    ledger: &mut Ledger,
    side: fn(&mut Reference) -> &mut Transactions,
) -> Result<()> {
    read_minor_rows(source, |reference, amount_minor, currency| {
        let entry = ledger.entry(reference.to_owned()).or_default();
        side(entry).insert(Transaction {
            amount_minor,
            currency: currency.to_owned(),
        });
    })
}

fn write_report(ledger: &Ledger, output: impl Write) -> Result<bool> {
    let mut report = Writer::from_writer(output);
    report.write_record([
        "reference",
        "status",
        "invoice_count",
        "settlement_count",
        "invoice_amount_minor",
        "invoice_currency",
        "settlement_amount_minor",
        "settlement_currency",
        "delta_minor",
    ])?;

    let mut has_issues = false;
    for (reference, entry) in ledger {
        let invoice = entry.invoices.single.as_ref();
        let settlement = entry.settlements.single.as_ref();
        let (status, delta) = if entry.invoices.count > 1 || entry.settlements.count > 1 {
            ("duplicate_reference", None)
        } else {
            match (invoice, settlement) {
                (Some(invoice), Some(settlement)) if invoice.currency == settlement.currency => {
                    let delta =
                        i128::from(settlement.amount_minor) - i128::from(invoice.amount_minor);
                    let status = if delta == 0 {
                        "matched"
                    } else {
                        "amount_mismatch"
                    };
                    (status, Some(delta))
                }
                (Some(_), Some(_)) => ("currency_mismatch", None),
                (Some(_), None) => ("missing_settlement", None),
                (None, Some(_)) => ("missing_invoice", None),
                (None, None) => unreachable!("the ledger only contains observed references"),
            }
        };

        has_issues |= status != "matched";
        let invoice_values = report_values(invoice);
        let settlement_values = report_values(settlement);
        report.write_record([
            reference,
            status,
            &entry.invoices.count.to_string(),
            &entry.settlements.count.to_string(),
            &invoice_values.0,
            invoice_values.1,
            &settlement_values.0,
            settlement_values.1,
            &delta.map(|value| value.to_string()).unwrap_or_default(),
        ])?;
    }

    report.flush()?;
    Ok(has_issues)
}

fn report_values(transaction: Option<&Transaction>) -> (String, &str) {
    transaction
        .map(|entry| (entry.amount_minor.to_string(), entry.currency.as_str()))
        .unwrap_or_default()
}
