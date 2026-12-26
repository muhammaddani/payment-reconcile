mod bank;
mod evidence;
mod input;
mod money;
mod payout;
mod reconcile;

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::Parser;

use evidence::{Evidence, Fingerprint, HashingIo};
use input::{Result, Source};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Invoice CSV, or the provider CSV when --payout-format is supplied.
    invoices: PathBuf,

    /// Settlement CSV, or bank deposits when --payout-format is supplied.
    settlements: PathBuf,

    /// Match payouts from a provider report against bank deposits.
    #[arg(long, value_enum)]
    payout_format: Option<payout::PayoutFormat>,

    /// Map columns and amount formatting in a bank CSV using a JSON profile.
    #[arg(long, requires = "payout_format")]
    bank_profile: Option<PathBuf>,

    /// Save a new JSON manifest with SHA-256 checksums of the inputs and report.
    #[arg(long, conflicts_with = "verify_evidence")]
    write_evidence: Option<PathBuf>,

    /// Re-run reconciliation and compare it with a saved evidence manifest.
    #[arg(long)]
    verify_evidence: Option<PathBuf>,

    /// Also validate the exact bytes of a stored CSV report.
    #[arg(long, requires = "verify_evidence")]
    compare_report: Option<PathBuf>,

    /// Exit with status 1 if the report contains any unmatched references.
    #[arg(long)]
    fail_on_issues: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    match execute(&args) {
        Ok(true) if args.fail_on_issues => ExitCode::from(1),
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("payment-reconcile: {error}");
            ExitCode::from(2)
        }
    }
}

fn execute(args: &Args) -> Result<bool> {
    let profile_bytes = args
        .bank_profile
        .as_deref()
        .map(|path| {
            fs::read(path).map_err(|error| format!("bank profile ({}): {error}", path.display()))
        })
        .transpose()?;
    let profile = profile_bytes
        .as_deref()
        .map(bank::Profile::parse)
        .transpose()
        .map_err(|error| format!("bank profile: {error}"))?;
    let expected = args
        .verify_evidence
        .as_deref()
        .map(Evidence::read)
        .transpose()
        .map_err(|error| format!("reading evidence: {error}"))?;

    if let Some(path) = args.write_evidence.as_deref()
        && path.try_exists()?
    {
        return Err(format!("evidence already exists ({})", path.display()).into());
    }

    let left = open_input(&args.invoices)?;
    let right = open_input(&args.settlements)?;
    let mut stdout = io::stdout().lock();

    if expected.is_none() && args.write_evidence.is_none() {
        return produce_report(args, profile.as_ref(), left, right, stdout);
    }

    let mut left = HashingIo::new(left);
    let mut right = HashingIo::new(right);
    let mut sink = io::sink();
    let output: &mut dyn Write = if expected.is_some() {
        &mut sink
    } else {
        &mut stdout
    };
    let mut output = HashingIo::new(output);
    let has_issues = produce_report(args, profile.as_ref(), &mut left, &mut right, &mut output)?;
    let actual = Evidence::new(
        args.payout_format,
        left.fingerprint(),
        right.fingerprint(),
        profile_bytes.as_deref().map(Fingerprint::of_bytes),
        output.fingerprint(),
        has_issues,
    );
    if let Some(expected) = expected {
        expected.verify(&actual, args.compare_report.as_deref())?;
        eprintln!("Evidence verified.");
    }
    if let Some(path) = args.write_evidence.as_deref() {
        actual
            .write(path)
            .map_err(|error| format!("writing evidence ({}): {error}", path.display()))?;
    }
    Ok(has_issues)
}

fn open_input(path: &Path) -> Result<File> {
    File::open(path).map_err(|error| format!("input ({}): {error}", path.display()).into())
}

fn produce_report(
    args: &Args,
    profile: Option<&bank::Profile>,
    left: impl Read,
    right: impl Read,
    output: impl Write,
) -> Result<bool> {
    let left = Source {
        path: &args.invoices,
        data: left,
    };
    let right = Source {
        path: &args.settlements,
        data: right,
    };
    match args.payout_format {
        Some(format) => payout::run(format, left, right, profile, output),
        None => reconcile::run(left, right, output),
    }
}
