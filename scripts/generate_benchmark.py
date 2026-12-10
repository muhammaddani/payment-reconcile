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


def generate_payouts(directory: Path, count: int) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / "stripe.csv").open("w", newline="", encoding="utf-8") as stripe_file, (
        directory / "bank.csv"
    ).open("w", newline="", encoding="utf-8") as bank_file:
        stripe = csv.writer(stripe_file)
        bank = csv.writer(bank_file)
        stripe.writerow((
            "automatic_payout_id", "payout_reference_token", "balance_transaction_id",
            "currency", "gross", "fee", "net",
        ))
        bank.writerow(("reference", "amount_minor", "currency"))
        amounts = [("10.00", "0.30", "9.70")] * 3 + [("-2.50", "0", "-2.50"), ("5.00", "0.15", "4.85")]
        for payout in range(count):
            reference = f"bank-{payout:09}"
            for item, amount in enumerate(amounts):
                stripe.writerow((f"po_{payout:09}", reference, f"txn_{payout:09}_{item}", "usd", *amount))
            deposit = 3_144 if payout % 100 == 0 else 3_145
            bank.writerow((reference, deposit, "USD"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--rows", type=int, default=1_000_000, help="rows per invoice and settlement input file")
    size.add_argument("--payouts", type=int, help="payout count for the Stripe and bank input files")
    args = parser.parse_args()
    if args.payouts is not None:
        if args.payouts < 1:
            parser.error("--payouts must be at least 1")
        generate_payouts(args.directory, args.payouts)
    else:
        if args.rows < 1:
            parser.error("--rows must be at least 1")
        generate(args.directory, args.rows)
