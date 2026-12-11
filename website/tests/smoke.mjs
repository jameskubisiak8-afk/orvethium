import assert from "node:assert/strict";
import { chromium } from "playwright";
import { preview } from "vite";

const recordedTx =
  "46fec2d093de6ef52ba272632d4b866564dab06d3e2620b4aacdc02ebc5d09bf";
const server = await preview({ preview: { port: 0, host: "127.0.0.1" } });
let browser;
try {
  const root = server.resolvedUrls.local[0];
  browser = await chromium.launch();
  const page = await browser.newPage({
    viewport: { width: 1440, height: 1000 },
  });
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(root);
  await page
    .getByRole("heading", { name: "The future of independent value." })
    .waitFor();
  await page.getByRole("link", { name: "Explore the chain" }).click();
  await page.getByRole("button", { name: "Recorded test session" }).click();
  await page.getByText("Archived data", { exact: true }).waitFor();
  await page.getByText("20 ORVM", { exact: true }).waitFor();
  assert.equal(await page.locator("tbody").first().locator("tr").count(), 3);
  await page.getByRole("textbox").fill(recordedTx);
  await page.getByRole("button", { name: "Search" }).click();
  await page.getByRole("heading", { name: "transaction details" }).waitFor();
  if (process.argv.includes("--live")) {
    // Requires the persisted integration-test ledger on the default RPC port.
    await page.getByRole("button", { name: "My local node" }).click();
    await page.getByText("Node connected", { exact: true }).waitFor();
    await page.getByRole("heading", { name: "transaction details" }).waitFor();
    await page.getByText("20 ORVM", { exact: true }).waitFor();
    assert.equal(await page.locator("tbody").first().locator("tr").count(), 3);
  }
  for (const [route, title] of Object.entries({
    mining: "Start mining",
    wallet: "Orvethium Wallet",
    about: "Independent by design.",
    whitepaper: "Orvethium",
    docs: "Developer documentation",
    consensus: "Orvethium experimental testnet v1",
    statistics: "Network statistics",
  })) {
    await page.goto(root + "#/" + route);
    await page
      .getByRole("heading", { name: title, exact: true })
      .first()
      .waitFor();
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(root);
  await page.getByRole("button", { name: "Toggle navigation" }).click();
  await page
    .getByRole("navigation")
    .getByRole("link", { name: "Explorer" })
    .click();
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  await page.route("**/api/**", (route) => route.fulfill({ status: 503 }));
  await page.getByRole("button", { name: "My local node" }).click();
  await page.getByText("Node offline", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Recorded test session" }).click();
  await page.getByText("Archived data", { exact: true }).waitFor();
  assert.deepEqual(errors, []);
  console.log(
    "Website navigation, mobile layout, archived lookup and offline state passed.",
  );
} finally {
  await browser?.close();
  await server.close();
}
