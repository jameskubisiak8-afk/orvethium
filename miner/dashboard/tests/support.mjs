import { spawn } from "node:child_process";
import { once } from "node:events";
import { fileURLToPath } from "node:url";
export const root = fileURLToPath(new URL("../../../", import.meta.url));
export async function launch(bin, args, env, ready) {
  const child = spawn(bin, args, {
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let transcript = "";
  try {
    const match = await new Promise((resolve, reject) => {
      const timer = setTimeout(
        () =>
          reject(new Error("Timed out launching " + bin + ": " + transcript)),
        20000,
      );
      function read(chunk) {
        transcript = (transcript + chunk).slice(-12000);
        const found = ready.exec(transcript);
        if (found) {
          clearTimeout(timer);
          resolve(found);
        }
      }
      child.stdout.on("data", read);
      child.stderr.on("data", read);
      child.once("error", (e) => {
        clearTimeout(timer);
        reject(e);
      });
      child.once("exit", () => {
        clearTimeout(timer);
        reject(new Error(bin + " exited: " + transcript));
      });
    });
    return { child, match };
  } catch (e) {
    await terminate(child);
    throw e;
  }
}
export async function terminate(child) {
  if (!child?.pid || child.exitCode !== null || child.signalCode !== null)
    return;
  const done = once(child, "exit");
  child.kill("SIGTERM");
  const force = setTimeout(() => child.kill("SIGKILL"), 7000);
  try {
    await done;
  } finally {
    clearTimeout(force);
  }
}
export function dashboard(env = {}) {
  return launch(
    process.execPath,
    [fileURLToPath(new URL("../server.mjs", import.meta.url))],
    { ORV_DASHBOARD_PORT: "0", ...env },
    /dashboard (http:\/\/127\.0\.0\.1:\d+) \(idle\)/,
  );
}
