use std::{collections::BTreeMap, error::Error, fs::File, io::Write, path::Path};

use csv::{ReaderBuilder, StringRecord, Trim, Writer};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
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

struct Columns {
    reference: usize,
    amount_minor: usize,
    currency: usize,
}

impl Columns {
    fn from_headers(headers: &StringRecord) -> Result<Self> {
        Ok(Self {
            reference: Self::index(headers, "reference")?,
            amount_minor: Self::index(headers, "amount_minor")?,
            currency: Self::index(headers, "currency")?,
        })
    }

    fn index(headers: &StringRecord, name: &str) -> Result<usize> {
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
}

pub fn run(invoices: &Path, settlements: &Path, output: impl Write) -> Result<bool> {
    let mut ledger = Ledger::new();
    read_input(invoices, &mut ledger, |reference| &mut reference.invoices)
        .map_err(|error| format!("invoices ({}): {error}", invoices.display()))?;
    read_input(settlements, &mut ledger, |reference| {
        &mut reference.settlements
    })
    .map_err(|error| format!("settlements ({}): {error}", settlements.display()))?;
    write_report(&ledger, output).map_err(|error| format!("writing report: {error}").into())
}

fn read_input(
    path: &Path,
    ledger: &mut Ledger,
    side: fn(&mut Reference) -> &mut Transactions,
) -> Result<()> {
    let mut reader = ReaderBuilder::new()
        .trim(Trim::All)
        .from_reader(File::open(path)?);
    let columns = Columns::from_headers(reader.headers()?)?;
    let mut record = StringRecord::new();

    while reader.read_record(&mut record)? {
        let record_number = record
            .position()
            .expect("CSV records carry a source position")
            .record()
            + 1;
        let reference = &record[columns.reference];
        if reference.is_empty() {
            return Err(format!("record {record_number}: reference is empty").into());
        }

        let amount = &record[columns.amount_minor];
        let amount_minor = amount
            .parse::<u64>()
            .ok()
            .filter(|_| amount.bytes().all(|byte| byte.is_ascii_digit()))
            .ok_or_else(|| {
                format!(
                    "record {record_number}: amount_minor must be a nonnegative integer that fits in 64 bits"
                )
            })?;

        let currency = &record[columns.currency];
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err(format!(
                "record {record_number}: currency must contain three uppercase ASCII letters"
            )
            .into());
        }

        let entry = ledger.entry(reference.to_owned()).or_default();
        side(entry).insert(Transaction {
            amount_minor,
            currency: currency.to_owned(),
        });
    }

    Ok(())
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
