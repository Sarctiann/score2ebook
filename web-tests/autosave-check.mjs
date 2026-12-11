// Checks that an edit survives a reload: the autosave writes to IndexedDB.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
let exitCode = 0;
try {
  const page = await browser.newPage();
  await page.goto(url, { waitUntil: "load" });
  await page.setInputFiles("input[type=file]", file);
  await page.getByRole("button", { name: "Open editor" }).click();
  await page.waitForFunction(() => document.querySelector("#page-image")?.naturalWidth > 0, null, {
    timeout: 120000,
  });

  const before = await page.evaluate(async () => {
    const page = await (await fetch("/api/page/0")).json();
    return { regions: page.regions.length, revision: page.revision };
  });

  // Drop every region, which is a real edit the editor persists.
  const edited = await page.evaluate(async () => {
    const page = await (await fetch("/api/page/0")).json();
    const response = await fetch("/api/page/0/regions", {
      method: "PUT",
      body: JSON.stringify([]),
    });
    return { status: response.status, body: (await response.text()).slice(0, 200) };
  });
  await page.waitForTimeout(1000);

  // A reload rebuilds the session from IndexedDB, not from a fresh detection.
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => document.querySelector("#page-image")?.naturalWidth > 0, null, {
    timeout: 120000,
  });
  const after = await page.evaluate(async () => {
    const page = await (await fetch("/api/page/0")).json();
    return { regions: page.regions.length, revision: page.revision };
  });

  console.log(JSON.stringify({ before, edited, after }, null, 2));
  if (before.regions < 1 || edited.status !== 200 || after.regions !== 0) {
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
