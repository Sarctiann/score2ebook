// Minimal worker probe: does a message posted to the shell worker get a reply?
import { chromium } from "playwright-core";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 200)));
page.on("pageerror", (error) => console.log("[pageerror]", String(error).slice(0, 200)));

await page.goto("http://localhost:5173/", { waitUntil: "load" });

const immediate = await page.evaluate(async () => {
  const worker = new Worker("/shell/worker.js", { type: "module" });
  const reply = await Promise.race([
    new Promise((resolve) => {
      worker.onmessage = (event) => resolve({ got: event.data });
      worker.onerror = (event) => resolve({ error: String(event.message || event.type) });
      worker.postMessage({ id: 1, kind: "boot" });
    }),
    new Promise((resolve) => setTimeout(() => resolve({ timeout: true }), 10000)),
  ]);
  worker.terminate();
  return reply;
});
console.log("immediate:", JSON.stringify(immediate));

const delayed = await page.evaluate(async () => {
  const worker = new Worker("/shell/worker.js", { type: "module" });
  await new Promise((resolve) => setTimeout(resolve, 3000));
  const reply = await Promise.race([
    new Promise((resolve) => {
      worker.onmessage = (event) => resolve({ got: event.data });
      worker.postMessage({ id: 2, kind: "boot" });
    }),
    new Promise((resolve) => setTimeout(() => resolve({ timeout: true }), 10000)),
  ]);
  worker.terminate();
  return reply;
});
console.log("delayed:", JSON.stringify(delayed));

await browser.close();
