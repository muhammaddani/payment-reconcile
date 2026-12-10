"""Generate reproducible, synthetic exports for a release-build benchmark."""

import argparse
import csv
from pathlib import Path


def generate(directory: Path, rows: int) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / "invoices.csv").open("w", newline="", encoding="utf-8") as invoice_file, (
        directory / "settlements.csv"
    ).open("w", newline="", encoding="utf-8") as settlement_file:
        invoices = csv.writer(invoice_file)
        settlements = csv.writer(settlement_file)
        header = ("reference", "amount_minor", "currency")
        invoices.writerow(header)
        settlements.writerow(header)
        for index in range(rows):
            amount = 10_000 + index % 1000
            invoices.writerow((f"pay-{index:09}", amount, "IDR"))

            settlement_index = rows - index - 1
            settlement_amount = 10_000 + settlement_index % 1000
            if settlement_index % 100 == 0:
                settlement_amount -= 50
            settlements.writerow((f"pay-{settlement_index:09}", settlement_amount, "IDR"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rows", type=int, default=1_000_000, help="rows per input file")
    args = parser.parse_args()
    if args.rows < 1:
        parser.error("--rows must be at least 1")
    generate(args.directory, args.rows)
