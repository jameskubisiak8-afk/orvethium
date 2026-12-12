#!/usr/bin/env python3
"""Verify remote sync and reconnection from a fresh, isolated Linux runner."""
import argparse
from datetime import datetime, timezone
import ipaddress
import json
import os
from pathlib import Path
import re
import runpy
import signal
import socket
import subprocess
import tempfile
import time

TOOLS = runpy.run_path(str(Path(__file__).with_name("three-node-test.py")))
META = TOOLS["ROOT"] / "tests/fixtures/soak-v1/metadata.json"


def source_address(peer):
    match = re.fullmatch(r"/ip4/([0-9.]+)/tcp/18732/p2p/([1-9A-HJ-NP-Za-km-z]{52})", peer)
    if not match or ipaddress.IPv4Address(match[1]) not in ipaddress.IPv4Network("100.64.0.0/10"):
        raise ValueError("Expected the test source's Tailscale IPv4 peer address")
    return match[1], match[2]


def verify(binary, peer):
    ip, source_id = source_address(peer)
    expected = json.loads(META.read_text())
    with tempfile.TemporaryDirectory(prefix="orvethium-wan-") as directory:
        node = TOOLS["Node"](binary, Path(directory), "follower")
        wait = TOOLS["eventually"]

        def ledger():
            status = node.api("status")
            return dict(height=status["height"], tip_hash=status["tip_hash"],
                        supply_veth=status["circulating_veth"],
                        recipient_veth=node.api("address/" + expected["recipient"])["balance_veth"])

        wanted = dict(height=48, tip_hash=expected["tip_hash"], supply_veth=expected["supply_veth"],
                      recipient_veth=expected["recipient_veth"])

        def verify_connection():
            wait(lambda: node.api("peers"), lambda ids: ids == [source_id], "mutual peer connection", 120)
            wait(lambda: node.api("status"), lambda s: s["tip_hash"] == wanted["tip_hash"], "block 48", 300)
            actual = ledger()
            if actual != wanted:
                raise RuntimeError(f"Remote ledger differs from the signed fixture: {actual}")
            return actual

        # This loopback-only relay makes it possible to cut just the test connection.
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        bootstrap = f"/ip4/127.0.0.1/tcp/{port}/p2p/{source_id}"
        def start_link():
            return subprocess.Popen(["socat", f"TCP4-LISTEN:{port},bind=127.0.0.1,reuseaddr,fork",
                                     f"TCP4:{ip}:18732"], start_new_session=True)

        def stop_link(link):
            os.killpg(link.pid, signal.SIGTERM)
            link.wait(timeout=10)

        link = start_link()
        try:
            node.start()
            genesis = node.api("status")
            if (genesis["height"], genesis["tip_hash"], node.api("peers")) != (0, expected["genesis"], []):
                raise RuntimeError("Follower did not start alone at the expected genesis")
            follower_id = genesis["peer_id"]
            if follower_id == source_id:
                raise RuntimeError("Expected distinct node identities")
            node.stop()
            started = time.monotonic()
            node.start(bootstrap)
            synced = verify_connection()
            initial_seconds = round(time.monotonic() - started, 3)
            # Give the independent source observer time to record each connected phase.
            time.sleep(8)
            stop_link(link)
            link = None
            wait(lambda: node.api("peers"), lambda ids: not ids, "observed disconnect", 60)
            disconnected = time.monotonic()
            time.sleep(8)
            if node.api("peers") or ledger() != wanted:
                raise RuntimeError("Follower failed its isolated ledger check")
            restored = time.monotonic()
            link = start_link()
            final = verify_connection()
            reconnect_seconds = round(time.monotonic() - restored, 3)
            time.sleep(8)
            if node.api("status")["peer_id"] != follower_id:
                raise RuntimeError("Follower identity changed during disconnect")
            return dict(utc=datetime.now(timezone.utc).isoformat(), genesis=genesis["tip_hash"],
                        source_id=source_id, follower_id=follower_id, initial=synced, final=final,
                        initial_sync_seconds=initial_seconds,
                        observed_isolation_seconds=round(restored-disconnected, 3),
                        reconnection_seconds=reconnect_seconds)
        finally:
            node.stop()
            if link is not None and link.poll() is None:
                stop_link(link)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    result = verify(args.binary.resolve(strict=True), os.environ["ORVETHIUM_WAN_PEER"])
    print("ORVETHIUM_WAN_RESULT=" + json.dumps(result, separators=(",", ":")), flush=True)
