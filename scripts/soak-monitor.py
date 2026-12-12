#!/usr/bin/env python3
"""Sample two testnet hosts and replay public workload blocks to host A on a fixed schedule."""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time

HOSTS = ("A", "B")
OBSERVE = "python3 /home/ubuntu/soak/soak-observe.py live --db /home/ubuntu/soak/ledger.sqlite"
SUBMIT = "curl -fsS --max-time 20 -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:18731/api/block"


def utc(stamp):
    return datetime.fromtimestamp(stamp, timezone.utc).isoformat(timespec="milliseconds")


def save(path, record):
    tmp = path.with_suffix(".tmp")
    with tmp.open("w") as f:
        json.dump(record, f, indent=2, sort_keys=True)
        f.write("\n")
        f.flush()
        os.fsync(f.fileno())
    tmp.replace(path)


def load(path):
    return json.loads(path.read_bytes())


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def remote(cfg, host, command, data=None):
    result = subprocess.run(["ssh", "-F", str(cfg), "-o", "BatchMode=yes", "-o", "ConnectTimeout=8",
                             host, command], input=data, capture_output=True, timeout=35)
    if result.returncode:
        raise RuntimeError(f"SSH/guest exit {result.returncode}: {result.stderr.decode(errors='replace')[:250].strip()}")
    return json.loads(result.stdout)


def observe(cfg):
    observations, errors = {}, {}
    for host in HOSTS:
        try:
            observations[host] = remote(cfg, host, OBSERVE)
        except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as exc:
            errors[host] = str(exc)
    return observations, errors


def mutual(observations):
    return all(observations[h]["peers"] == [observations[other]["peer_id"]] for h, other in (("A", "B"), ("B", "A")))


def validate_live(row, hashes, identity):
    height = row["height"]
    require(type(height) is int and height in hashes, "observed height outside workload")
    require(row["tip_hash"] == hashes[height], "observed tip differs from the workload")
    require(row["circulating_veth"] == height * 1_000_000_000, "unexpected testnet supply")
    require(row["peer_id"] == identity, "guest peer identity changed")


def summarize(out, state, final_slot, end_height):
    samples = [load(p) for p in sorted((out / "samples").glob("*.json"))]
    slots = {r["slot"] for r in samples}
    last = samples[-1]
    rows = last["observations"]
    connected = len(rows) == 2 and mutual(rows)
    converged = connected and all(rows[h]["height"] == end_height for h in HOSTS) and not last["errors"]
    if converged:
        converged = rows["A"]["tip_hash"] == rows["B"]["tip_hash"]
    baseline = state["baseline"]
    growth = {}
    for host, row in rows.items():
        growth[host] = {k: row["storage"][k] - v for k, v in baseline[host]["storage"].items()}
    missing = sorted(set(range(final_slot + 1)) - slots)
    partial = [r["slot"] for r in samples if len(r["observations"]) != 2 or r["errors"]]
    paired = [r for r in samples if len(r["observations"]) == 2]
    disconnected = [r["slot"] for r in paired if not mutual(r["observations"])]
    divergent = [r["slot"] for r in paired
                 if r["observations"]["A"]["tip_hash"] != r["observations"]["B"]["tip_hash"]]
    now = time.time()
    uninterrupted = not (missing or partial or disconnected or divergent)
    return dict(complete=bool(converged and uninterrupted), converged_at_end=converged,
                uninterrupted_at_samples=uninterrupted, disconnected_slots=disconnected,
                divergent_slots=divergent,
                started_utc=utc(state["started"]), ended_utc=utc(now),
                elapsed_wall_seconds=round(now - state["started"], 3), settings=state["settings"],
                sample_slots=len(samples), expected_slots=final_slot + 1, missing_slots=missing,
                error_slots=partial, accepted_receipts=sum(len(r["receipts"]) for r in samples),
                baseline=baseline, final=rows, live_storage_growth_bytes=growth)


def run(args):
    out = args.output_dir
    cfg = args.ssh_config.resolve(strict=True)
    meta = load(args.workload_dir / "metadata.json")
    raw = (args.workload_dir / "blocks.jsonl").read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    require(digest == meta["sha256"], "corpus SHA-256 mismatch")
    blocks = {b["header"]["height"]: line for line in raw.splitlines() if (b := json.loads(line))}
    hashes = {int(k): h for k, h in meta["hashes_by_height"].items()}
    hashes[0] = meta["genesis"]
    start, end = args.start_height, args.end_height
    require(0 <= start <= end <= min(meta["blocks"], 1_050_000), "requested bounds outside the initial subsidy era or corpus")
    require(0 < args.sample_seconds <= min(300, args.duration_seconds), "choose a sampling interval of 1 to 300 seconds")
    require(args.duration_seconds >= (end - start + 1) * args.sample_seconds, "allow one sampling interval per block and a catch-up interval")
    for height in range(start + 1, end + 1):
        require(json.loads(blocks[height])["header"]["previous"] == hashes[height - 1], "corpus parent disagrees with manifest")
    settings = dict(corpus_sha256=digest, duration_seconds=args.duration_seconds, sample_seconds=args.sample_seconds,
                    start_height=start, end_height=end)
    out.mkdir(parents=True, exist_ok=True)
    (out / "samples").mkdir(exist_ok=True)
    lock = (out / "monitor.lock").open("a")
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    state_file = out / "run.json"
    if state_file.exists():
        state = load(state_file)
        require(state["settings"] == settings, "output directory belongs to a different run")
    else:
        baseline, errors = observe(cfg)
        require(not errors, f"baseline observations failed: {errors}")
        require(mutual(baseline) and baseline["A"]["peer_id"] != baseline["B"]["peer_id"], "expected two mutually connected node identities")
        for row in baseline.values():
            validate_live(row, hashes, row["peer_id"])
            require(row["height"] == start, "baseline height differs from the requested start")
        state = dict(started=time.time(), settings=settings, baseline=baseline)
        save(state_file, state)
    final_slot = math.ceil(args.duration_seconds / args.sample_seconds)
    final_path = out / "summary.json"
    if final_path.exists():
        return 0 if load(final_path)["complete"] else 1
    while True:
        elapsed = max(0, time.time() - state["started"])
        slot = final_slot if elapsed >= args.duration_seconds else int(elapsed // args.sample_seconds)
        record_path = out / "samples" / f"{slot:06d}.json"
        if not record_path.exists():
            observations, errors = observe(cfg)
            invalid = []
            for host, row in observations.items():
                try:
                    validate_live(row, hashes, state["baseline"][host]["peer_id"])
                    require(start <= row["height"] <= end, "height outside this run")
                except (KeyError, ValueError) as exc:
                    errors[host] = str(exc)
                    invalid.append(host)
            receipts = []
            due = min(end, start + int(elapsed * (end - start + 1) // args.duration_seconds))
            if start < end and slot < final_slot and "A" in observations and not invalid:
                try:
                    for height in range(observations["A"]["height"] + 1, due + 1):
                        receipt = remote(cfg, "A", SUBMIT, blocks[height])
                        require(receipt.get("hash") == hashes[height] and receipt.get("on_active_chain") is True,
                                f"block {height} not accepted on A's active chain")
                        receipts.append(dict(height=height, hash=hashes[height], utc=utc(time.time())))
                except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as exc:
                    errors["submit"] = str(exc)
            save(record_path, dict(slot=slot, utc=utc(time.time()), observations=observations,
                                   errors=errors, receipts=receipts))
            print(f"{utc(time.time())} slot {slot}/{final_slot} heights "
                  f"{[observations[h]['height'] for h in HOSTS if h in observations]} "
                  f"receipts {len(receipts)} errors {errors}", flush=True)
        if slot == final_slot:
            result = summarize(out, state, final_slot, end)
            save(final_path, result)
            return 0 if result["complete"] else 1
        next_at = state["started"] + min(args.duration_seconds, (slot + 1) * args.sample_seconds)
        time.sleep(max(0, next_at - time.time()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ssh-config", type=Path, required=True, help="OpenSSH config with pinned aliases A and B")
    parser.add_argument("--workload-dir", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--duration-seconds", type=int, default=86400)
    parser.add_argument("--sample-seconds", type=int, default=300)
    parser.add_argument("--start-height", type=int, default=32)
    parser.add_argument("--end-height", type=int, default=48)
    try:
        sys.exit(run(parser.parse_args()))
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.TimeoutExpired) as exc:
        sys.exit(f"soak monitor: {exc}")
