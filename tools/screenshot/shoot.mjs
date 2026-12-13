// Fase 4 verification screenshots: real dashboard served by the Rust
// binary, seeded demo DB, 1440x900, console/network error capture.
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8765";
const OUT = new URL("../../screenshots/", import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });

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
  if (resp.status() >= 400)
    failedRequests.push(`${resp.status()} ${resp.url()}`);
});

await page.goto(BASE, { waitUntil: "domcontentloaded" });
await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
await page.evaluate(() => window.__hermesGraph.settle());
await page.waitForTimeout(600);

// 1. Main view: knowledge graph + active context panel.
await page.screenshot({ path: `${OUT}fase4-1-graph.png` });
console.log("shot 1: graph + active context, nodes =", await page.evaluate(() => window.__hermesGraph.nodeCount()));

// 2. Click the Hermes-Commander entity node -> slide-over inspector.
const pos = await page.evaluate(async () => {
  const graph = await (await fetch("/api/graph")).json();
  const node = graph.nodes.find((n) => n.name === "Hermes-Commander");
  return window.__hermesGraph.nodeScreenPos("entity", node.id);
});
await page.mouse.click(pos.x, pos.y);
await page.waitForSelector("aside[aria-label='Inspector']");
await page.waitForTimeout(700);
await page.screenshot({ path: `${OUT}fase4-2-inspector.png` });
console.log("shot 2: inspector");

// Close inspector, switch to Explorer, run a hybrid search.
await page.keyboard.press("Escape").catch(() => {});
await page.click("button[aria-label='Tutup inspector']");
await page.click("nav button:has-text('Explorer')");
await page.fill("input[aria-label='Kueri hybrid search']", "Dapodik sinkronisasi deadline");
await page.waitForTimeout(900);
// Polishing verification: open the Indonesian Vector explanation.
await page.hover("button[aria-label='Penjelasan skor VECTOR']");
await page.waitForSelector("[role='tooltip']");
await page.waitForTimeout(350);
await page.screenshot({ path: `${OUT}fase4-3-explorer.png` });
console.log("shot 3: explorer hybrid search + Vector tooltip");

console.log(JSON.stringify({ consoleErrors, failedRequests }, null, 2));
await browser.close();
process.exit(consoleErrors.length || failedRequests.length ? 1 : 0);
