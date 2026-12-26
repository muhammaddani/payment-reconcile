use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

const SOURCE: &str = "examples/payouts/xendit-balance.csv";
const DEPOSITS: &str = "examples/payouts/xendit-bank-statement.csv";
const PROFILE: &str = "examples/payouts/xendit-bank-profile.json";
const REPORT: &str = include_str!("../examples/payouts/expected-xendit-bank-statement.csv");

fn xendit(profile: &Path, bank: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_payment-reconcile"));
    command
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["--payout-format", "xendit-balance", SOURCE])
        .arg(bank)
        .arg("--bank-profile")
        .arg(profile)
        .arg("--fail-on-issues");
    command
}

#[test]
fn localized_bank_export_matches_xendit_and_ignores_explicit_debits() {
    let output = xendit(Path::new(PROFILE), Path::new(DEPOSITS))
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, REPORT.replace("\r\n", "\n").as_bytes());
    assert!(output.stderr.is_empty());
}

#[test]
fn memo_tokens_match_only_when_there_is_one_distinct_complete_reference() {
    let profile = Path::new("examples/payouts/xendit-bank-memo-profile.json");
    let bank = Path::new("examples/payouts/xendit-bank-memo.csv");
    let expected = include_str!("../examples/payouts/expected-xendit-bank-memo.csv");
    let output = xendit(profile, bank).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, expected.replace("\r\n", "\n").as_bytes());
    assert!(output.stderr.is_empty());
}

#[test]
fn invalid_bank_reference_pattern_writes_no_report_or_evidence() {
    let scratch = Scratch::new();
    let profile = scratch.0.join("profile.json");
    let evidence = scratch.0.join("evidence.json");
    let mut configuration: serde_json::Value = serde_json::from_str(include_str!(
        "../examples/payouts/xendit-bank-memo-profile.json"
    ))
    .unwrap();
    configuration["reference_pattern"] = serde_json::Value::String("[".to_owned());
    fs::write(&profile, serde_json::to_vec(&configuration).unwrap()).unwrap();
    let output = xendit(&profile, Path::new(DEPOSITS))
        .arg("--write-evidence")
        .arg(&evidence)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid reference_pattern"));
    assert!(!evidence.exists());
}

#[test]
fn ambiguous_grouping_and_unknown_directions_fail_without_csv() {
    let scratch = Scratch::new();
    let bank = scratch.0.join("bank.csv");
    let header = "Referensi;Nominal;Arah\r\n";
    for (record, diagnostic) in [
        (
            "XDT-100;12.50,00;CR",
            "record 2: invalid bank amount grouping",
        ),
        (
            "XDT-100;125.000,001;CR",
            "record 2: bank amount must be an exact decimal",
        ),
        (
            "XDT-100;125.000,00;UNKNOWN",
            "record 2: unknown bank direction value",
        ),
    ] {
        fs::write(&bank, format!("{header}{record}\r\n")).unwrap();
        let output = xendit(Path::new(PROFILE), &bank).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(diagnostic));
    }
}

#[test]
fn evidence_replays_the_report_and_detects_changes() {
    let scratch = Scratch::new();
    let evidence = scratch.0.join("evidence.json");
    let saved_report = scratch.0.join("report.csv");
    let bank = scratch.0.join("bank.csv");
    let profile = scratch.0.join("profile.json");
    let original_bank = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(DEPOSITS)).unwrap();
    let original_profile = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(PROFILE)).unwrap();
    fs::write(&bank, &original_bank).unwrap();
    fs::write(&profile, &original_profile).unwrap();

    let generated = xendit(&profile, &bank)
        .arg("--write-evidence")
        .arg(&evidence)
        .output()
        .unwrap();
    assert!(generated.status.success(), "{:?}", generated.stderr);
    assert_eq!(generated.stdout, REPORT.replace("\r\n", "\n").as_bytes());
    fs::write(&saved_report, &generated.stdout).unwrap();
    let manifest = fs::read(&evidence).unwrap();
    let decoded: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(decoded["schema_version"], 1);
    assert_eq!(decoded["payout_format"], "xendit-balance");
    assert_eq!(decoded["counterpart"]["bytes"], original_bank.len());
    assert_eq!(decoded["report"]["bytes"], generated.stdout.len());

    let verify = || {
        xendit(&profile, &bank)
            .arg("--verify-evidence")
            .arg(&evidence)
            .arg("--compare-report")
            .arg(&saved_report)
            .output()
            .unwrap()
    };
    let valid = verify();
    assert!(valid.status.success(), "{:?}", valid.stderr);
    assert!(valid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&valid.stderr).contains("Evidence verified."));

    fs::write(&saved_report, b"changed report\n").unwrap();
    assert_mismatch(verify(), "saved report");
    fs::write(&saved_report, &generated.stdout).unwrap();

    let mut changed_profile = original_profile.clone();
    changed_profile.extend_from_slice(b"\n");
    fs::write(&profile, changed_profile).unwrap();
    assert_mismatch(verify(), "bank profile");
    fs::write(&profile, original_profile).unwrap();

    let mut changed_bank = original_bank;
    changed_bank.extend_from_slice(b"\n");
    fs::write(&bank, changed_bank).unwrap();
    assert_mismatch(verify(), "second input");

    let repeat = xendit(&profile, &bank)
        .arg("--write-evidence")
        .arg(&evidence)
        .output()
        .unwrap();
    assert_eq!(repeat.status.code(), Some(2));
    assert!(repeat.stdout.is_empty());
    assert_eq!(fs::read(evidence).unwrap(), manifest);
}

#[test]
fn invalid_input_leaves_no_evidence() {
    let scratch = Scratch::new();
    let evidence = scratch.0.join("evidence.json");
    let bank = scratch.0.join("bank.csv");
    fs::write(&bank, "wrong,headers\n1,2\n").unwrap();
    let failed = xendit(Path::new(PROFILE), &bank)
        .arg("--write-evidence")
        .arg(&evidence)
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(2));
    assert!(failed.stdout.is_empty());
    assert!(!evidence.exists());
}

#[test]
fn concurrent_runs_publish_one_complete_manifest_without_replacing_it() {
    let scratch = Scratch::new();
    let evidence = scratch.0.join("evidence.json");
    let start = || {
        xendit(Path::new(PROFILE), Path::new(DEPOSITS))
            .arg("--write-evidence")
            .arg(&evidence)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut first = start();
    let mut second = start();
    let mut statuses = [first.wait().unwrap().code(), second.wait().unwrap().code()];
    statuses.sort_unstable();
    assert_eq!(statuses, [Some(0), Some(2)]);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
    let checked = xendit(Path::new(PROFILE), Path::new(DEPOSITS))
        .arg("--verify-evidence")
        .arg(evidence)
        .output()
        .unwrap();
    assert!(checked.status.success(), "{:?}", checked.stderr);
}

fn assert_mismatch(output: std::process::Output, target: &str) {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("evidence mismatch: {target}")),
        "{stderr}"
    );
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "payment-reconcile-v1-{}-{nanos}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for file in ["bank.csv", "profile.json", "report.csv", "evidence.json"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
