import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import Markdown from "react-markdown";
import {
  ArrowDownToLine,
  ArrowRight,
  ArrowUpRight,
  Blocks,
  BookOpen,
  Check,
  ChevronRight,
  Copy,
  Cpu,
  ExternalLink,
  GitFork,
  Menu,
  Network,
  Pickaxe,
  Wallet,
  X,
} from "lucide-react";
import { Scan } from "./scan";
import whitepaper from "../../WHITEPAPER.md?raw";
import developer from "../../docs/DEVELOPERS.md?raw";
import consensus from "../../docs/CONSENSUS.md?raw";
import "./style.css";
const github = "https://github.com/jameskubisiak8-afk/orvethium";
function Brand() {
  return (
    <a href="#/" className="brand" aria-label="Orvethium home">
      <span className="mark" aria-hidden="true" />
      <span>Orvethium</span>
    </a>
  );
}
function Code({ children }: { children: string }) {
  const [state, set] = useState("");
  return (
    <div className="code">
      <pre>{children}</pre>
      <button
        aria-label="Copy command"
        onClick={() =>
          navigator.clipboard.writeText(children).then(
            () => set("Copied"),
            () => set("Select text to copy"),
          )
        }
      >
        {state === "Copied" ? <Check size={15} /> : <Copy size={15} />} {state}
      </button>
    </div>
  );
}
function Home() {
  return (
    <main>
      <section className="hero">
        <div
          className="heroart"
          role="img"
          aria-label="A sculpted gold Orvethium coin on volcanic rock"
        />
        <div className="herotext">
          <div className="eyebrow">
            <i /> Experimental testnet
          </div>
          <h1>
            The future of
            <br />
            <em>independent</em> value.
          </h1>
          <p>
            Orvethium is an independent, open-source digital currency secured by
            CPU proof of work.
          </p>
          <div className="actions">
            <a className="primary" href="#/wallet">
              <Wallet size={17} /> Get the wallet <ArrowRight size={16} />
            </a>
            <a className="secondary" href="#/explorer">
              Explore the chain <ArrowUpRight size={16} />
            </a>
          </div>
        </div>
      </section>
      <section className="protocol" aria-label="Protocol parameters">
        {[
          ["Supply ceiling", "21 million", "ORVM"],
          ["Block time target", "60", "seconds"],
          ["Proof of work", "RandomX", ""],
          ["Founder allocation", "0", "%"],
        ].map(([label, v, u]) => (
          <div key={label}>
            <span>{label}</span>
            <strong>
              {v} <small>{u}</small>
            </strong>
          </div>
        ))}
      </section>
      <section className="access">
        <div className="sectionline">
          <h2>Explore the network</h2>
          <a href="#/about" className="textlink">
            About Orvethium <ArrowRight size={15} />
          </a>
        </div>
        <div className="cards">
          {[
            {
              icon: Wallet,
              path: "wallet",
              title: "Orvethium Wallet",
              body: "Hold your keys, receive test coins, and sign payments on your device.",
            },
            {
              icon: Pickaxe,
              path: "mining",
              title: "CPU mining",
              body: "Contribute proof of work with the processor you already own.",
            },
            {
              icon: Blocks,
              path: "explorer",
              title: "Orvethium Scan",
              body: "Follow confirmed blocks, inspect transactions, and look up balances.",
            },
          ].map((c) => (
            <a className="card" key={c.path} href={"#/" + c.path}>
              <c.icon size={24} strokeWidth={1.4} />
              <h3>{c.title}</h3>
              <p>{c.body}</p>
              <ArrowUpRight size={18} className="card-arrow" />
            </a>
          ))}
        </div>
      </section>
    </main>
  );
}
function Mining() {
  const [addr, address] = useState("");
  const [threads, cpu] = useState(1);
  const [duty, setDuty] = useState(50);
  const valid = /^orvt1[a-f0-9]{64}$/.test(addr);
  return (
    <main className="inner">
      <div className="eyebrow">
        <Cpu size={15} /> Orvethium Miner
      </div>
      <h1>Start mining</h1>
      <p className="intro">
        Choose a reward address and a CPU budget for a foreground RandomX mining
        session.
      </p>
      <div className="panel">
        <h2>Configure your miner</h2>
        <label>
          Reward address
          <input
            placeholder="orvt1…"
            value={addr}
            onChange={(e) => address(e.target.value.trim())}
          />
        </label>
        <div className="fields">
          <label>
            Worker threads
            <input
              type="number"
              min={1}
              max={32}
              value={threads}
              onChange={(e) =>
                cpu(Math.min(32, Math.max(1, Number(e.target.value) || 1)))
              }
            />
          </label>
          <label>
            CPU per worker · {duty}%
            <input
              type="range"
              min={1}
              max={100}
              value={duty}
              onChange={(e) => setDuty(Number(e.target.value))}
            />
          </label>
        </div>
        {valid ? (
          <Code>
            {"cargo run -p orvethium-miner -- start --address " +
              addr +
              " --threads " +
              threads +
              " --cpu-percent " +
              duty +
              " --memory-mib " +
              Math.max(512, 300 * threads)}
          </Code>
        ) : (
          <p className="muted">
            Enter your testnet wallet address to generate the start command.
          </p>
        )}
      </div>
      <h2>Open the local mining dashboard</h2>
      <p>
        Build the Rust miner and start the dashboard on your computer. Open its
        printed loopback URL, enter your receiving address, then choose Start
        mining. The dashboard opens idle and displays the running worker’s hash
        rate and active-chain rewards.
      </p>
      <Code>
        {
          "cargo build --locked -p orvethium-miner\ncd miner/dashboard\nnpm ci && npm run build && npm start"
        }
      </Code>
      <h2>Run a terminal session</h2>
      <p>
        Start the node, then run the generated command from the repository. The
        miner displays its hash rate, current difficulty, accepted blocks, and
        CPU temperature on supported hardware. Press Ctrl+C to stop.
      </p>
      <Code>cargo run -p orvethium-node</Code>
      <a className="textlink" href="#/docs">
        Build prerequisites and node setup <ArrowRight size={16} />
      </a>
    </main>
  );
}
function WalletPage() {
  return (
    <main className="inner">
      <div className="eyebrow">
        <Wallet size={15} /> Desktop wallet
      </div>
      <h1>Orvethium Wallet</h1>
      <p className="intro">
        Create a testnet address, back up an encrypted wallet, and send ORVM
        through your own local node.
      </p>
      <div className="actions">
        <a
          className="primary"
          href={
            github +
            "/releases/download/v0.1.0-testnet.1/orvethium-wallet_0.1.0_amd64.deb"
          }
        >
          <ArrowDownToLine size={16} /> Download for Ubuntu x86-64
        </a>
        <a className="secondary" href={github + "/tree/main/wallet"}>
          Wallet source <ExternalLink size={15} />
        </a>
      </div>
      <div className="panel">
        <h2>Build the desktop app</h2>
        <p>
          Install Rust, Node.js 22.12 or later, CMake, and the Tauri 2
          prerequisites for your platform. Start the node before checking
          balances or sending payments.
        </p>
        <Code>{"cargo run -p orvethium-node"}</Code>
        <p>Open a second terminal in the repository.</p>
        <Code>{"cd wallet/desktop\nnpm ci\nnpm run tauri dev"}</Code>
        <a className="textlink" href="#/docs">
          Developer documentation <ArrowRight size={16} />
        </a>
      </div>
    </main>
  );
}
function About() {
  return (
    <main className="inner">
      <div className="eyebrow">
        <Network size={15} /> About the protocol
      </div>
      <h1>Independent by design.</h1>
      <p className="intro">
        Orvethium nodes maintain their own ledger, verify every spend, and
        select the valid branch with the most cumulative proof of work.
      </p>
      <div className="panel">
        <h2>One currency, eight decimals</h2>
        <p>
          One ORVM contains 100,000,000 Veth. The genesis block issues zero
          coins. Each of the first 1,050,000 paid blocks earns 10 ORVM plus
          transaction fees. Subsequent eras halve the subsidy in whole Veth.
        </p>
        <h2>Open participation</h2>
        <p>
          Run a node on your own computer, connect peers using libp2p, and mine
          with RandomX. Your wallet signs payments locally with Ed25519.
        </p>
        <a className="textlink" href="#/whitepaper">
          Read the whitepaper <ArrowRight size={16} />
        </a>
      </div>
    </main>
  );
}
function App() {
  const [route, setRoute] = useState(location.hash.slice(2));
  const [open, menu] = useState(false);
  useEffect(() => {
    const f = () => {
      setRoute(location.hash.slice(2));
      menu(false);
      window.scrollTo(0, 0);
    };
    window.addEventListener("hashchange", f);
    return () => window.removeEventListener("hashchange", f);
  }, []);
  const [page = "", query = ""] = route.split("/");
  const nav = [
    ["", "Overview"],
    ["explorer", "Explorer"],
    ["mining", "Mining"],
    ["docs", "Developers"],
  ];
  useEffect(() => {
    document.title =
      ({
        "": "Orvethium Network",
        wallet: "Orvethium Wallet",
        mining: "Start Mining",
        explorer: "Orvethium Scan",
        statistics: "Network Statistics",
        about: "About Orvethium",
        docs: "Developer Documentation",
        consensus: "Consensus Rules",
        whitepaper: "Whitepaper",
      }[page] ?? "Page unavailable") + (page ? " · Orvethium" : "");
  }, [page]);
  return (
    <div className="shell">
      <header>
        <Brand />
        <nav className={open ? "expanded" : ""} aria-label="Main navigation">
          {nav.map(([p, l]) => (
            <a key={p} className={page === p ? "active" : ""} href={"#/" + p}>
              {l}
            </a>
          ))}
          <a href={github}>
            GitHub <ArrowUpRight size={13} />
          </a>
        </nav>
        <a className="headwallet" href="#/wallet">
          <Wallet size={16} /> Get wallet
        </a>
        <button
          className="menubtn"
          aria-label="Toggle navigation"
          aria-expanded={open}
          onClick={() => menu(!open)}
        >
          {open ? <X /> : <Menu />}
        </button>
      </header>
      {page === "" ? (
        <Home />
      ) : page === "about" ? (
        <About />
      ) : page === "wallet" ? (
        <WalletPage />
      ) : page === "mining" ? (
        <Mining />
      ) : page === "explorer" || page === "statistics" ? (
        <Scan stats={page === "statistics"} query={query} />
      ) : ["docs", "consensus", "whitepaper"].includes(page) ? (
        <main className="inner article">
          <div className="eyebrow">
            <BookOpen size={15} /> Protocol library
          </div>
          <Markdown>
            {page === "whitepaper"
              ? whitepaper
              : page === "consensus"
                ? consensus
                : developer}
          </Markdown>
          <div className="doclinks">
            <a href="#/consensus">
              Consensus rules <ChevronRight size={16} />
            </a>
            <a href="#/whitepaper">
              Whitepaper <ChevronRight size={16} />
            </a>
            <a href="#/docs">
              Developer guide <ChevronRight size={16} />
            </a>
          </div>
        </main>
      ) : (
        <main className="inner">
          <h1>Page unavailable</h1>
          <a href="#/">Return to overview</a>
        </main>
      )}
      <footer>
        <div>
          <Brand />
          <p>
            Experimental cryptocurrency testnet.
            <br />
            ORVM has no guaranteed monetary value.
          </p>
        </div>
        <div className="footnav">
          <a href="#/about">About Orvethium</a>
          <a href="#/whitepaper">Whitepaper</a>
          <a href="#/statistics">Network statistics</a>
          <a href={github}>
            <GitFork size={14} /> GitHub repository
          </a>
        </div>
      </footer>
    </div>
  );
}
createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
