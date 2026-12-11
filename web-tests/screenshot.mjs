// Captures a screenshot of the editor to eyeball the result.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/Outline.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";
const out = process.argv[4] ?? "/tmp/s2e-editor.png";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.goto(url, { waitUntil: "load" });
await page.setInputFiles("input[type=file]", file);
await page.getByRole("button", { name: "Open editor" }).click();
await page.waitForFunction(() => document.querySelector("#page-image")?.naturalWidth > 0, null, {
  timeout: 120000,
});
await page.waitForTimeout(1500);
await page.screenshot({ path: out, fullPage: false });
console.log(out);
await browser.close();
