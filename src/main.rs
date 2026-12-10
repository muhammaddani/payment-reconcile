mod reconcile;

use std::{io, path::PathBuf, process::ExitCode};

use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// CSV export of invoices and expected payment amounts.
    invoices: PathBuf,

    /// CSV export of settled payments and gross amounts.
    settlements: PathBuf,

    /// Exit with status 1 if the report contains any unmatched references.
    #[arg(long)]
    fail_on_issues: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    match reconcile::run(&args.invoices, &args.settlements, io::stdout().lock()) {
        Ok(true) if args.fail_on_issues => ExitCode::from(1),
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("payment-reconcile: {error}");
            ExitCode::from(2)
        }
    }
}
