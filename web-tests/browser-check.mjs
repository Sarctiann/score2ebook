// End-to-end check of the browser client against a local server.
//
// Run with: node web-tests/browser-check.mjs [file.pdf] [url]
// Leaves the browser closed even on failure.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});

const errors = [];
let exitCode = 0;
try {
  const page = await browser.newPage();
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(message.text());
    }
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", file);
  await page.getByRole("button", { name: "Open editor" }).click();

  // The editor page boots from IndexedDB, then renders the page image.
  await page.waitForFunction(
    () => {
      const image = document.querySelector("#page-image");
      return Boolean(image && image.naturalWidth > 0);
    },
    null,
    { timeout: 120000 },
  );

  const summary = await page.evaluate(async () => {
    const meta = await fetch("/api/meta").then((response) => response.json());
    const page0 = meta.pages?.[0];
    const image = document.querySelector("#page-image");
    const overlay = await fetch(`/api/page/${page0?.page ?? 0}`);
    const overlayJson = await overlay.clone().json().catch(() => null);
    return {
      url: location.pathname,
      pages: meta.pages?.length ?? 0,
      regions: page0?.regions ?? 0,
      textBlocks: page0?.text ?? 0,
      pageImage: { width: image.naturalWidth, height: image.naturalHeight },
      pageJson: overlay.status,
      overlayRegions: overlayJson?.regions?.length ?? null,
      metaEntry: page0,
      body: (document.body.innerText || "").slice(0, 160),
      status: (document.querySelector("#status")?.textContent || "").slice(0, 120),
      toolbar: (document.querySelector("#kind")?.textContent || "").trim(),
    };
  });

  console.log(JSON.stringify({ summary, errors }, null, 2));
  if (summary.pages < 1 || summary.regions < 1 || summary.pageImage.width === 0) {
    exitCode = 1;
  }
  if (errors.length > 0) {
    exitCode = 1;
  }
} catch (error) {
  console.error("FAILED:", error);
  if (errors.length > 0) {
    console.error("console errors:", errors);
  }
  exitCode = 1;
} finally {
  await Promise.race([
    browser.close(),
    new Promise((resolve) => setTimeout(resolve, 5000)),
  ]);
}

process.exit(exitCode);
