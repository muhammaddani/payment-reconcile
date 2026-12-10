mod input;
mod payout;
mod reconcile;

use std::{io, path::PathBuf, process::ExitCode};

use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Invoice CSV, or the provider CSV when --payout-format is supplied.
    invoices: PathBuf,

    /// Settlement CSV, or normalized bank deposits when --payout-format is supplied.
    settlements: PathBuf,

    /// Match payouts from a provider report against bank deposits.
    #[arg(long, value_enum)]
    payout_format: Option<payout::PayoutFormat>,

    /// Exit with status 1 if the report contains any unmatched references.
    #[arg(long)]
    fail_on_issues: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    let output = io::stdout().lock();
    let result = match args.payout_format {
        Some(format) => payout::run(format, &args.invoices, &args.settlements, output),
        None => reconcile::run(&args.invoices, &args.settlements, output),
    };
    match result {
        Ok(true) if args.fail_on_issues => ExitCode::from(1),
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("payment-reconcile: {error}");
            ExitCode::from(2)
        }
    }
}
