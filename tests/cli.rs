use std::{path::Path, process::Command};

fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_payment-reconcile"));
    command.current_dir(env!("CARGO_MANIFEST_DIR"));
    command
}

#[test]
fn example_report_matches_the_documented_output() {
    let expected = include_str!("../examples/expected-report.csv").replace("\r\n", "\n");

    for (flags, code) in [(&[][..], 0), (&["--fail-on-issues"][..], 1)] {
        let output = cli()
            .args(["examples/invoices.csv", "examples/settlements.csv"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(output.stdout, expected.as_bytes());
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn invalid_input_fails_without_writing_a_partial_report() {
    let output = cli()
        .args(["examples/invoices.csv", "tests/fixtures/invalid-amount.csv"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("settlements"), "{error}");
    assert!(error.contains("record 3: amount_minor"), "{error}");
}

#[test]
fn strict_mode_succeeds_when_every_reference_matches() {
    let fixture = Path::new("tests/fixtures/one-payment.csv");
    let output = cli()
        .arg(fixture)
        .arg(fixture)
        .arg("--fail-on-issues")
        .output()
        .unwrap();

    assert!(output.status.success(), "{:?}", output.stderr);
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains(
        "\"order,001\",matched,1,1,18446744073709551615,USD,18446744073709551615,USD,0\n"
    ));
}

#[test]
fn delta_can_exceed_a_signed_64_bit_integer() {
    let output = cli()
        .args([
            "tests/fixtures/one-payment.csv",
            "tests/fixtures/zero-payment.csv",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains(",0,USD,-18446744073709551615\n"));
}
