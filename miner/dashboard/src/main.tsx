import { useCallback, useEffect, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";

type Session = { token: string; maxThreads: number; nodePort: number };
type Status = {
  phase: string;
  address: string;
  lines: string[];
  metrics: {
    rate: number | null;
    difficulty: string | null;
    accepted: number;
    temperature: string | null;
    cooling: boolean;
  };
};
type Reward = {
  height: number;
  amount_veth: number;
  confirmations: number;
  txid: string;
};
const tab = crypto.randomUUID();
async function request<T>(path: string, options?: RequestInit): Promise<T> {
  const res = await fetch("/api/" + path, options);
  const data = await res.json();
  if (!res.ok) throw new Error(data.error || "Dashboard request failed.");
  return data;
}
function veth(value: number) {
  const n = BigInt(value);
  return (
    (n / 100000000n).toString() +
    "." +
    (n % 100000000n).toString().padStart(8, "0")
  );
}
function App() {
  const [session, setSession] = useState<Session | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [own, setOwn] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [address, setAddress] = useState("");
  const [threads, setThreads] = useState(1);
  const [cpu, setCpu] = useState(50);
  const [memory, setMemory] = useState(512);
  const [limit, setLimit] = useState("");
  const [history, setHistory] = useState<Reward[] | null>(null);
  const active = status?.phase === "Running" || status?.phase === "Stopping";
  const action = useCallback(
    (path: string, data = {}) =>
      request<Status>(path, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ token: session?.token, tab, ...data }),
      }),
    [session],
  );
  useEffect(() => {
    request<Session>("session")
      .then(setSession)
      .catch((e) => setError(e.message));
  }, []);
  useEffect(() => {
    if (!session) return;
    let cancelled = false;
    let timer: number;
    async function refresh() {
      try {
        const s = own
          ? await action("heartbeat")
          : await request<Status>("state");
        if (!cancelled) {
          setStatus(s);
          if (s.phase !== "Running" && s.phase !== "Stopping") setOwn(false);
        }
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
      if (!cancelled) timer = window.setTimeout(refresh, 1500);
    }
    void refresh();
    const stopOnExit = () => {
      if (own)
        navigator.sendBeacon(
          "/api/stop",
          new Blob([JSON.stringify({ token: session.token, tab })], {
            type: "application/json",
          }),
        );
    };
    addEventListener("pagehide", stopOnExit);
    return () => {
      cancelled = true;
      clearTimeout(timer);
      removeEventListener("pagehide", stopOnExit);
    };
  }, [session, own, action]);
  async function start(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    setHistory(null);
    try {
      const s = await action("start", {
        address,
        threads,
        cpu,
        memory,
        maxTemp: limit ? Number(limit) : null,
      });
      setStatus(s);
      setOwn(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function stop() {
    setBusy(true);
    setError("");
    try {
      setStatus(await action("stop"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function loadHistory() {
    setError("");
    setHistory(null);
    try {
      setHistory(
        await request<Reward[]>(
          "history?address=" + encodeURIComponent(address),
        ),
      );
    } catch (e) {
      setError(String(e));
    }
  }
  const m = status?.metrics;
  return (
    <main>
      <header>
        <span className="brand">⬡ Orvethium</span>
        <span>Experimental testnet</span>
      </header>
      <section className="title">
        <div>
          <h1>Orvethium Miner</h1>
          <p>Foreground CPU mining on your local node.</p>
        </div>
        <output className="state">
          {m?.cooling && active ? "Cooling" : (status?.phase ?? "Connecting…")}
        </output>
      </section>
      <div className="metrics">
        {[
          ["Hash rate", m?.rate == null ? "—" : m.rate.toFixed(2) + " H/s"],
          ["Difficulty", m?.difficulty ?? "—"],
          ["Blocks accepted", m?.accepted ?? "—"],
          ["CPU temperature", m?.temperature ?? "Unavailable"],
        ].map(([label, value]) => (
          <div key={label}>
            <span>{label}</span>
            <strong>{value}</strong>
          </div>
        ))}
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="columns">
        <section className="card">
          <h2>Worker settings</h2>
          <form onSubmit={start}>
            <fieldset disabled={active || busy}>
              <label>
                Reward address
                <input
                  required
                  placeholder="orvt1…"
                  value={address}
                  pattern="orvt1[0-9a-f]{64}"
                  onChange={(e) => {
                    setAddress(e.target.value.trim());
                    setHistory(null);
                  }}
                />
              </label>
              <div className="fields">
                <label>
                  Worker threads
                  <input
                    type="number"
                    required
                    value={threads}
                    min="1"
                    max={session?.maxThreads ?? 1}
                    onChange={(e) => setThreads(Number(e.target.value))}
                  />
                </label>
                <label>
                  CPU per worker (%)
                  <input
                    type="number"
                    required
                    min="1"
                    max="100"
                    value={cpu}
                    onChange={(e) => setCpu(Number(e.target.value))}
                  />
                </label>
                <label>
                  Memory budget (MiB)
                  <input
                    type="number"
                    required
                    min={threads * 300}
                    max="32768"
                    value={memory}
                    onChange={(e) => setMemory(Number(e.target.value))}
                  />
                </label>
                <label>
                  Thermal limit (°C)
                  <input
                    type="number"
                    placeholder="Optional"
                    min="1"
                    max="110"
                    value={limit}
                    onChange={(e) => setLimit(e.target.value)}
                  />
                </label>
              </div>
            </fieldset>
            {active ? (
              <button
                className="primary"
                type="button"
                disabled={!own || busy || status?.phase === "Stopping"}
                onClick={stop}
              >
                Stop mining
              </button>
            ) : (
              <button className="primary" disabled={!session || busy}>
                Start mining
              </button>
            )}
            <p className="note">
              {active && !own
                ? "Controlled by another dashboard tab."
                : "Closing this tab stops its mining session."}
            </p>
          </form>
        </section>
        <section className="card">
          <h2>Miner output</h2>
          <p className="note">
            Local node {session ? "127.0.0.1:" + session.nodePort : "…"}
          </p>
          <pre aria-label="Miner output">
            {status?.lines.length
              ? status.lines.slice(-16).join("\n")
              : "Waiting for a mining session."}
          </pre>
        </section>
      </div>
      <section className="card history">
        <div className="heading">
          <h2>Mining rewards</h2>
          <button
            type="button"
            disabled={!/^orvt1[0-9a-f]{64}$/.test(address)}
            onClick={loadHistory}
          >
            Refresh rewards
          </button>
        </div>
        {history === null ? (
          <p className="note">
            Enter a reward address and refresh to see its active-chain payments.
          </p>
        ) : history.length === 0 ? (
          <p>No confirmed mining rewards for this address.</p>
        ) : (
          <div className="scroll">
            <table>
              <thead>
                <tr>
                  <th>Block</th>
                  <th>Reward (ORVM)</th>
                  <th>Confirmations</th>
                  <th>Coinbase transaction</th>
                </tr>
              </thead>
              <tbody>
                {history.map((r) => (
                  <tr key={r.txid}>
                    <td>{r.height}</td>
                    <td>{veth(r.amount_veth)}</td>
                    <td>{r.confirmations}</td>
                    <td>{r.txid}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
      <footer>Experimental ORVM has no guaranteed monetary value.</footer>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
