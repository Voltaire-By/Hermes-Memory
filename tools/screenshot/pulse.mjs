// Live Neural Pulse verification: dashboard open in headless
// Chromium while real MCP tool calls (memory_search recall from
// telegram, memory_add write) hit the same Rust binary; the graph
// must light up with electric flow along the used edges.
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8765";
const OUT = new URL("../../screenshots/", import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });

async function mcpCall(name, args) {
  const headers = {
    "content-type": "application/json",
    accept: "application/json, text/event-stream",
  };
  const init = await fetch(`${BASE}/mcp`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "initialize",
      params: {
        protocolVersion: "2025-03-26",
        capabilities: {},
        clientInfo: { name: "pulse-verify", version: "1.0" },
      },
    }),
  });
  const session = init.headers.get("mcp-session-id");
  await init.text();
  const h2 = { ...headers, "mcp-session-id": session };
  await fetch(`${BASE}/mcp`, {
    method: "POST",
    headers: h2,
    body: JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }),
  });
  const resp = await fetch(`${BASE}/mcp`, {
    method: "POST",
    headers: h2,
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 2,
      method: "tools/call",
      params: { name, arguments: args },
    }),
  });
  const text = await resp.text();
  if (!resp.ok) throw new Error(`MCP ${name} HTTP ${resp.status}: ${text.slice(0, 200)}`);
  return text;
}

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const consoleErrors = [];
const failedRequests = [];
page.on("console", (msg) => {
  if (msg.type() === "error") consoleErrors.push(msg.text());
});
page.on("pageerror", (err) => consoleErrors.push(`pageerror: ${err.message}`));
page.on("requestfailed", (req) =>
  failedRequests.push(`${req.method()} ${req.url()} ${req.failure()?.errorText}`),
);
page.on("response", (resp) => {
  if (resp.status() >= 400) failedRequests.push(`${resp.status()} ${resp.url()}`);
});

await page.goto(BASE, { waitUntil: "domcontentloaded" });
await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
await page.evaluate(() => window.__hermesGraph.settle());
await page.waitForTimeout(700);

// 1. Recall pulse (cyan): Hermes searching from Telegram.
await mcpCall("memory_search", {
  query: "Dapodik sinkronisasi Hermes",
  origin_channel: "telegram",
  model: "model-a",
  limit: 5,
});
await page.waitForTimeout(520);
const recallPulses = await page.evaluate(() => window.__hermesGraph.pulseCount());
await page.screenshot({ path: `${OUT}fase4-pulse-recall.png` });
console.log("shot recall: active pulses =", recallPulses);
await page.waitForTimeout(2400);

// 2. Write pulse (emerald): Hermes storing a new memory + relation.
await mcpCall("memory_add", {
  content:
    "Live Neural Pulse aktif: dashboard menyala cyan saat Hermes mengingat dan emerald saat Hermes menyimpan memori baru.",
  namespace: "SYSTEM",
  channel: "telegram",
  model: "model-a",
  importance: 0.9,
  tags: ["pulse", "dashboard"],
  entities: [
    { name: "Hermes-Commander", type: "tool" },
    { name: "Live Neural Pulse", type: "concept" },
  ],
  relations: [
    { source: "Hermes-Commander", target: "Live Neural Pulse", type: "mengaktifkan" },
  ],
});
await page.waitForTimeout(520);
const writePulses = await page.evaluate(() => window.__hermesGraph.pulseCount());
await page.screenshot({ path: `${OUT}fase4-pulse-write.png` });
console.log("shot write: active pulses =", writePulses);

console.log(JSON.stringify({ consoleErrors, failedRequests, recallPulses, writePulses }, null, 2));
await browser.close();
process.exit(
  consoleErrors.length || failedRequests.length || recallPulses === 0 || writePulses === 0 ? 1 : 0,
);
