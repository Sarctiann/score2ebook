// Checks opening and saving a .S2E bundle in the browser.
//
//   node web-tests/bundle-check.mjs chromium fixtures-web/WithCaption.pdf
//     opens the PDF, marks the project, saves the bundle and prints its path.
//   node web-tests/bundle-check.mjs chromium fixtures-web/WithCaption.pdf http://localhost:5173/ <printed path>
//     opens that bundle and checks the project came back, without MuPDF repair.
import { copyFileSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { chromium, firefox } from "playwright-core";

const engine = process.argv[2] ?? "chromium";
const file = process.argv[3] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[4] ?? "http://localhost:5173/";
const bundle = process.argv[5] ?? null;
const savedPath = join(tmpdir(), "s2e-bundle-check", "saved.s2e");

const browser = engine === "firefox"
  ? await firefox.launch({ headless: true })
  : await chromium.launch({
      executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
      headless: true,
    });

let exitCode = 0;
try {
  const context = await browser.newContext({ acceptDownloads: true });
  const page = await context.newPage();
  const errors = [];
  const repairs = [];
  page.on("console", (message) => {
    const text = message.text();
    if (message.type() === "error") errors.push(text);
    if (/garbage bytes|startxref|repairing PDF/.test(text)) repairs.push(text);
  });
  page.on("pageerror", (error) => errors.push(String(error)));

  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", bundle ?? file);
  await page.getByRole("button", { name: "Open editor" }).click();
  await page.waitForFunction(
    () => document.querySelector("#page-image")?.naturalWidth > 0,
    null,
    { timeout: 180000 },
  );

  const meta = await page.evaluate(() => fetch("/api/meta").then((r) => r.json()));
  console.log("opened:", JSON.stringify({
    pages: meta.pages?.length,
    regions: meta.pages?.[0]?.regions,
    fontSize: meta.ui?.font_size ?? null,
  }));

  if (!bundle) {
    const marked = await page.evaluate(async () => {
      const meta = await fetch("/api/meta").then((r) => r.json());
      const response = await fetch("/api/ui", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ...meta.ui, font_size: 24 }),
      });
      return response.ok;
    });
    if (!marked) throw new Error("could not change the project");

    const downloadPromise = page.waitForEvent("download", { timeout: 180000 });
    await page.click("#save-project");
    const download = await downloadPromise;
    const path = await download.path();
    mkdirSync(dirname(savedPath), { recursive: true });
    copyFileSync(path, savedPath);
    console.log("saved:", JSON.stringify({
      name: download.suggestedFilename(),
      size: statSync(path).size,
      path: savedPath,
    }));
  } else if (meta.ui?.font_size !== 24) {
    throw new Error(`the bundle lost the project (font size ${meta.ui?.font_size})`);
  }

  console.log("repairs:", JSON.stringify(repairs));
  console.log("errors:", JSON.stringify(errors));
  if (errors.length > 0 || repairs.length > 0) exitCode = 1;
} catch (error) {
  console.error("FAILED:", error);
  exitCode = 1;
} finally {
  await browser.close();
}
process.exit(exitCode);
