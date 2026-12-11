// Prints the preview XHTML the editor's right pane renders.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/Outline.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 200)));
await page.goto(url, { waitUntil: "load" });
await page.setInputFiles("input[type=file]", file);
await page.getByRole("button", { name: "Open editor" }).click();
await page.waitForFunction(() => document.querySelector("#page-image")?.naturalWidth > 0, null, {
  timeout: 120000,
});

const preview = await page.evaluate(async () => {
  const response = await fetch("/api/page/0/preview?rev=0");
  const text = await response.text();
  const frame = document.querySelector("#epub");
  await new Promise((resolve) => setTimeout(resolve, 2000));
  const inner = frame?.contentDocument;
  const images = [...(inner?.images ?? [])].map((image) => ({
    src: image.src.slice(0, 40),
    width: image.naturalWidth,
    height: image.naturalHeight,
    complete: image.complete,
  }));
  return {
    status: response.status,
    head: text.slice(0, 400),
    frameSrc: frame?.src?.slice(0, 40),
    images,
  };
});
console.log(JSON.stringify(preview, null, 2));
await browser.close();
