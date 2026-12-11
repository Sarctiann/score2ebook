// Probes the vendored Tesseract.js module inside the page.
import { chromium } from "playwright-core";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 300)));
page.on("pageerror", (error) => console.log("[pageerror]", String(error).slice(0, 400)));

await page.goto("http://localhost:5173/", { waitUntil: "load" });
const result = await page.evaluate(async () => {
  const started = Date.now();
  try {
    const mod = await import("/vendor/tesseract/tesseract.esm.min.js");
    return { ok: true, exports: Object.keys(mod), keys: Object.keys(mod.default || {}).slice(0, 15), ms: Date.now() - started };
  } catch (error) {
    return { ok: false, error: String((error && error.stack) || error), ms: Date.now() - started };
  }
});
console.log(JSON.stringify(result, null, 2));
await browser.close();
