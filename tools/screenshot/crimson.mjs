// v0.3.1 Crimson Light verification: graph + explorer, 1440x900.
// Usage: BASE_URL=http://127.0.0.1:8877 node crimson.mjs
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
  if (resp.status() >= 400) failedRequests.push(`${resp.status()} ${resp.url()}`);
});

// Simulate a user who had Amber Console stored before the update.
await page.goto(BASE, { waitUntil: "domcontentloaded" });
await page.evaluate(() => localStorage.setItem("hms-theme", "amber"));
await page.reload({ waitUntil: "domcontentloaded" });
await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
await page.evaluate(() => window.__hermesGraph.settle());
await page.waitForTimeout(600);
const applied = await page.evaluate(() => ({
  attr: document.documentElement.dataset.theme,
  stored: localStorage.getItem("hms-theme"),
  bg: getComputedStyle(document.body).backgroundColor,
  picker: document.querySelector("select[aria-label='Tema dashboard']")?.selectedOptions[0]?.textContent,
}));
console.log("crimson graph:", JSON.stringify(applied));
await page.screenshot({ path: `${OUT}v0.3.1-tema-crimson.png` });

await page.getByRole("button", { name: "Explorer" }).click();
await page.waitForTimeout(800);
await page.screenshot({ path: `${OUT}v0.3.1-tema-crimson-explorer.png` });

console.log("consoleErrors:", JSON.stringify(consoleErrors));
console.log("failedRequests:", JSON.stringify(failedRequests));
await browser.close();
