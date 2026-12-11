import capture from "./recorded-testnet.json";
import React, { useEffect, useState } from "react";
import {
  Activity,
  ArrowRight,
  Box,
  Clock3,
  Coins,
  Cpu,
  Hash,
  Network,
  Search,
  Timer,
} from "lucide-react";

type Status = {
  height: number;
  circulating_veth: number;
  difficulty: number;
  hashrate_hs: number | null;
  connected_peers: number;
  next_halving_height: number;
  estimated_halving_seconds: number;
  mempool_count: number;
};
type Block = {
  height: number;
  hash: string;
  timestamp: number;
  transaction_count: number;
  reward_veth: number;
};
type Tx = {
  txid: string;
  height: number | null;
  amount_veth: number;
  confirmations: number;
  kind: string;
};
type Snapshot = { status: Status; blocks: Block[]; txs: Tx[]; peers: string[] };
type Detail = { kind: string; data: Record<string, unknown> };
const number = new Intl.NumberFormat("en-US");
export const money = (v: number) => {
  const n = BigInt(v);
  return (
    number.format(n / 100000000n) +
    (n % 100000000n
      ? "." + (n % 100000000n).toString().padStart(8, "0").replace(/0+$/, "")
      : "")
  );
};
const short = (s: string) => s.slice(0, 10) + "…" + s.slice(-8);
const seen = (n: number) => new Date(n * 1000).toLocaleString();
type Source = "node" | "recorded";
const hosted = location.hostname.endsWith(".github.io");
const records: Record<string, unknown> = capture.details;
const snapshot: Record<string, unknown> = capture;
async function read<T>(
  source: Source,
  path: string,
  signal: AbortSignal,
): Promise<T> {
  if (source === "recorded") {
    const lookup = path.startsWith("search/");
    const rows = lookup ? records : snapshot;
    const key = lookup ? decodeURIComponent(path.slice(7)) : path;
    if (!Object.hasOwn(rows, key))
      throw new Error("No matching record in this recorded session.");
    return rows[key] as T;
  }
  const base = hosted ? "http://127.0.0.1:18731/api/" : "/api/";
  const res = await fetch(base + path, { signal, cache: "no-store" });
  if (!res.ok)
    throw new Error(
      res.status === 404
        ? "No matching record on this node."
        : "Local node unavailable.",
    );
  return (await res.json()) as T;
}
function useSnapshot(source: Source) {
  const [result, setResult] = useState<{
    source: Source;
    data: Snapshot | null;
  } | null>(null);
  useEffect(() => {
    const c = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function load() {
      try {
        const [status, blocks, txs, peers] = await Promise.all([
          read<Status>(source, "status", c.signal),
          read<Block[]>(source, "blocks", c.signal),
          read<Tx[]>(source, "transactions", c.signal),
          read<string[]>(source, "peers", c.signal),
        ]);
        if (!c.signal.aborted) {
          setResult({ source, data: { status, blocks, txs, peers } });
        }
      } catch {
        if (!c.signal.aborted) {
          setResult({ source, data: null });
        }
      }
      if (!c.signal.aborted && source === "node")
        timer = setTimeout(load, 5000);
    }
    void load();
    return () => {
      c.abort();
      clearTimeout(timer);
    };
  }, [source]);
  return {
    data: result?.source === source ? result.data : null,
    error: result?.source === source && result.data === null,
  };
}
export function Scan({ stats, query }: { stats: boolean; query: string }) {
  const [source, select] = useState<Source>(() => {
    const previous = sessionStorage.getItem("orvt-scan-source");
    if (previous === "recorded" || previous === "node") return previous;
    return hosted ? "recorded" : "node";
  });
  const { data, error } = useSnapshot(source);
  const [term, setTerm] = useState(query);
  const [found, setFound] = useState<Detail | null>(null);
  const [message, setMessage] = useState("");
  useEffect(() => {
    const c = new AbortController();
    setTerm(query);
    setFound(null);
    setMessage("");
    if (query)
      read<Detail>(source, "search/" + encodeURIComponent(query), c.signal)
        .then((v) => {
          if (!c.signal.aborted) setFound(v);
        })
        .catch((e: Error) => {
          if (!c.signal.aborted) setMessage(e.message);
        });
    return () => c.abort();
  }, [query, source]);
  const s = data?.status;
  const link = (id: string) => "#/explorer/" + encodeURIComponent(id);
  const tiles = [
    { icon: Box, title: "Block height", value: s && number.format(s.height) },
    {
      icon: Coins,
      title: "Circulating supply",
      value: s && money(s.circulating_veth) + " ORVM",
    },
    {
      icon: Cpu,
      title: "Estimated hash rate",
      value:
        s &&
        (s.hashrate_hs === null
          ? "Measuring…"
          : number.format(s.hashrate_hs) + " H/s"),
    },
    {
      icon: Network,
      title: "Connected peers",
      value: s && number.format(s.connected_peers),
    },
    {
      icon: Hash,
      title: "Mining difficulty",
      value: s && number.format(s.difficulty),
    },
    {
      icon: Activity,
      title: "Pending transactions",
      value: s && number.format(s.mempool_count),
    },
    {
      icon: Timer,
      title: "Next halving height",
      value: s && number.format(s.next_halving_height),
    },
    {
      icon: Clock3,
      title: "Time to halving at target",
      value:
        s &&
        number.format(Math.ceil(s.estimated_halving_seconds / 86400)) + " days",
    },
  ];
  return (
    <main className="inner">
      <div className="eyebrow">
        <Activity size={14} /> Testnet observatory
      </div>
      <h1>{stats ? "Network statistics" : "Orvethium Scan"}</h1>
      <p className="intro">
        {stats
          ? "Inspect consensus parameters and activity on a verified chain."
          : "Search blocks, transactions, and addresses by their full identifier."}
      </p>
      <div className="sources" aria-label="Explorer data source">
        {(["node", "recorded"] as const).map((item) => (
          <button
            key={item}
            aria-pressed={source === item}
            onClick={() => {
              sessionStorage.setItem("orvt-scan-source", item);
              select(item);
            }}
          >
            {item === "node" ? "My local node" : "Recorded test session"}
          </button>
        ))}
      </div>
      {source === "recorded" && (
        <p className="notice">
          Archived ledger captured {new Date(capture.captured).toLocaleString()}
          . Two mined blocks include a confirmed 1.25 ORVM payment. All figures
          below describe that session.
        </p>
      )}
      {!stats && (
        <form
          className="search"
          onSubmit={(e) => {
            e.preventDefault();
            if (term.trim()) location.hash = link(term.trim());
          }}
        >
          <Search size={20} />
          <input
            value={term}
            onChange={(e) => setTerm(e.target.value)}
            aria-label="Block hash, transaction ID, or wallet address"
            placeholder="Block hash, transaction ID, or wallet address"
            required
            maxLength={80}
          />
          <button>
            Search <ArrowRight size={16} />
          </button>
        </form>
      )}
      {message && <p role="alert">{message}</p>}
      {query && !message && !found && <p role="status">Looking up record…</p>}
      {found && (
        <article className="record">
          <h2>{found.kind} details</h2>
          <dl>
            {Object.entries(found.data).map(([k, v]) => (
              <React.Fragment key={k}>
                <dt>{k.replaceAll("_", " ")}</dt>
                <dd>
                  {typeof v === "object" && v !== null ? (
                    <pre>{JSON.stringify(v, null, 2)}</pre>
                  ) : (
                    String(v ?? "Pending")
                  )}
                </dd>
              </React.Fragment>
            ))}
          </dl>
        </article>
      )}
      <div className="sectionline">
        <h2>Network overview</h2>
        <span className={"status " + (s && source === "node" ? "online" : "")}>
          {source === "recorded"
            ? "Archived data"
            : s
              ? "Node connected"
              : error
                ? "Node offline"
                : "Connecting…"}
        </span>
      </div>
      {error && (
        <p className="notice">
          Start your local node to view live chain data. On the hosted site,
          allow the browser to connect to 127.0.0.1:18731 or open Scan locally.{" "}
          <a href="#/docs">Node setup ↗</a>
        </p>
      )}
      <div className="tiles">
        {(stats ? tiles : tiles.slice(0, 4)).map((t) => (
          <div key={t.title}>
            <t.icon size={18} />
            <span>{t.title}</span>
            <strong>{t.value ?? "—"}</strong>
          </div>
        ))}
      </div>
      {stats ? (
        <>
          <h2>Connected nodes</h2>
          {data?.peers.length ? (
            <ul className="peer-list">
              {data.peers.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
          ) : (
            <p className="muted">
              {data
                ? "This node has no connected peers."
                : "Waiting for node data."}
            </p>
          )}
        </>
      ) : (
        <>
          <h2>Latest blocks</h2>
          <div className="tablewrap">
            <table>
              <thead>
                <tr>
                  <th>Height</th>
                  <th>Block hash</th>
                  <th>Timestamp</th>
                  <th>Transactions</th>
                  <th>Reward</th>
                </tr>
              </thead>
              <tbody>
                {data?.blocks.map((b) => (
                  <tr key={b.hash}>
                    <td>{b.height}</td>
                    <td>
                      <a href={link(b.hash)}>{short(b.hash)}</a>
                    </td>
                    <td>{seen(b.timestamp)}</td>
                    <td>{b.transaction_count}</td>
                    <td>{money(b.reward_veth)} ORVM</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <h2>Recent transactions</h2>
          <div className="tablewrap">
            <table>
              <thead>
                <tr>
                  <th>Transaction ID</th>
                  <th>Type</th>
                  <th>Total outputs</th>
                  <th>Confirmations</th>
                </tr>
              </thead>
              <tbody>
                {data?.txs.map((t) => (
                  <tr key={t.txid}>
                    <td>
                      <a href={link(t.txid)}>{short(t.txid)}</a>
                    </td>
                    <td>{t.kind}</td>
                    <td>{money(t.amount_veth)} ORVM</td>
                    <td>{t.confirmations}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {data && !data.txs.length && (
            <p className="muted">No transactions yet.</p>
          )}
          <a className="textlink" href="#/statistics">
            View all network statistics <ArrowRight size={16} />
          </a>
        </>
      )}
    </main>
  );
}
