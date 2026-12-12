#!/usr/bin/env python3
"""Write a finished monitoring window to its reserved line in the local roadmap."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import subprocess


def render(summary):
    duration = summary["elapsed_wall_seconds"] / 3600
    lines = [
        f"The observation window ended at {summary['ended_utc']} after {duration:.2f} wall-clock hours. "
        f"The monitor recorded {summary['sample_slots']} of {summary['expected_slots']} scheduled samples. "
        f"{len(summary['missing_slots'])} scheduled samples were missed and "
        f"{len(summary['error_slots'])} recorded samples reported errors.",
        "",
        "| Guest | Final height | Live SQLite at start | Live SQLite at end | Change |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for host in ("A", "B"):
        final = summary["final"].get(host, {})
        height = final.get("height", "Unavailable")
        first = summary["baseline"][host]["storage"]["total_bytes"]
        last = final.get("storage", {}).get("total_bytes")
        final_size = "Unavailable" if last is None else f"{last:,} bytes"
        growth = summary["live_storage_growth_bytes"].get(host, {}).get("total_bytes")
        change = "Unavailable" if growth is None else f"{growth:+,} bytes"
        lines.append(f"| {host} | {height} | {first:,} bytes | {final_size} | {change} |")
    outcome = "passed" if summary["complete"] else "incomplete or interrupted"
    final = "agreed" if summary["converged_at_end"] else "did not verify convergence"
    lines += ["", f"The sampled window was {outcome}. The two peers {final} at the final sample. "
              f"Peer loss occurred in {len(summary['disconnected_slots'])} observed samples and "
              f"tip divergence in {len(summary['divergent_slots'])}."]
    if summary["converged_at_end"]:
        lines.append(f"Both nodes reported block `{summary['final']['A']['tip_hash']}` "
                     f"and an issued supply of {summary['final']['A']['circulating_veth']:,} Veth.")
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summary", type=Path, required=True)
    parser.add_argument("--roadmap", type=Path, required=True)
    args = parser.parse_args()
    summary = json.loads(args.summary.read_text())
    # A run can only replace its own exact marker. git apply preserves unrelated edits.
    started = datetime.fromisoformat(summary["started_utc"]).strftime("%Y%m%dT%H%M%SZ")
    marker = f"<!-- orvethium-soak-pending:{started} -->"
    new_lines = render(summary)
    doc = args.roadmap.resolve(strict=True)
    lines = doc.read_text().splitlines()
    if marker not in lines and "\n".join(new_lines) in "\n".join(lines):
        return
    if lines.count(marker) != 1 or doc.name != "ROADMAP.md":
        raise SystemExit("Matching roadmap marker required. The measured summary is preserved.")
    number = lines.index(marker) + 1
    patch = "\n".join(["--- a/ROADMAP.md", "+++ b/ROADMAP.md",
                       f"@@ -{number},1 +{number},{len(new_lines)} @@", "-" + marker,
                       *["+" + line for line in new_lines], ""])
    subprocess.run(["git", "apply", "--unidiff-zero", "--whitespace=nowarn", "-"],
                   cwd=doc.parent, input=patch, text=True, check=True)


if __name__ == "__main__":
    main()
