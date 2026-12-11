#!/usr/bin/env python3
"""Capture public explorer responses for the two-block integration-test ledger."""
import argparse
import datetime
import json
from pathlib import Path
from urllib.request import ProxyHandler, build_opener

ROOT = Path(__file__).resolve().parents[1]
fixture = json.loads((ROOT / "tests/fixtures/three-node-blocks.json").read_text())
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--port", type=int, default=18731)
parser.add_argument("--out", type=Path, required=True)
opts = parser.parse_args()
http = build_opener(ProxyHandler({}))


def read(path):
    with http.open(f"http://127.0.0.1:{opts.port}/api/{path}", timeout=15) as response:
        return json.load(response)


status = read("status")
if status["height"] != 2 or status["mempool_count"] != 0:
    raise SystemExit("Expected an idle node at height two")
blocks = read("blocks")
txs = read("transactions")
identifiers = {b["hash"] for b in blocks} | {t["txid"] for t in txs}
addresses = {b["miner"] for b in blocks if b["miner"]}
for tx in txs:
    addresses.update(output["address"] for output in read("search/" + tx["txid"])["data"]["outputs"])
details = {key: read("search/" + key) for key in sorted(identifiers | addresses)}
if blocks[1]["hash"] != fixture[1]["header"]["previous"] or not any(
    details[tx["txid"]]["data"].get("inputs") == fixture[1]["transactions"][0]["inputs"] and
    details[tx["txid"]]["data"]["outputs"] == fixture[1]["transactions"][0]["outputs"] for tx in txs
):
    raise SystemExit("Expected the verified three-node fixture transaction")
if read("status")["tip_hash"] != status["tip_hash"]:
    raise SystemExit("Active tip changed during capture")
out = {"captured": datetime.datetime.now(datetime.timezone.utc).isoformat(),
       "status": status, "blocks": blocks, "transactions": txs, "peers": read("peers"), "details": details}
opts.out.write_text(json.dumps(out, indent=2) + "\n")
