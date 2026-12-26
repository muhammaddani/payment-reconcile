# Payment Reconcile

A Rust CLI for reconciling invoices with settlement exports and provider payouts
with bank deposits. It produces a CSV with exact amounts, matched references,
and exceptions to review. It processes the files locally.

## Quick start

Download the Windows or Linux x86-64 binary from
[GitHub Releases](https://github.com/muhammaddani/payment-reconcile/releases/latest).
On Linux, give the downloaded binary execute permission with `chmod +x` before
running it.

Build and run with stable Rust from this directory.

```sh
cargo build --locked --release
cargo run --locked --release -- examples/invoices.csv examples/settlements.csv
```

Compare the result with [the expected report](examples/expected-report.csv). The
executable is under `target/release/` after building. The GitHub Actions workflow
also builds and uploads Windows and Linux x86-64 binaries.

The following command writes a report to a separate file and exits with code 1
if there are discrepancies.

```sh
cargo run --locked --release -- examples/invoices.csv examples/settlements.csv --fail-on-issues > report.csv
```

## Reconcile provider payouts against bank deposits

Both payout formats are available in `v0.2.0` and later. The bank profile and
evidence options require `v1.0.0`. These examples use synthetic records with
the providers' documented column names.

```sh
cargo run --locked --release -- --payout-format xendit-balance examples/payouts/xendit-balance.csv examples/payouts/xendit-bank.csv
cargo run --locked --release -- --payout-format stripe-itemized examples/payouts/stripe-itemized.csv examples/payouts/stripe-bank.csv
```

Compare with the [Xendit report](examples/payouts/expected-xendit.csv) and the
[Stripe report](examples/payouts/expected-stripe.csv). Both modes take the
provider report first and a normalized bank CSV second. The bank CSV uses
`reference,amount_minor,currency` and contains deposit credits for one provider
and receiving account in the period being reconciled.

| Format | Provider export | Bank CSV `reference` |
| --- | --- | --- |
| `xendit-balance` | [Xendit Balance Report CSV](https://docs.xendit.co/v1/docs/balance-report) with `Transaction ID`, `Transaction Type`, `Line Type`, `Debit or Credit`, `Reference`, `Currency`, and `Amount`. The CLI uses withdrawal principal debits and rejects withdrawal reversals that need review. | The confirmed withdrawal reference corresponding to the report's `Reference` field. |
| `stripe-itemized` | [Stripe itemized automatic payout report](https://docs.stripe.com/reports/payout-reconciliation) with `automatic_payout_id`, `balance_transaction_id`, `currency`, `gross`, `fee`, `net`, and the optional export column `payout_reference_token` included. The CLI validates each net amount and sums signed rows by payout ID, including refunds and fees. | The payout's `payout_reference_token` from the bank statement. |

Use a confirmed reference from the bank export or a mapping you have verified.
The CLI matches exact references and verifies the currency and amount, so dates
and coincidental equal amounts are excluded as matching signals. Use separate
review workflows for manual Stripe payouts, reversals, or split bank deposits.

Provider amounts are converted from major units into exact integer minor units.
For example, IDR `125000` becomes `12500000`, USD `119.80` becomes `11980`,
and JPY `490` stays `490`. The payout adapters support EUR, GBP, IDR, JPY, KRW,
MYR, PHP, SGD, THB, USD, and VND.

The report gives the provider ID, source record count, bank record count, and
amounts and currencies on each side. It flags missing payouts or deposits,
duplicate bank references, and amount or currency mismatches. `delta_minor` is
the bank deposit minus the expected payout when there is one deposit and the
currencies agree. Invalid exports, duplicate provider records, and conflicting
payout references fail before writing a report. Use `--fail-on-issues` to return
exit code 1 when the report contains exceptions.

## Import a bank statement

Use `--bank-profile` to read a bank export that uses its own column names,
delimiter, and amount formatting. The [example profile](examples/payouts/xendit-bank-profile.json)
maps a semicolon-delimited IDR statement with amounts such as `125.000,00`.

```sh
cargo run --locked --release -- --payout-format xendit-balance examples/payouts/xendit-balance.csv examples/payouts/xendit-bank-statement.csv --bank-profile examples/payouts/xendit-bank-profile.json --fail-on-issues
```

| Profile key | Meaning |
| --- | --- |
| `reference_column` | Header containing the confirmed payout reference. |
| `reference_pattern` | Optional regular expression for a complete reference token when the column contains a memo. For example, `XDT-[0-9]+` selects references like `XDT-100`. |
| `amount_column` | Header containing the numeric deposit amount. |
| `currency` | Fixed currency for this bank account. Use the supported payout currencies listed above. |
| `amount_format` | `minor-units`, `decimal-point`, or `decimal-comma`. Conversion uses integer arithmetic with no rounding. |
| `delimiter` | `comma` by default, or `semicolon` or `tab`. |
| `grouped` | Optional `true` to allow correctly grouped thousands in a decimal format. |
| `direction` | Optional object with `column`, `credit`, and `debit`. It selects credit rows, skips known debit rows, and rejects unrecognized values. Without it, the supplied CSV should contain deposit credits only. |

The profile supplies the account currency. Reconcile separate statements for
different accounts or currencies. Column names, references, and direction values
are case-sensitive after CSV fields are trimmed.

The [memo example](examples/payouts/xendit-bank-memo-profile.json) extracts
`XDT-100` from `TRANSFER (XDT-100)`. A token consists of letters, digits,
hyphens, and underscores. The pattern must match the complete token.
A repeated occurrence of the same reference counts once. With a pattern
configured, a credit with zero or multiple distinct candidates is appended to
the report as `missing_bank_reference` or `ambiguous_bank_reference`. The
`bank-record:<n>` label points to the logical CSV record and the report
includes the credit amount and currency for review.

```sh
cargo run --locked --release -- --payout-format xendit-balance examples/payouts/xendit-balance.csv examples/payouts/xendit-bank-memo.csv --bank-profile examples/payouts/xendit-bank-memo-profile.json > memo-report.csv
```

See the [expected memo report](examples/payouts/expected-xendit-bank-memo.csv).
A `missing_deposit` refers to the supplied bank file. An operator can use bank
posting dates and provider status to distinguish a genuine exception from an
outstanding payout.

## Save and verify reconciliation evidence

`--write-evidence` records SHA-256 and byte counts for the two CSV inputs,
the bank profile when supplied, and the generated CSV. It also records the
payout format and whether the run found exceptions.

```sh
cargo run --locked --release -- --payout-format xendit-balance examples/payouts/xendit-balance.csv examples/payouts/xendit-bank-statement.csv --bank-profile examples/payouts/xendit-bank-profile.json --write-evidence payout-evidence.json > payout-report.csv
cargo run --locked --release -- --payout-format xendit-balance examples/payouts/xendit-balance.csv examples/payouts/xendit-bank-statement.csv --bank-profile examples/payouts/xendit-bank-profile.json --verify-evidence payout-evidence.json --compare-report payout-report.csv
```

Verification recomputes the report using the original files and format. An
optional `--compare-report` also checks the saved CSV byte for byte. Use a
shell that preserves native stdout when redirected, such as Bash or PowerShell
7.4 or later, to save that file. Keep the manifest from a trusted run.

Each manifest uses a new path on a filesystem that supports hard links, such
as NTFS or ext4. The CLI publishes the file after writing it completely.
Verification prints its result to stderr. A changed input, profile, or report
returns exit code 2. A successful verification with `--fail-on-issues` returns
exit code 1 if the underlying report found discrepancies.

The two-file commands, CSV column order, status values, and exit codes
documented here form the v1 CLI contract. Evidence uses schema version 1.

## Validate a case against a manual review

1. Choose one provider and one destination bank account for each period. Keep
   paired originals locally. For a shareable case, anonymize personal data and
   account numbers and preserve consistent aliases across both files, along
   with amounts, currencies, and posting order.
2. Time a manual pass before reading the CLI output. Check provider references,
   expected net, bank credits, and totals per currency. Record unresolved items
   and their reasons. Use the [synthetic manual review](examples/payouts/manual-xendit-bank-memo.csv)
   for the CSV header. Set `kind` to `reference` for a payout or deposit key and
   `bank_record` for a bank row under review, with its record number as `key`.
3. Time a CLI-assisted pass on the same scope through a reviewed report, including
   any bank profile setup and time spent reviewing exceptions. Compare the
   result with the independently recorded manual rows.

```sh
python scripts/assess_payout_case.py examples/payouts/manual-xendit-bank-memo.csv memo-report.csv --dataset-type synthetic
```

The comparison lists disagreements, unverified CLI matches, and notes on
unresolved rows. It returns exit code 1 for disagreements. When measuring a
case, pass both observed durations using `--manual-seconds` and
`--assisted-seconds`. The assessment calculates saved seconds when the reports
agree. Use `--dataset-type anonymized-export` for a real anonymized case.

## Invoice and settlement input contract

Both files are UTF-8, comma-separated CSV with a header. Column order is flexible,
and extra columns are ignored.

| Column | Meaning |
| --- | --- |
| `reference` | Shared payment reference. Nonempty and case-sensitive after trimming surrounding whitespace. |
| `amount_minor` | Nonnegative integer in the smallest unit of the currency. For example, write `1299` for USD 12.99. |
| `currency` | Three uppercase ASCII letters, such as IDR or USD. |

Export both files for the same reconciliation scope. Use the invoice amount and
the provider's gross settled amount before fees. This version expects one invoice
and one settlement per reference. Split payments, refunds, fees, and currency
conversion require separate reconciliation rules.

## Matching and output

| Status | Meaning |
| --- | --- |
| `matched` | One row on each side with the same amount and currency. |
| `missing_settlement` | One invoice without a corresponding settlement. |
| `missing_invoice` | One settlement without a corresponding invoice. |
| `amount_mismatch` | One row on each side in the same currency with a different amount. |
| `currency_mismatch` | The invoice and settlement have different currencies. |
| `duplicate_reference` | The reference occurs more than once on either side. |

The report is sorted by reference and includes row counts and any unambiguous
amounts on each side. `delta_minor` is settlement minus invoice when both sides
have a single row in the same currency. A duplicate side's amount and currency
are left blank. Required fields in both files are validated before writing the
report. Exit codes are `0` for a completed report, `1` for discrepancies with
`--fail-on-issues`, and `2` for invalid arguments or a read, validation, or write
failure. Diagnostics go to stderr. Field validation numbers CSV records starting
at 1 for the header.

## Benchmark

The CLI reads each input sequentially and stores one entry per unique reference
in a sorted map. Memory scales with the number of distinct references. The
benchmark generator writes one million rows per file by default, reverses the
settlement order, and injects a 50-unit discrepancy for every hundredth reference.

```sh
cargo build --locked --release
python scripts/generate_benchmark.py target/benchmark
/usr/bin/time -v target/release/payment-reconcile target/benchmark/invoices.csv target/benchmark/settlements.csv > /dev/null
```

GNU time reports elapsed time and maximum resident set size. Use Python 3 for the
fixture generator.

On an Intel Core i5-10300H, the Linux x86-64 release binary ran in WSL with the
inputs on a Windows-mounted drive. Across three runs on two million input rows,
median elapsed time was 7.13 seconds and peak resident memory was up to 286 MiB.
The report contained 990,000 matched references and 10,000 amount mismatches.

### Payout benchmark

Generate 100,000 automatic payouts with five Stripe balance transactions per
payout and one bank deposit each. Every hundredth payout has a one-cent bank
discrepancy.

```sh
python scripts/generate_benchmark.py target/payout-benchmark --payouts 100000
/usr/bin/time -v target/release/payment-reconcile --payout-format stripe-itemized target/payout-benchmark/stripe.csv target/payout-benchmark/bank.csv > /dev/null
```

On the same WSL setup, the Linux x86-64 build processed these 600,000 input
records in a median of 3.98 seconds across three runs, with peak resident
memory up to 85 MiB. It reported 99,000 matches and 1,000 amount mismatches.

## License

[MIT](LICENSE)
