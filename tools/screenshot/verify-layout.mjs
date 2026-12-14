// Verifikasi perbaikan layout v0.2.0: Graph full-height + Explorer scroll.
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";

const BASE = "http://127.0.0.1:8791";
const OUT = "/tmp/hms-test/shots/";
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch();
const errors = [];

for (const vp of [{ w: 1920, h: 1080 }, { w: 1366, h: 768 }]) {
  const page = await browser.newPage({ viewport: { width: vp.w, height: vp.h } });
  page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("requestfailed", (r) => errors.push(`reqfail ${r.url()}`));
  await page.goto(BASE, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => window.__hermesGraph?.nodeCount() > 0);
  await page.evaluate(() => window.__hermesGraph.settle());
  await page.waitForTimeout(700);
  const graphBox = await page.evaluate(() => {
    const c = document.querySelector("canvas").getBoundingClientRect();
    return { top: c.top, bottom: c.bottom, height: c.height, innerH: window.innerHeight };
  });
  console.log(`graph ${vp.w}x${vp.h}:`, JSON.stringify(graphBox));
  await page.screenshot({ path: `${OUT}graph-${vp.w}x${vp.h}.png` });

  await page.getByRole("button", { name: "Explorer" }).click();
  await page.waitForTimeout(600);
  const scrollInfo = await page.evaluate(() => {
    const scrollers = [...document.querySelectorAll("*")].filter(
      (el) => el.scrollHeight > el.clientHeight + 40 && getComputedStyle(el).overflowY === "auto");
    const el = scrollers[0];
    if (!el) return { found: false };
    const before = el.scrollTop;
    el.scrollTop = el.scrollHeight;
    return { found: true, scrollHeight: el.scrollHeight, clientHeight: el.clientHeight,
             before, after: el.scrollTop };
  });
  console.log(`explorer ${vp.w}x${vp.h}:`, JSON.stringify(scrollInfo));
  await page.waitForTimeout(400);
  await page.screenshot({ path: `${OUT}explorer-scrolled-${vp.w}x${vp.h}.png` });
  await page.close();
}
await browser.close();
console.log("JS errors:", JSON.stringify(errors));
