import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import http from "node:http";
import { availableParallelism } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const dist = path.join(here, "dist");
const nodePort = integer(Number(process.env.ORV_NODE_PORT ?? 18731), 1, 65535);
const listenPort = integer(
  Number(process.env.ORV_DASHBOARD_PORT ?? 18740),
  0,
  65535,
);
const maxThreads = Math.min(32, availableParallelism());
const token = randomBytes(32).toString("hex");
const addressPattern = /^orvt1[0-9a-f]{64}$/;
const targetDir = process.env.CARGO_TARGET_DIR || path.join(root, "target");
const filename =
  "orvethium-miner" + (process.platform === "win32" ? ".exe" : "");
const binary =
  process.env.ORV_MINER_BIN ||
  ["release", "debug"]
    .map((profile) => path.resolve(targetDir, profile, filename))
    .find(existsSync);

function reject(status, message) {
  throw Object.assign(new Error(message), { status });
}
function integer(value, min, max) {
  if (!Number.isSafeInteger(value) || value < min || value > max)
    reject(400, "Numeric setting is outside its allowed range.");
  return value;
}

const blankMetrics = () => ({
  rate: null,
  difficulty: null,
  accepted: 0,
  temperature: null,
  cooling: false,
});
let state = { phase: "Idle", address: "", lines: [], metrics: blankMetrics() };
let child = null;
let owner = null;
let heartbeat = 0;
let origin;

function append(line) {
  state.lines.push(line.slice(0, 1024));
  if (state.lines.length > 80) state.lines.shift();
  if (line.startsWith("Accepted block ")) state.metrics.accepted++;
  const match =
    /^(mining|cooling) \| ([\d.]+) H\/s \| difficulty (\d+) \| (\d+) accepted \| CPU (.+)$/.exec(
      line,
    );
  if (match) {
    Object.assign(state.metrics, {
      cooling: match[1] === "cooling",
      rate: Number(match[2]),
      difficulty: match[3],
      accepted: Number(match[4]),
      temperature: match[5] === "unavailable" ? null : match[5],
    });
  }
}

function stop(reason) {
  if (!child || state.phase === "Stopping") return;
  state.phase = "Stopping";
  append(reason);
  const current = child;
  current.stdin.end();
  const kill = setTimeout(() => {
    if (child === current) current.kill("SIGKILL");
  }, 6000);
  kill.unref();
}

function start(input) {
  if (child) reject(409, "A mining session is already active.");
  if (!addressPattern.test(input.address))
    reject(400, "Enter a testnet reward address.");
  const threads = integer(input.threads, 1, maxThreads);
  const cpu = integer(input.cpu, 1, 100);
  const memory = integer(input.memory, 300 * threads, 32768);
  const args = [
    "--node",
    "127.0.0.1:" + nodePort,
    "start",
    "--address",
    input.address,
    "--threads",
    String(threads),
    "--cpu-percent",
    String(cpu),
    "--memory-mib",
    String(memory),
    "--stop-on-stdin-close",
  ];
  if (input.maxTemp !== null)
    args.push("--max-temp", String(integer(input.maxTemp, 1, 110)));
  if (!binary || !existsSync(binary))
    reject(503, "Build the orvethium-miner binary first.");
  state = {
    phase: "Running",
    address: input.address,
    lines: [],
    metrics: blankMetrics(),
  };
  owner = input.tab;
  heartbeat = Date.now();
  const current = spawn(binary, args, {
    shell: false,
    stdio: ["pipe", "pipe", "pipe"],
    windowsHide: false,
  });
  child = current;
  for (const output of [current.stdout, current.stderr])
    createInterface({ input: output }).on("line", append);
  current.stdin.on("error", () => {}); // A child can exit between stop and pipe close.
  current.on("error", (e) => append(e.message));
  current.on("close", (code, signal) => {
    if (child !== current) return;
    append("Miner exited (" + (signal ?? code) + ").");
    owner = null;
    child = null;
    state.phase =
      code === 0 || state.phase === "Stopping" ? "Stopped" : "Failed";
  });
}

async function readAction(req) {
  if (
    req.headers.origin !== origin ||
    req.headers["content-type"]?.split(";")[0] !== "application/json"
  )
    reject(403, "A same-origin JSON action is required.");
  const chunks = [];
  let length = 0;
  for await (const chunk of req) {
    length += chunk.length;
    if (length > 4096) reject(413, "Request too large.");
    chunks.push(chunk);
  }
  let body;
  try {
    body = JSON.parse(Buffer.concat(chunks).toString());
  } catch {
    reject(400, "Invalid JSON.");
  }
  if (
    body?.token !== token ||
    typeof body.tab !== "string" ||
    !/^[a-zA-Z0-9-]{36}$/.test(body.tab)
  )
    reject(403, "Invalid session.");
  return body;
}

function json(res, value, status = 200) {
  res.writeHead(status, { "content-type": "application/json; charset=utf-8" });
  res.end(JSON.stringify(value));
}
async function handle(req, res) {
  res.setHeader("cache-control", "no-store");
  res.setHeader("x-content-type-options", "nosniff");
  res.setHeader("cross-origin-resource-policy", "same-origin");
  res.setHeader(
    "content-security-policy",
    "default-src 'self'; script-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
  );
  if (req.headers.host !== new URL(origin).host)
    reject(403, "Loopback Host required.");
  if (
    req.headers["sec-fetch-site"] === "cross-site" ||
    (req.headers.origin && req.headers.origin !== origin)
  )
    reject(403, "Same origin required.");
  const { pathname, searchParams } = new URL(req.url, origin);
  if (req.method === "POST") {
    const input = await readAction(req);
    if (pathname === "/api/start") start(input);
    else if (pathname === "/api/heartbeat" || pathname === "/api/stop") {
      if (child && input.tab !== owner)
        reject(409, "Active session belongs to another tab.");
      if (pathname === "/api/heartbeat") heartbeat = Date.now();
      else stop("Stop requested.");
    } else reject(404, "Unknown action.");
    return json(res, state);
  }
  if (req.method !== "GET") reject(405, "Unsupported method.");
  if (pathname === "/api/session")
    return json(res, { token, maxThreads, nodePort });
  if (pathname === "/api/state") return json(res, state);
  if (pathname === "/api/history") {
    const address = searchParams.get("address");
    if (!addressPattern.test(address ?? "")) reject(400, "Invalid address.");
    const response = await fetch(
      "http://127.0.0.1:" + nodePort + "/api/address/" + address,
      { signal: AbortSignal.timeout(5000), redirect: "error" },
    );
    if (!response.ok) reject(502, "Node could not read this address.");
    const account = await response.json();
    return json(
      res,
      account.transactions.filter((tx) => tx.kind === "coinbase"),
    );
  }
  if (
    pathname !== "/" &&
    !/^\/assets\/[A-Za-z0-9_.-]+\.(css|js)$/.test(pathname)
  )
    reject(404, "Unknown resource.");
  const file = path.join(
    dist,
    pathname === "/" ? "index.html" : pathname.slice(1),
  );
  const contents = await readFile(file).catch(() =>
    reject(404, "Build the dashboard with npm run build."),
  );
  res.setHeader(
    "content-type",
    file.endsWith(".js")
      ? "text/javascript"
      : file.endsWith(".css")
        ? "text/css"
        : "text/html; charset=utf-8",
  );
  res.end(contents);
}
const server = http.createServer((req, res) =>
  handle(req, res).catch((e) => {
    if (!res.headersSent)
      json(
        res,
        {
          error: e.status ? e.message : "Local node or dashboard unavailable.",
        },
        e.status || 503,
      );
  }),
);
server.requestTimeout = 10000;
server.headersTimeout = 8000;
server.listen(listenPort, "127.0.0.1", () => {
  origin = "http://127.0.0.1:" + server.address().port;
  console.log("Orvethium Miner dashboard " + origin + " (idle)");
});
setInterval(() => {
  if (child && Date.now() - heartbeat > 20000)
    stop("Control tab heartbeat expired.");
}, 1000).unref();
for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"])
  process.on(signal, () => {
    stop("Dashboard shutting down.");
    server.close();
    server.closeAllConnections();
  });
