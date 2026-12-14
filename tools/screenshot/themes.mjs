// v0.3.0 theme verification: screenshot the graph in all four theme
// templates plus Explorer in the light theme, 1440x900, error capture.
// Usage: BASE_URL=http://127.0.0.1:8877 node themes.mjs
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

await page.goto(BASE, { waitUntil: "domcontentloaded" });
await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
await page.evaluate(() => window.__hermesGraph.settle());

for (const theme of ["neural", "light", "amber", "ocean"]) {
  await page.selectOption("select[aria-label='Tema dashboard']", theme);
  await page.waitForTimeout(500);
  const applied = await page.evaluate(() => ({
    attr: document.documentElement.dataset.theme,
    stored: localStorage.getItem("hms-theme"),
    bg: getComputedStyle(document.body).backgroundColor,
  }));
  await page.screenshot({ path: `${OUT}v0.3.0-tema-${theme}.png` });
  console.log(`tema ${theme}:`, JSON.stringify(applied));
}

// Explorer in the light theme (readability check).
await page.selectOption("select[aria-label='Tema dashboard']", "light");
await page.click("nav button:has-text('Explorer')");
await page.fill("input[aria-label='Kueri hybrid search']", "Dapodik sinkronisasi deadline");
await page.waitForTimeout(900);
await page.screenshot({ path: `${OUT}v0.3.0-tema-light-explorer.png` });
console.log("shot: explorer light");

// Persistence: reload keeps the stored theme.
await page.reload({ waitUntil: "domcontentloaded" });
await page.waitForTimeout(600);
console.log(
  "after reload data-theme =",
  await page.evaluate(() => document.documentElement.dataset.theme),
);

console.log("consoleErrors:", JSON.stringify(consoleErrors));
console.log("failedRequests:", JSON.stringify(failedRequests));
await browser.close();
