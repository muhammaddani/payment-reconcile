# Payment Reconcile

A Rust CLI for comparing an invoice export with a payment provider's settlement
export. It produces one CSV row per payment reference so an operator can see what
matched, what is missing, and which records need review.

## Quick start

Download the Windows or Linux x86-64 binary from
[GitHub Releases](https://github.com/muhammaddani/payment-reconcile/releases/latest).
On Linux, run `chmod +x payment-reconcile-v0.1.0-linux-x86_64` on the downloaded
v0.1.0 binary before running it.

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

## Input contract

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
