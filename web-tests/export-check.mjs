// Checks the export download in the browser client.
//
// Run with: node web-tests/export-check.mjs [file.pdf] [url]
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});

let exitCode = 0;
try {
  const context = await browser.newContext({ acceptDownloads: true });
  const page = await context.newPage();
  const errors = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(message.text());
    }
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", file);
  await page.getByRole("button", { name: "Open editor" }).click();
  await page.waitForFunction(
    () => document.querySelector("#page-image")?.naturalWidth > 0,
    null,
    { timeout: 120000 },
  );

  const downloadPromise = page.waitForEvent("download", { timeout: 120000 });
  await page.click("#export");
  const download = await downloadPromise;
  const path = await download.path();
  const { statSync } = await import("node:fs");
  const size = path ? statSync(path).size : 0;
  const name = download.suggestedFilename();

  console.log(JSON.stringify({ name, size, errors }, null, 2));
  if (size < 1000 || errors.length > 0) {
    exitCode = 1;
  }
} catch (error) {
  console.error("FAILED:", error);
  exitCode = 1;
} finally {
  await Promise.race([
    browser.close(),
    new Promise((resolve) => setTimeout(resolve, 5000)),
  ]);
}

process.exit(exitCode);
