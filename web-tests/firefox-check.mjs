// Firefox end-to-end check: open, render the page image, export.
import { firefox } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await firefox.launch({ headless: true });
let exitCode = 0;
try {
  const context = await browser.newContext({ acceptDownloads: true });
  const page = await context.newPage();
  const errors = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", file);
  await page.getByRole("button", { name: "Open editor" }).click();
  await page.waitForFunction(
    () => document.querySelector("#page-image")?.naturalWidth > 0,
    null,
    { timeout: 180000 },
  );
  const summary = await page.evaluate(async () => {
    const meta = await fetch("/api/meta").then((response) => response.json());
    const image = document.querySelector("#page-image");
    return {
      url: location.pathname,
      pages: meta.pages?.length ?? 0,
      regions: meta.pages?.[0]?.regions ?? 0,
      image: { width: image.naturalWidth, height: image.naturalHeight },
      status: (document.querySelector("#status")?.textContent || "").slice(0, 120),
    };
  });

  const downloadPromise = page.waitForEvent("download", { timeout: 180000 });
  await page.click("#export");
  const download = await downloadPromise;
  const path = await download.path();
  const { statSync } = await import("node:fs");

  console.log(JSON.stringify({
    summary,
    download: { name: download.suggestedFilename(), size: path ? statSync(path).size : 0 },
    errors,
  }, null, 2));
  if (summary.pages < 1 || summary.image.width === 0 || errors.length > 0) exitCode = 1;
} catch (error) {
  console.error("FAILED:", error);
  exitCode = 1;
} finally {
  await browser.close();
}
process.exit(exitCode);
