// Diagnoses the scanned-book path: OCR progress, errors and timing.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/Scanned.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 300)));
page.on("pageerror", (error) => console.log("[pageerror]", String(error).slice(0, 300)));
page.on("response", (response) => {
  if (response.status() >= 400) console.log("[http]", response.status(), response.url());
});

await page.goto(url, { waitUntil: "load" });
await page.evaluate(() => {
  window.__events = [];
  window.addEventListener("s2e-progress", (event) => window.__events.push(event.detail));
});
await page.setInputFiles("input[type=file]", file);
const started = Date.now();
await page.getByRole("button", { name: "Open editor" }).click();

for (let attempt = 0; attempt < 36; attempt += 1) {
  await page.waitForTimeout(5000);
  const state = await page.evaluate(() => ({
    url: location.pathname,
    events: (window.__events ?? []).slice(-3),
    status: document.querySelector("#status")?.textContent ?? "",
    text: (document.body.innerText || "").slice(0, 80),
  }));
  console.log(`${Math.round((Date.now() - started) / 1000)}s`, JSON.stringify(state));
  if (state.url === "/edit" && (await page.$("#page-image"))) {
    const width = await page.evaluate(() => document.querySelector("#page-image").naturalWidth);
    if (width > 0) {
      console.log("editor ready in", Date.now() - started, "ms");
      break;
    }
  }
}

await browser.close();
