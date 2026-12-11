import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright";
import { dashboard, launch, root, terminate } from "./support.mjs";

if (!process.argv.includes("--mine"))
  throw new Error("Pass --mine to explicitly enable one test mining worker.");
const temp = await mkdtemp(path.join(tmpdir(), "orv-dashboard-"));
const target = process.env.ORV_BIN_DIR || path.join(root, "target", "debug");
const suffix = process.platform === "win32" ? ".exe" : "";
const address =
  "orvt1d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
let node, server, browser;
try {
  node = await launch(
    path.join(target, "orvethium-node" + suffix),
    [
      "--db",
      path.join(temp, "chain.sqlite"),
      "--http",
      "127.0.0.1:0",
      "--listen",
      "/ip4/127.0.0.1/tcp/0",
      "--no-mdns",
    ],
    {},
    /local API http:\/\/127\.0\.0\.1:(\d+)/,
  );
  server = await dashboard({
    ORV_NODE_PORT: node.match[1],
    ORV_MINER_BIN: path.join(target, "orvethium-miner" + suffix),
  });
  const base = server.match[1];
  browser = await chromium.launch();
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(base);
  await page.getByText("Idle", { exact: true }).waitFor();
  await page.getByLabel("Reward address").fill(address);
  await page.getByLabel("CPU per worker (%)").fill("100");
  await page.getByRole("button", { name: "Start mining" }).click();
  await page.waitForFunction(
    () =>
      document.querySelector("pre")?.textContent.includes("Accepted block "),
    {},
    { timeout: 90000 },
  );
  await page.getByRole("button", { name: "Stop mining" }).click();
  await page.getByText("Stopped", { exact: true }).waitFor({ timeout: 15000 });
  await page.getByRole("button", { name: "Refresh rewards" }).click();
  await page.locator("tbody td").first().waitFor();
  const state = await (await fetch(base + "/api/state")).json();
  assert(state.metrics.accepted >= 1);
  assert.match(await page.locator("tbody").innerText(), /10\.00000000/);
  await page.getByRole("button", { name: "Start mining" }).click();
  await page.getByText("Running", { exact: true }).waitFor();
  await page.close();
  const expired = Date.now() + 35000;
  while (
    (await (await fetch(base + "/api/state")).json()).phase !== "Stopped"
  ) {
    assert(Date.now() < expired, "Leaving the tab did not stop mining");
    await delay(250);
  }
  assert.deepEqual(errors, []);
  console.log(
    "Browser start, accepted RandomX work, stop, confirmed rewards and tab-close shutdown passed.",
  );
} finally {
  if (browser) await browser.close();
  await terminate(server?.child);
  await terminate(node?.child);
  await rm(temp, { recursive: true, force: true });
}
