// Checks that the browser build keeps its own view state after reopening a
// document: last page, preset, orientation, fit and preview/edit mode.
//
// Run with the web build served at http://localhost:5173/:
//   ./scripts/build-web.sh && bun web/serve.mjs 5173
//   node web-tests/view-state-check.mjs
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { chromium } from "playwright-core";

const url = process.argv[2] ?? "http://localhost:5173/";
const fixtures = JSON.parse(readFileSync("web-tests/fixtures.json", "utf8"));
const dir = mkdtempSync(join(tmpdir(), "s2e-view-state-"));
const file = join(dir, "outline.pdf");
writeFileSync(file, Buffer.from(fixtures.Outline, "base64"));
const name = basename(file);

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
let exitCode = 0;

async function openEditor(page) {
  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", file);
  await page.getByRole("button", { name: "Open editor" }).click();
  await page.waitForFunction(
    () => document.querySelector("#page-image")?.naturalWidth > 0,
    null,
    { timeout: 120000 },
  );
}

try {
  const page = await browser.newPage();
  await openEditor(page);

  await page.locator('#sizes button[data-id="7"]').click();
  await page.locator("#orientation").click();
  await page.locator("#fit-view").click();
  await page.locator("#view-link").click();
  await page.locator("#next").click();

  await page.waitForFunction(
    (source) => {
      const stored = JSON.parse(localStorage.getItem("s2e-view-state") || "null");
      return stored?.pages?.[source] === 1;
    },
    name,
    { timeout: 10000 },
  );

  const stored = await page.evaluate(() =>
    JSON.parse(localStorage.getItem("s2e-view-state") || "null"),
  );
  if (stored?.pages?.[name] !== 1) throw new Error(`page not stored: ${JSON.stringify(stored)}`);
  if (stored?.ui?.mode !== "preview") throw new Error(`mode not stored: ${JSON.stringify(stored)}`);
  if (stored?.ui?.preset !== "7") throw new Error(`preset not stored: ${JSON.stringify(stored)}`);

  await openEditor(page);
  const restored = await page.evaluate(() => ({
    page: document.querySelector("#page-input")?.value,
    preset: document
      .querySelector('#sizes button[data-id="7"]')
      ?.classList.contains("active"),
    orientation: document.querySelector("#orientation")?.title,
    readOnly: document.body.classList.contains("read-only"),
    fit: document.querySelector("#fit-view")?.classList.contains("active"),
  }));

  console.log(JSON.stringify({ stored, restored }, null, 2));
  if (restored.page !== "2") throw new Error(`page not restored: ${restored.page}`);
  if (!restored.preset) throw new Error("preset not restored");
  if (restored.orientation !== "Portrait") throw new Error("orientation not restored");
  if (!restored.readOnly) throw new Error("preview mode not restored");
  if (restored.fit) throw new Error("fit preference not restored");
  console.log("web view state restored");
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
