#!/usr/bin/env python3
"""Exercise a partition on the dedicated A/B soak VMs and emit public JSON evidence."""
import argparse
import hashlib
import json
import shlex
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ssh-config", type=Path, required=True)
    parser.add_argument("--workload-dir", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    meta = json.loads((args.workload_dir / "metadata.json").read_text())
    raw = (args.workload_dir / "blocks.jsonl").read_bytes()
    require(hashlib.sha256(raw).hexdigest() == meta["sha256"], "workload digest differs")
    blocks = raw.splitlines()
    require(len(blocks) == 48, "expected the 48-block workload")
    args.output_dir.mkdir(parents=True, exist_ok=False)
    events = args.output_dir / "observations.jsonl"
    started = time.monotonic()
    report = {"started_utc": utc(), "workload_sha256": meta["sha256"], "release": meta["release"]}
    cfg = str(args.ssh_config.resolve())

    def record(phase, payload):
        row = {"utc": utc(), "elapsed_s": round(time.monotonic() - started, 3),
               "phase": phase, "data": payload}
        with events.open("a") as stream:
            stream.write(json.dumps(row, sort_keys=True) + "\n")
        return row

    def remote(host, command, data=None):
        proc = subprocess.run(["ssh", "-F", cfg, host, command], input=data,
                              capture_output=True, timeout=35, check=False)
        require(proc.returncode == 0, f"{host}: {command}: {proc.stderr.decode()[:500]}")
        return proc.stdout.decode().strip()

    def both(fn):
        with ThreadPoolExecutor(2) as pool:
            return dict(zip(("A", "B"), pool.map(fn, ("A", "B"))))

    def service(host, action):
        return remote(host, f"sudo systemctl {action} orvethium-soak")

    def identity(host):
        return remote(host, "systemctl show orvethium-soak -p InvocationID --value")

    def sample(host, mode="live"):
        pid = ' --pid "$(systemctl show orvethium-soak -p MainPID --value)"' if mode == "live" else ""
        command = ("python3 /home/ubuntu/soak/soak-observe.py " + mode +
                   " --db /home/ubuntu/soak/ledger.sqlite" + pid)
        return json.loads(remote(host, command))

    def cold_pair():
        try:
            both(lambda h: service(h, "stop"))
            return both(lambda h: sample(h, "cold"))
        finally:
            both(lambda h: service(h, "start"))

    def api(host, route):
        return json.loads(remote(host, "curl -fsS --max-time 5 " +
                                 shlex.quote("http://127.0.0.1:18731/api/" + route)))

    def expected(height):
        return meta["genesis"] if not height else meta["hashes_by_height"][str(height)]

    def aligned(s, height):
        return all(x["tip_hash"] == expected(height) and x["height"] == height and
                   x["circulating_veth"] == height * 1_000_000_000 for x in s.values())

    def peered(s):
        return all(s[h]["peers"] == [s[other]["peer_id"]] for h, other in (("A", "B"), ("B", "A")))

    def wait_for(label, predicate, timeout=100):
        end = time.monotonic() + timeout
        while True:
            state = both(sample)
            if predicate(state):
                record(label, state)
                return state
            require(time.monotonic() < end, f"timed out waiting for {label}: {state}")
            time.sleep(1)

    def submit(height):
        cmd = ("curl -fsS --max-time 15 -H 'Content-Type: application/json' "
               "--data-binary @- http://127.0.0.1:18731/api/block")
        receipt = json.loads(remote("A", cmd, blocks[height - 1]))
        require(receipt == {"hash": expected(height), "on_active_chain": True}, "unexpected receipt")
        record("admitted_to_A", {"height": height, "hash": receipt["hash"]})

    def pace(first, last, seconds):
        for height in range(first, last + 1):
            submit(height)
            if height != last:
                time.sleep(seconds)

    def balance(host, height):
        account = api(host, "address/" + meta["recipient"])
        count = sum(int(n) <= height for n in meta["transfer_txids_by_height"])
        require(account["available_veth"] == count * meta["transfer_each_veth"], "recipient mismatch")
        return account["available_veth"]

    genesis = wait_for("connected_genesis", lambda s: aligned(s, 0) and peered(s))
    require(genesis["A"]["peer_id"] != genesis["B"]["peer_id"], "peer identities must differ")
    boot = both(lambda h: remote(h, "cat /proc/sys/kernel/random/boot_id"))
    require(boot["A"] != boot["B"], "guests must have different kernels")
    report["boot_fingerprints"] = {h: hashlib.sha256(v.encode()).hexdigest() for h, v in boot.items()}
    report["baseline_cold"] = cold_pair()
    record("genesis_cold", report["baseline_cold"])
    report["baseline_live"] = wait_for("baseline_live", lambda s: aligned(s, 0) and peered(s))
    invocations = both(identity)
    pace(1, 8, 5)
    synced = wait_for("connected_height_8", lambda s: aligned(s, 8) and peered(s))
    offline_start = time.monotonic()
    try:
        remote("B", "sudo ip link set dev peer0 down")
        # Clear the two test TCP sockets to make link loss immediately visible to libp2p.
        remote("B", "sudo ss -K dst 10.97.0.1 >/dev/null")
        remote("A", "sudo ss -K dst 10.97.0.2 >/dev/null")
        wait_for("isolated", lambda s: aligned(s, 8) and all(not x["peers"] for x in s.values()))
        for height in range(9, 25):
            submit(height)
            time.sleep(7)
            state = both(sample)
            require(not any(x["peers"] for x in state.values()), "partition did not hold")
            require(state["A"]["tip_hash"] == expected(height) and
                    state["B"]["tip_hash"] == synced["B"]["tip_hash"], "unexpected isolated tips")
            record("partition_sample", state)
        report["isolated_tips"] = state
    finally:
        restored = time.monotonic()
        remote("B", "sudo ip link set dev peer0 up")
    report["partition_seconds"] = round(restored - offline_start, 3)
    connected = wait_for("reconnected", peered)
    report["peer_return_seconds"] = round(time.monotonic() - restored, 3)
    recovered = wait_for("recovered_height_24", lambda s: aligned(s, 24) and peered(s))
    report["recovery_seconds"] = round(time.monotonic() - restored, 3)
    require(both(identity) == invocations, "node process restarted during partition")
    require(all(recovered[h]["peer_id"] == genesis[h]["peer_id"] for h in ("A","B")), "peer changed")
    report["recovered"] = recovered
    report["recipient_at_recovery_veth"] = both(lambda h: balance(h, 24))
    txid = meta["transfer_txids_by_height"]["24"]
    confirmations = both(lambda h: api(h, "search/" + txid)["data"]["confirmations"])
    require(set(confirmations.values()) == {1}, "payment at height 24 not confirmed on both hosts")
    report["confirmed_transaction"] = {"txid": txid, "confirmations": confirmations}
    pace(25, 32, 5)
    report["final_live"] = wait_for("height_32_live", lambda s: aligned(s, 32) and peered(s))
    report["final_cold"] = cold_pair()
    require(all(x["height"] == 32 and x["stored_blocks"] == 32 and x["tip_hash"] == expected(32)
                for x in report["final_cold"].values()), "cold verification failed")
    record("height_32_cold", report["final_cold"])
    restarted = wait_for("post_restart", lambda s: aligned(s, 32) and peered(s))
    require(all(restarted[h]["peer_id"] == genesis[h]["peer_id"] for h in restarted), "restart identity mismatch")
    report["completed_utc"] = utc()
    report["elapsed_seconds"] = round(time.monotonic() - started, 3)
    (args.output_dir / "recovery.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(f"Recovered 16 missing blocks in {report['recovery_seconds']} s. Both VMs online at height 32.")


if __name__ == "__main__":
    main()
