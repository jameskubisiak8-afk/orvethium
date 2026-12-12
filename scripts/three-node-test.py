#!/usr/bin/env python3
"""Run a real three-node testnet in a private temporary directory."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import re
import secrets
import signal
import sqlite3
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
HTTP_LISTEN = re.compile(r"local API (http://127[.]0[.]0[.]1:[0-9]+)")
P2P_LISTEN = re.compile(r"P2P listening on (/ip4/127[.]0[.]0[.]1/tcp/[0-9]+/p2p/[A-Za-z0-9]+)")
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def eventually(get, predicate, label, timeout=90):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        try:
            last = get()
            if predicate(last):
                return last
        except (ConnectionError, urllib.error.URLError):
            pass
        time.sleep(0.25)
    raise RuntimeError(f"timed out waiting for {label}; last value: {last}")


class Node:
    def __init__(self, binary, directory, name):
        self.binary = binary
        self.db = directory / (name + ".sqlite")
        self.log = directory / (name + ".log")
        self.process = None
        self.url = None
        self.multiaddr = None

    def start(self, bootstrap=None):
        args = [self.binary, "--db", self.db, "--no-mdns", "--http", "127.0.0.1:0",
                "--listen", "/ip4/127.0.0.1/tcp/0"]
        if bootstrap:
            args += ["--bootstrap", bootstrap]
        with self.log.open("w") as output:
            self.process = subprocess.Popen(args, stdout=output, stderr=output)

        def logs():
            data = self.log.read_text()
            if self.process.poll() is not None:
                raise RuntimeError(f"node exited during startup: {data}")
            return data

        lines = eventually(logs, lambda s: HTTP_LISTEN.search(s) and P2P_LISTEN.search(s), "node startup")
        self.url = HTTP_LISTEN.search(lines).group(1)
        self.multiaddr = P2P_LISTEN.search(lines).group(1)

    def api(self, path, body=None):
        req = urllib.request.Request(self.url + "/api/" + path)
        if body is not None:
            req.add_header("Content-Type", "application/json")
            req.data = json.dumps(body).encode()
        with HTTP.open(req, timeout=30) as result:
            return json.load(result)

    def stop(self):
        if self.process and self.process.poll() is None:
            if os.name == "nt":
                self.process.terminate()
            else:
                self.process.send_signal(signal.SIGINT)
            try:
                self.process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()


def run(args, stdin=None):
    p = subprocess.run(args, input=stdin, capture_output=True, text=True, timeout=150)
    if p.returncode:
        raise RuntimeError(f"{Path(args[0]).name} exited {p.returncode}: {p.stderr}")
    return p.stdout.strip()


def verify_competing_branch(directory, binary, follower, losing_recipient):
    """Reconnect the stopped height-two follower to an isolated higher-work peer."""
    fixture = ROOT / "tests/fixtures/soak-v1"
    winner = json.loads((fixture / "metadata.json").read_text())["hashes_by_height"]["3"]
    branch = [json.loads(line) for line in (fixture / "blocks.jsonl").read_text().splitlines()[:3]]
    payment = branch[1]["transactions"][0]["outputs"][0]
    assert payment["address"] != losing_recipient
    leader = Node(binary, directory, "competing")
    try:
        leader.start()
        for block in branch:
            assert leader.api("block", block)["on_active_chain"]
        assert leader.api("status")["tip_hash"] == winner
        follower.start(leader.multiaddr)
        eventually(lambda: follower.api("status"), lambda s: s["tip_hash"] == winner, "branch switch")

        def verify_ledger():
            status = follower.api("status")
            assert status["tip_hash"] == winner and status["circulating_veth"] == 3_000_000_000
            assert status["mempool_count"] == 0
            assert follower.api("address/" + losing_recipient)["balance_veth"] == 0
            assert follower.api("address/" + payment["address"])["balance_veth"] == payment["value"]

        verify_ledger()
        follower.stop()
        follower.start()
        verify_ledger()
        print("Competing-branch sync, balance rollback, pending pool and restart passed.")
    finally:
        leader.stop()


def three_node_test(directory, binaries, export_ledger, replay):
    node, miner, wallet = [binaries / ("orvethium-" + x) for x in ("node", "miner", "wallet")]
    a, b, c = nodes = [Node(node, directory, name) for name in ("a", "b", "c")]
    password = secrets.token_urlsafe(32) + "\n"

    def wallet_command(name, *args):
        return run([wallet, "--file", directory / (name + ".orvw"), "--node", a.url,
                    "--password-stdin", *args], password)

    try:
        a.start()
        recorded = json.loads((ROOT / "tests/fixtures/three-node-blocks.json").read_text()) if replay else None
        if replay:
            sender = recorded[0]["miner"]
            signed = recorded[1]["transactions"][0]
            recipient = signed["outputs"][0]["address"]
        else:
            sender = wallet_command("sender", "create")
            recipient = wallet_command("recipient", "create")
        assert recipient != sender

        def add_block(index):
            if replay:
                receipt = a.api("block", recorded[index])
                assert receipt["on_active_chain"]
            else:
                run([miner, "--node", a.url.removeprefix("http://"), "start", "--address", sender,
                     "--threads", "1", "--cpu-percent", "100", "--blocks", "1"])

        add_block(0)
        first = a.api("status")
        assert first["height"] == 1 and first["circulating_veth"] == 1_000_000_000
        assert a.api("address/" + sender)["available_veth"] == 1_000_000_000
        print("First test block", first["tip_hash"], flush=True)
        if replay:
            txid = a.api("transaction", signed)["txid"]
        else:
            txid = wallet_command("sender", "send", recipient, "1.25")
        assert re.fullmatch("[a-f0-9]{64}", txid)
        print("Signed transfer", txid, flush=True)

        b.start(a.multiaddr)
        c.start(b.multiaddr)
        eventually(lambda: b.api("peers"), lambda p: len(p) == 2, "two independent neighbors")
        for n in nodes:
            eventually(lambda: n.api("status"), lambda s: s["tip_hash"] == first["tip_hash"], "initial sync")
            pending = eventually(lambda: n.api("address/" + recipient),
                                 lambda s: s["pending_in_veth"] == 125_000_000, "signed transaction relay")
            assert pending["transactions"][0]["confirmations"] == 0
        assert len({n.api("status")["peer_id"] for n in nodes}) == 3
        add_block(1)
        final = a.api("status")
        assert final["height"] == 2 and final["circulating_veth"] == 2_000_000_000
        for n in nodes:
            eventually(lambda: n.api("status"), lambda s: s["tip_hash"] == final["tip_hash"], "block relay")
            account = n.api("address/" + recipient)
            assert account["available_veth"] == 125_000_000 and account["pending_in_veth"] == 0
            assert n.api("search/" + txid)["data"]["confirmations"] == 1
            assert n.api("search/" + final["tip_hash"])["kind"] == "block"
            assert n.api("search/" + recipient)["data"]["balance_veth"] == 125_000_000
            assert len(n.api("blocks")) == 3
            assert len(n.api("transactions")) == 3
        peer_id = c.api("status")["peer_id"]
        c.stop()
        c.start(b.multiaddr)
        restored = c.api("status")
        assert restored["tip_hash"] == final["tip_hash"] and restored["peer_id"] == peer_id
        assert c.api("address/" + recipient)["available_veth"] == 125_000_000

        # Corrupt a copy of the isolated, closed test database; startup must fail.
        c.stop()
        damaged = directory / "damaged.sqlite"
        with closing(sqlite3.connect(c.db)) as original, closing(sqlite3.connect(damaged)) as copy:
            original.backup(copy)
            copy.execute("UPDATE blocks SET body=? WHERE seq=1", [b"invalid"])
            copy.commit()
        result = subprocess.run([node, "--db", damaged, "--http", "127.0.0.1:0", "--no-mdns"],
                                capture_output=True, timeout=30)
        assert result.returncode != 0 and b"stored block" in result.stderr, result.stderr.decode()
        if export_ledger:
            # The chain database contains only public block data and metadata.
            with export_ledger.open("xb"):
                pass
            try:
                with closing(sqlite3.connect(c.db)) as original, closing(sqlite3.connect(export_ledger)) as copy:
                    original.backup(copy)
            except Exception:
                export_ledger.unlink()
                raise
            print(f"Verified public ledger exported to {export_ledger}")
        print(f"Three nodes agreed at height 2 on {final['tip_hash']}. Recipient balance 1.25000000 ORVM.")
        print("Confirmed transaction, explorer search, restart replay, and corruption rejection passed.")
        if replay:
            a.stop()
            b.stop()
            verify_competing_branch(directory, node, c, recipient)
    finally:
        for n in reversed(nodes):
            n.stop()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--replay", action="store_true",
                      help="validate and relay recorded signed public blocks; starts no mining workers")
    mode.add_argument("--mine", action="store_true",
                        help="authorize two blocks of foreground test mining with one CPU worker")
    parser.add_argument("--bin-dir", type=Path,
                        default=Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug")
    parser.add_argument("--export-ledger", type=Path,
                        help="export one verified public SQLite ledger to a new file")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="orvethium-3node-") as scratch:
        three_node_test(Path(scratch), options.bin_dir.resolve(), options.export_ledger, options.replay)
