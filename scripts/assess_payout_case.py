"""Compare a payout CSV with an independently prepared manual review."""

import argparse
import csv
import json
import math
from pathlib import Path

FIELDS = ("provider_payout_id", "status", "provider_currency", "bank_currency", "expected_minor", "received_minor")
REVIEW_STATUSES = {"missing_bank_reference", "ambiguous_bank_reference"}


def read_rows(path, *, manual):
    keys = ("kind", "key", "notes") if manual else ("reference",)
    required = {*FIELDS, *keys}
    output = {}
    with path.open(newline="", encoding="utf-8-sig") as source:
        reader = csv.DictReader(source)
        headers = reader.fieldnames or []
        if not required.issubset(headers) or len(headers) != len(set(headers)):
            raise ValueError(f"{path}: missing columns or repeated headers")
        for index, raw in enumerate(reader, start=2):
            if None in raw or any(raw[column] is None for column in headers):
                raise ValueError(f"{path}, record {index}: inconsistent field count")
            fields = {name: raw[name].strip() for name in FIELDS}
            if manual:
                kind, key = raw["kind"].strip(), raw["key"].strip()
                notes = raw["notes"].strip()
                if kind not in ("reference", "bank_record"):
                    raise ValueError(f"{path}, record {index}: invalid key kind")
                if fields["status"] != "matched" and not notes:
                    raise ValueError(f"{path}, record {index}: review reason is required")
            elif fields["status"] in REVIEW_STATUSES:
                prefix, _, key = raw["reference"].partition(":")
                if prefix != "bank-record":
                    raise ValueError(f"{path}, record {index}: missing bank record locator")
                kind = "bank_record"
                notes = ""
            else:
                kind, key = "reference", raw["reference"]
                notes = ""
            if not key or not fields["status"]:
                raise ValueError(f"{path}, record {index}: invalid row key or status")
            if kind == "bank_record" and (not key.isascii() or not key.isdecimal() or int(key) < 2):
                raise ValueError(f"{path}, record {index}: invalid bank record number")
            if fields["status"] == "matched" and not valid_match(fields):
                raise ValueError(f"{path}, record {index}: matched rows require a payout ID and equal amounts and currencies")
            row_key = (kind, key)
            if row_key in output:
                raise ValueError(f"{path}, record {index}: repeated row key {row_key}")
            output[row_key] = (fields, notes)
    return output


def valid_match(fields):
    currency = fields["provider_currency"]
    amount = fields["expected_minor"]
    return (
        bool(fields["provider_payout_id"])
        and len(currency) == 3
        and currency.isascii()
        and currency.isalpha()
        and currency.isupper()
        and currency == fields["bank_currency"]
        and amount.isascii()
        and amount.isdecimal()
        and amount == fields["received_minor"]
    )


def assess(manual, report):
    differences = []
    needs_review = []
    for kind, key in sorted(manual.keys() | report.keys()):
        expected, note = manual.get((kind, key), (None, ""))
        actual, _ = report.get((kind, key), (None, ""))
        if expected != actual:
            differences.append({"kind": kind, "key": key, "manual": expected, "cli": actual})
        if expected and expected["status"] != "matched":
            needs_review.append({"kind": kind, "key": key, "status": expected["status"], "notes": note})

    return {
        "manual_rows": len(manual),
        "cli_rows": len(report),
        "rows_compared": len(manual.keys() | report.keys()),
        "unverified_cli_matches": sum(
            bool(item["cli"] and item["cli"]["status"] == "matched") for item in differences
        ),
        "differences": differences,
        "needs_review": needs_review,
    }


def timing(manual_seconds, assisted_seconds, same_result):
    if manual_seconds is None:
        return None
    return {
        "manual_seconds": manual_seconds,
        "assisted_seconds": assisted_seconds,
        "saved_seconds": round(manual_seconds - assisted_seconds, 3) if same_result else None,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manual", type=Path, help="independently reviewed CSV")
    parser.add_argument("report", type=Path, help="CSV produced by payment-reconcile")
    parser.add_argument("--dataset-type", choices=("synthetic", "anonymized-export"), required=True)
    parser.add_argument("--manual-seconds", type=float, help="measured manual elapsed time")
    parser.add_argument("--assisted-seconds", type=float, help="measured CLI-assisted elapsed time including review")
    args = parser.parse_args()
    durations = (args.manual_seconds, args.assisted_seconds)
    if any(value is not None for value in durations) and not all(
        value is not None and math.isfinite(value) and value > 0 for value in durations
    ):
        parser.error("supply both measured durations, each greater than zero")

    try:
        manual = read_rows(args.manual, manual=True)
        report = read_rows(args.report, manual=False)
        if not manual:
            raise ValueError("The independently reviewed CSV is empty.")
    except (OSError, ValueError, csv.Error) as error:
        parser.exit(2, f"{error}\n")

    assessment = assess(manual, report)
    same_result = not assessment["differences"]
    output = {
        "declared_dataset_type": args.dataset_type,
        **assessment,
        "timing": timing(args.manual_seconds, args.assisted_seconds, same_result),
    }
    print(json.dumps(output, indent=2, ensure_ascii=False))
    return 0 if same_result else 1


if __name__ == "__main__":
    raise SystemExit(main())

