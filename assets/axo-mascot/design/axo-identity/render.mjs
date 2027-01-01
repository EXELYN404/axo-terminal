#!/usr/bin/env node
// Renders the icon set and splash frames from icon.html and splash.html, so the
// artwork stays in one place (the HTML) and every PNG is reproducible.
//
//   node design/axo-identity/render.mjs
//
// Needs the design directory on a local HTTP server, because splash.html loads
// its SVGs with fetch():
//
//   AXO_STUB_STATIC=design/axo-identity PORT=12001 HOST=0.0.0.0 \
//     node scripts/dev-openai-stub.mjs
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";

const base = process.env.AXO_DESIGN_URL ?? "http://127.0.0.1:12001";
const out = new URL("./out/", import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const icons = [
  { file: "icon-1024.png", size: 1024, variant: "full" },
  { file: "icon-512.png", size: 512, variant: "full" },
  { file: "icon-round-512.png", size: 512, variant: "full", round: true },
  { file: "icon-192.png", size: 192, variant: "full" },
  { file: "icon-144.png", size: 144, variant: "full" },
  { file: "icon-96.png", size: 96, variant: "full" },
  { file: "icon-72.png", size: 72, variant: "full" },
  { file: "icon-48.png", size: 48, variant: "full" },
  { file: "adaptive-foreground-432.png", size: 432, variant: "foreground" },
  { file: "adaptive-background-432.png", size: 432, variant: "background" },
  { file: "monochrome-432.png", size: 432, variant: "mono" },
];

const frames = [0, 110, 220, 320, 450, 560, 650, 900];

const browser = await chromium.launch({
  executablePath: "/usr/bin/chromium",
  args: ["--no-sandbox"],
});

for (const icon of icons) {
  const page = await browser.newPage({
    viewport: { width: icon.size + 40, height: icon.size + 40 },
  });
  const query = new URLSearchParams({
    size: String(icon.size),
    variant: icon.variant,
  });
  if (icon.round) query.set("round", "1");
  await page.goto(`${base}/icon.html?${query}`);
  await page.evaluate(() => window.__ready);
  await page.waitForTimeout(250);
  await page.locator("#stage").screenshot({
    path: `${out}${icon.file}`,
    omitBackground: icon.variant !== "full" || icon.round,
  });
  await page.close();
}

for (const time of frames) {
  const page = await browser.newPage({ deviceScaleFactor: 2 });
  await page.goto(`${base}/splash.html?t=${time}&screen=back`);
  await page.waitForFunction(() => window.__splashReady === true);
  await page.waitForTimeout(350);
  await page
    .locator(".phone")
    .screenshot({ path: `${out}splash-${time}ms.png` });
  await page.close();
}

{
  const page = await browser.newPage({
    viewport: { width: 375, height: 812 },
    deviceScaleFactor: 2,
  });
  await page.goto(`${base}/splash.html?t=900&screen=back&bare=1`);
  await page.waitForFunction(() => window.__splashReady === true);
  await page.waitForTimeout(350);
  await page
    .locator(".phone")
    .screenshot({ path: `${out}splash-lockup.png` });
  await page.close();
}

await browser.close();
console.log(
  `rendered ${icons.length} icons, ${frames.length} splash frames and the lockup into ${out}`,
);
