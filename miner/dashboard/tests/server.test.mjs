import assert from "node:assert/strict";
import { test } from "node:test";
import { dashboard, terminate } from "./support.mjs";
test("dashboard starts idle, serves its build and requires a local control session", async () => {
  const { child, match } = await dashboard();
  const base = match[1];
  try {
    assert.match(await (await fetch(base)).text(), /Orvethium Miner/);
    assert.equal(
      (await (await fetch(base + "/api/state")).json()).phase,
      "Idle",
    );
    const { token } = await (await fetch(base + "/api/session")).json();
    const headers = { "content-type": "application/json", origin: base };
    const body = JSON.stringify({
      token,
      tab: crypto.randomUUID(),
      address: "invalid",
    });
    assert.equal(
      (await fetch(base + "/api/start", { method: "POST", headers, body }))
        .status,
      400,
    );
    assert.equal(
      (
        await fetch(base + "/api/start", {
          method: "POST",
          headers: { ...headers, origin: "null" },
          body,
        })
      ).status,
      403,
    );
    assert.equal(
      (
        await fetch(base + "/api/start", {
          method: "POST",
          headers,
          body: "{}",
        })
      ).status,
      403,
    );
    assert.equal(
      (await (await fetch(base + "/api/state")).json()).phase,
      "Idle",
    );
  } finally {
    await terminate(child);
  }
});
