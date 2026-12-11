import { useEffect, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { QRCodeSVG } from "qrcode.react";
import "./style.css";

type Entry = {
  txid: string;
  height: number | null;
  confirmations: number;
  incoming_veth: number;
  outgoing_veth: number;
  kind: string;
};
type Account = {
  available_veth: number;
  pending_in_veth: number;
  pending_out_veth: number;
  transactions: Entry[];
};
type Quote = { amount_veth: number; fee_veth: number; change_veth: number };
type Tab = "Overview" | "Receive" | "Send" | "Backup";
type Start = "unlock" | "create" | "restore";
const format = (veth: number) => {
  const v = BigInt(veth);
  const decimal = (v % 100000000n)
    .toString()
    .padStart(8, "0")
    .replace(/0+$/, "");
  return (
    (v / 100000000n).toLocaleString("en-US") + (decimal ? "." + decimal : "")
  );
};
const filters = [{ name: "Encrypted Orvethium wallet", extensions: ["orvw"] }];
function Mark() {
  return (
    <span className="mark" aria-hidden="true">
      <i />
      <b />
    </span>
  );
}
function Wallet() {
  const [ready, setReady] = useState(false),
    [exists, setExists] = useState(false);
  const [address, setAddress] = useState(""),
    [mode, setMode] = useState<Start>("unlock");
  const [tab, setTab] = useState<Tab>("Overview"),
    [account, setAccount] = useState<Account | null>(null);
  const [password, setPassword] = useState(""),
    [repeat, setRepeat] = useState("");
  const [node, setNode] = useState("http://127.0.0.1:18731"),
    [nodeDraft, setNodeDraft] = useState(node);
  const [recipient, setRecipient] = useState(""),
    [amount, setAmount] = useState(""),
    [quote, setQuote] = useState<Quote | null>(null);
  const [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [message, setMessage] = useState("");
  const [connection, setConnection] = useState(""),
    [refresh, setRefresh] = useState(0);

  useEffect(() => {
    invoke<boolean>("has_wallet")
      .then((v) => {
        setExists(v);
        setMode(v ? "unlock" : "create");
        setReady(true);
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    if (!address) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const data = await invoke<Account>("account", { node, address });
        if (active) {
          setAccount(data);
          setConnection("");
        }
      } catch (e) {
        if (active) {
          setAccount(null);
          setConnection(String(e));
        }
      }
      if (active) timer = setTimeout(poll, 10000);
    };
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [node, address, refresh]);

  const clear = () => {
    setError("");
    setMessage("");
    setPassword("");
    setRepeat("");
    setQuote(null);
  };
  const perform = async (event: FormEvent, action: () => Promise<void>) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setMessage("");
    setError("");
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      setPassword("");
      setRepeat("");
      setBusy(false);
    }
  };
  const enter = async () => {
    if (mode === "create" && repeat !== password)
      throw new Error("Passphrases must match.");
    const backup =
      mode === "restore" ? await open({ multiple: false, filters }) : null;
    if (mode === "restore" && !backup) return;
    const result = await invoke<string>("wallet_file", {
      action: mode,
      password,
      backup,
    });
    setAddress(result);
    setExists(true);
    setTab("Overview");
  };
  const changeTab = (t: Tab) => {
    clear();
    setTab(t);
  };
  const reviewOrSend = async () => {
    if (!quote) {
      setQuote(
        await invoke<Quote>("estimate", {
          node,
          from: address,
          to: recipient,
          amount,
        }),
      );
      return;
    }
    const txid = await invoke<string>("send", {
      node,
      to: recipient,
      amount,
      maxFee: quote.fee_veth,
      password,
    });
    setMessage("Submitted transaction " + txid);
    setQuote(null);
    setRecipient("");
    setAmount("");
    setRefresh((v) => v + 1);
  };
  const backUp = async () => {
    const backup = await save({
      defaultPath: "orvethium-backup.orvw",
      filters,
    });
    if (!backup) return;
    await invoke("wallet_file", { action: "backup", password, backup });
    setMessage("Verified encrypted backup saved.");
  };
  const passwordField = (label: string, creating = false) => (
    <label>
      {label}
      <input
        type="password"
        autoComplete={creating ? "new-password" : "current-password"}
        value={password}
        required
        minLength={creating ? 12 : 1}
        onChange={(e) => setPassword(e.target.value)}
      />
    </label>
  );
  return (
    <div className="shell">
      <header>
        <div className="brand">
          <Mark />
          <span>
            Orvethium <small>Wallet</small>
          </span>
        </div>
        <span className="network">
          <i />
          Experimental testnet
        </span>
        {address && (
          <button
            className="lock"
            disabled={busy}
            onClick={() => {
              setAddress("");
              setAccount(null);
              setConnection("");
              setMode("unlock");
              setRecipient("");
              setAmount("");
              clear();
            }}
          >
            Lock
          </button>
        )}
      </header>
      <main>
        {!address && (
          <section className="access">
            <div className="vault-emblem">
              <Mark />
            </div>
            <h1>
              {!ready
                ? "Opening wallet"
                : mode === "unlock"
                  ? "Unlock your wallet"
                  : mode === "restore"
                    ? "Restore a wallet"
                    : "Create your wallet"}
            </h1>
            <p>
              {mode === "create"
                ? "Your passphrase encrypts your keys on this device. Keep your passphrase with a separate encrypted backup."
                : mode === "restore"
                  ? "Select an encrypted Orvethium wallet backup and enter its original passphrase."
                  : "Enter your passphrase to view your receiving address and activity."}
            </p>
            {ready && (
              <form onSubmit={(e) => void perform(e, enter)}>
                {passwordField(
                  mode === "create"
                    ? "New passphrase · at least 12 characters"
                    : "Wallet passphrase",
                  mode === "create",
                )}
                {mode === "create" && (
                  <label>
                    Confirm passphrase
                    <input
                      required
                      type="password"
                      autoComplete="new-password"
                      value={repeat}
                      onChange={(e) => setRepeat(e.target.value)}
                    />
                  </label>
                )}
                <button disabled={busy} className="primary">
                  {busy
                    ? "Working…"
                    : mode === "restore"
                      ? "Choose backup and restore"
                      : mode === "create"
                        ? "Create encrypted wallet"
                        : "Unlock wallet"}
                </button>
              </form>
            )}
            {ready && !exists && (
              <button
                className="text"
                disabled={busy}
                onClick={() => {
                  clear();
                  setMode(mode === "create" ? "restore" : "create");
                }}
              >
                {mode === "create"
                  ? "Restore from backup"
                  : "Create a new wallet"}
              </button>
            )}
          </section>
        )}
        {address && (
          <>
            <nav aria-label="Wallet">
              <div>
                {(["Overview", "Receive", "Send", "Backup"] as Tab[]).map(
                  (t) => (
                    <button
                      className={t === tab ? "selected" : ""}
                      key={t}
                      disabled={busy}
                      aria-current={t === tab ? "page" : undefined}
                      onClick={() => changeTab(t)}
                    >
                      {t}
                    </button>
                  ),
                )}
              </div>
            </nav>
            {tab === "Overview" && (
              <>
                <h1>Wallet overview</h1>
                <section className="balance panel">
                  <span>Available balance</span>
                  <strong>
                    {account ? format(account.available_veth) : "—"}{" "}
                    <small>ORVM</small>
                  </strong>
                  <div className="pending">
                    <span>
                      Pending in{" "}
                      <b>{account ? format(account.pending_in_veth) : "—"}</b>
                    </span>
                    <span>
                      Pending out{" "}
                      <b>{account ? format(account.pending_out_veth) : "—"}</b>
                    </span>
                  </div>
                </section>
                <section className="history">
                  <h2>Activity</h2>
                  {account?.transactions.map((tx) => (
                    <article key={tx.txid}>
                      <div>
                        <strong>
                          {tx.kind === "coinbase"
                            ? "Mining reward"
                            : tx.incoming_veth >= tx.outgoing_veth
                              ? "Received"
                              : "Sent"}
                        </strong>
                        <code>{tx.txid}</code>
                      </div>
                      <div className="amount">
                        <b>
                          {tx.incoming_veth < tx.outgoing_veth ? "−" : "+"}
                          {format(
                            Math.abs(tx.incoming_veth - tx.outgoing_veth),
                          )}{" "}
                          ORVM
                        </b>
                        <small>
                          {tx.confirmations
                            ? tx.confirmations +
                              " confirmation" +
                              (tx.confirmations === 1 ? "" : "s")
                            : "Pending"}
                        </small>
                      </div>
                    </article>
                  ))}
                  {account && !account.transactions.length && (
                    <p>No transactions for this address.</p>
                  )}
                  {!account && (
                    <p>
                      {connection
                        ? "Activity unavailable while the node is offline."
                        : "Reading your local node…"}
                    </p>
                  )}
                </section>
              </>
            )}
            {tab === "Receive" && (
              <>
                <h1>Receive ORVM</h1>
                <section className="panel receive">
                  <div className="qr">
                    <QRCodeSVG
                      value={address}
                      size={168}
                      level="M"
                      marginSize={4}
                      title="Orvethium testnet receiving address"
                    />
                  </div>
                  <div>
                    <h2>Your receiving address</h2>
                    <p>
                      Share this address or its QR code to receive testnet ORVM.
                    </p>
                    <code>{address}</code>
                    <button
                      onClick={() => {
                        if (!navigator.clipboard) {
                          setError("Select and copy the address above.");
                          return;
                        }
                        void navigator.clipboard
                          .writeText(address)
                          .then(() => setMessage("Address copied."))
                          .catch(() =>
                            setError("Select and copy the address above."),
                          );
                      }}
                    >
                      Copy address
                    </button>
                  </div>
                </section>
              </>
            )}
            {tab === "Send" && (
              <>
                <h1>Send ORVM</h1>
                <form
                  className="panel form"
                  onSubmit={(e) => void perform(e, reviewOrSend)}
                >
                  <label>
                    Recipient address
                    <input
                      required
                      value={recipient}
                      onChange={(e) => {
                        setRecipient(e.target.value.trim());
                        setQuote(null);
                      }}
                      autoCapitalize="none"
                      spellCheck={false}
                    />
                  </label>
                  <label>
                    Amount in ORVM
                    <input
                      required
                      value={amount}
                      inputMode="decimal"
                      placeholder="0.00000000"
                      onChange={(e) => {
                        setAmount(e.target.value);
                        setQuote(null);
                      }}
                    />
                  </label>
                  {quote && (
                    <>
                      <div className="review">
                        <span>
                          Amount<b>{format(quote.amount_veth)} ORVM</b>
                        </span>
                        <span>
                          Network fee<b>{format(quote.fee_veth)} ORVM</b>
                        </span>
                        <span>
                          Total debit
                          <b>
                            {format(quote.amount_veth + quote.fee_veth)} ORVM
                          </b>
                        </span>
                      </div>
                      {passwordField("Passphrase to authorize payment")}
                    </>
                  )}
                  <button className="primary" disabled={busy}>
                    {busy
                      ? "Working…"
                      : quote
                        ? "Sign and send"
                        : "Review payment"}
                  </button>
                </form>
              </>
            )}
            {tab === "Backup" && (
              <>
                <h1>Back up your wallet</h1>
                <form
                  className="panel form"
                  onSubmit={(e) => void perform(e, backUp)}
                >
                  <h2>Encrypted backup</h2>
                  <p>
                    Choose a new file on a separate drive. You’ll need this file
                    and your passphrase to restore the wallet on another device.
                  </p>
                  {passwordField("Confirm wallet passphrase")}
                  <button className="primary" disabled={busy}>
                    {busy ? "Verifying…" : "Save encrypted backup"}
                  </button>
                </form>
              </>
            )}
            <details>
              <summary>Local node connection</summary>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  clear();
                  setAccount(null);
                  setNode(nodeDraft);
                  setRefresh((v) => v + 1);
                }}
              >
                <label>
                  Loopback HTTP address
                  <input
                    type="url"
                    value={nodeDraft}
                    onChange={(e) => setNodeDraft(e.target.value)}
                  />
                </label>
                <button disabled={busy}>Connect</button>
              </form>
            </details>
            {connection && (
              <p className="notice" role="status">
                Local node unavailable. {connection}
              </p>
            )}
          </>
        )}
        {error && (
          <p role="alert" className="notice error">
            {error}
          </p>
        )}
        {message && (
          <p role="status" className="notice">
            {message}
          </p>
        )}
      </main>
      <footer>
        Orvethium Network{" "}
        <span>Experimental currency with no guaranteed monetary value.</span>
      </footer>
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<Wallet />);
