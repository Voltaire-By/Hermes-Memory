// Auth prompt verification: server with HERMES_MEMORY_TOKEN active.
// Shell must load, API 401 -> modal -> enter token -> dashboard live.
import { chromium } from "playwright-core";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8766";
const TOKEN = process.env.DEMO_TOKEN ?? "token-demo-uji";
const OUT = new URL("../../screenshots/", import.meta.url).pathname;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const errors = [];
page.on("pageerror", (err) => errors.push(err.message));

await page.goto(BASE, { waitUntil: "networkidle" });
await page.waitForSelector("[aria-label='Autentikasi dashboard']");
await page.screenshot({ path: `${OUT}fase4-4-auth.png` });
console.log("auth modal shown on 401");

await page.fill("input[aria-label='Bearer token']", TOKEN);
await page.click("button:has-text('Buka dashboard')");
await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
const stored = await page.evaluate(() => localStorage.getItem("hermes-memory-token"));
console.log("dashboard live after token; localStorage saved:", stored === TOKEN);
console.log(JSON.stringify({ pageErrors: errors }));
await browser.close();
process.exit(errors.length || stored !== TOKEN ? 1 : 0);
