#!/usr/bin/env python3
"""Measure a running testnet node or its stopped SQLite ledger. Outputs one JSON record."""
import argparse
from contextlib import closing
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import sqlite3
import sys
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, build_opener

GENESIS = "92807ac79a09d82953a84a4b683bd0bb84cc01f6dcda46c5539b3b9ee57560f1"
NETWORK = "orvethium-testnet-v1"
HTTP = build_opener(ProxyHandler({}))


def check(condition, message):
    if not condition:
        raise ValueError(message)


def api(rpc, endpoint):
    with HTTP.open(rpc + "/api/" + endpoint, timeout=5) as response:
        return json.load(response)


def storage(db):
    sizes = {}
    allocated = 0
    for field, suffix in (("db_bytes", ""), ("wal_bytes", "-wal"), ("shm_bytes", "-shm")):
        try:
            stat = Path(str(db) + suffix).stat()
        except FileNotFoundError:
            if not suffix:
                raise
            sizes[field] = 0
        else:
            sizes[field] = stat.st_size
            allocated += stat.st_blocks * 512
    sizes["total_bytes"] = sum(sizes.values())
    sizes["allocated_bytes"] = allocated
    return sizes


def live(db, rpc, pid):
    # The node owns an exclusive SQLite connection. Sample file metadata only.
    keys = ("height", "tip_hash", "circulating_veth", "peer_id", "connected_peers")
    for _ in range(4):
        before = api(rpc, "status")
        peers = sorted(api(rpc, "peers"))
        sizes = storage(db)
        after = api(rpc, "status")
        if all(before[k] == after[k] for k in keys) and len(peers) == after["connected_peers"]:
            break
    else:
        raise RuntimeError("node state changed throughout sampling; retry")
    result = {k: after[k] for k in keys}
    result.update(peers=peers, storage=sizes)
    if pid is not None:
        rss_pages = int(Path(f"/proc/{pid}/statm").read_text().split()[1])
        result["rss_bytes"] = rss_pages * os.sysconf("SC_PAGE_SIZE")
    return result


def ledger_state(conn):
    integrity = conn.execute("PRAGMA integrity_check").fetchall()
    check(integrity == [("ok",)], f"SQLite integrity check failed: {integrity[:1]}")
    for table, names in (("metadata", ["key", "value"]), ("blocks", ["seq", "hash", "body"])):
        actual = [row[1] for row in conn.execute(f"PRAGMA table_info({table})")]
        check(actual == names, f"unexpected {table} schema")
    meta = dict(conn.execute("SELECT key,value FROM metadata"))
    check(meta.get("genesis") == GENESIS and meta.get("network") == NETWORK, "network metadata mismatch")
    count, payload = conn.execute("SELECT count(*),coalesce(sum(length(body)),0) FROM blocks").fetchone()
    check(int(meta["count"]) == count, "stored block count disagrees with metadata")
    tip = cursor = meta["tip"]
    height = 0
    expected_height = 0
    # Stored blocks include side branches. Check the active path down to genesis.
    while cursor != GENESIS:
        check(re.fullmatch(r"[0-9a-f]{64}", cursor), "malformed active block ID")
        row = conn.execute("SELECT body FROM blocks WHERE hash=?", (cursor,)).fetchone()
        check(row is not None, "missing active-chain block")
        header = json.loads(row[0])["header"]
        if height == 0:
            expected_height = header["height"]
            check(type(expected_height) is int and 0 < expected_height <= count, "invalid tip height")
        check(header["height"] == expected_height - height, "broken active-chain heights")
        height += 1
        check(height <= expected_height, "cyclic active chain")
        cursor = header["previous"]
    check(height == expected_height and (height > 0 or count == 0), "inconsistent active tip")
    return dict(height=height, tip_hash=tip, stored_blocks=count, block_body_bytes=payload,
                genesis_hash=GENESIS, network=NETWORK, integrity="ok")


def cold(db, rpc):
    try:
        api(rpc, "status")
    except HTTPError as exc:
        raise ValueError("RPC is serving requests; stop the node for a cold sample") from exc
    except (URLError, TimeoutError):
        pass
    else:
        raise ValueError("node RPC is live; stop the node for a cold sample")
    # mode=rw refuses to initialize a missing database. EXCLUSIVE guards a node
    # on another port or one replaying its history before its RPC server starts.
    uri = db.resolve().as_uri() + "?mode=rw"
    with closing(sqlite3.connect(uri, uri=True, timeout=0.5)) as conn:
        conn.execute("PRAGMA locking_mode=EXCLUSIVE")
        conn.execute("BEGIN EXCLUSIVE")
        check(conn.execute("PRAGMA journal_mode").fetchone()[0] == "wal", "unexpected journal mode")
        result = ledger_state(conn)
        conn.commit()
        busy, _, _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone()
        check(busy == 0, "checkpoint was busy")
        result.update(page_size=conn.execute("PRAGMA page_size").fetchone()[0],
                      page_count=conn.execute("PRAGMA page_count").fetchone()[0],
                      freelist_pages=conn.execute("PRAGMA freelist_count").fetchone()[0])
    result["storage"] = storage(db)
    check(result["storage"]["wal_bytes"] == 0, "WAL still contains frames; retry after shutdown")
    check(result["page_size"] * result["page_count"] == result["storage"]["db_bytes"], "file size disagrees with page count")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("live", "cold"))
    parser.add_argument("--db", type=Path, required=True)
    parser.add_argument("--rpc", default="http://127.0.0.1:18731")
    parser.add_argument("--pid", type=int, help="node PID for Linux RSS sampling in live mode")
    args = parser.parse_args()
    url = urlsplit(args.rpc.rstrip("/"))
    check(url.scheme == "http" and url.hostname in ("127.0.0.1", "::1") and url.port and
          not any((url.username, url.password, url.path, url.query, url.fragment)), "expected numeric loopback RPC URL and port")
    check(args.pid is None or (args.mode == "live" and args.pid > 0), "--pid requires live mode and a positive process ID")
    result = live(args.db, url.geturl(), args.pid) if args.mode == "live" else cold(args.db, url.geturl())
    result.update(mode=args.mode, utc=datetime.now(timezone.utc).isoformat(timespec="milliseconds"))
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, RuntimeError, sqlite3.Error) as exc:
        sys.exit(f"soak observer: {exc}")
