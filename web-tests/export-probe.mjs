// Probes the export endpoint from inside the editor page.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 200)));
page.on("pageerror", (error) => console.log("[pageerror]", String(error).slice(0, 300)));

await page.goto(url, { waitUntil: "load" });
await page.setInputFiles("input[type=file]", file);
await page.getByRole("button", { name: "Open editor" }).click();
await page.waitForFunction(() => document.querySelector("#page-image")?.naturalWidth > 0, null, {
  timeout: 120000,
});

const exportResult = await page.evaluate(async () => {
  const response = await fetch("/api/export", {
    method: "POST",
    body: JSON.stringify({ download: true, format: "epub" }),
  });
  const text = await response.text();
  const result = { status: response.status, body: text.slice(0, 400) };
  if (response.ok) {
    const file = await fetch("/download/output");
    result.download = { status: file.status, bytes: (await file.arrayBuffer()).byteLength };
  }
  return result;
});
console.log("export:", JSON.stringify(exportResult));

const clicked = await page.evaluate(async () => {
  const button = document.querySelector("#export");
  const meta = await (await fetch("/api/meta")).json();
  const ids = ["undo","redo","mode-select","mode-add","mode-figure","mode-text","delete","save-project","export","save-settings","save-defaults","redetect"];
  const info = {
    readOnly: meta.read_only,
    editor: meta.editor,
    progress: meta.progress,
    bodyClass: document.body.className,
    bound: ids.map((id) => { const node = document.getElementById(id); return `${id}:${node ? typeof node.onclick : "missing"}`; }),
    handler: typeof button.onclick,
    hidden: button.hidden,
    exports: [...document.querySelectorAll("[id=export]")].map((node) => ({ tag: node.tagName, cls: node.className, handler: typeof node.onclick })),
    prev: typeof document.querySelector("#prev")?.onclick,
    wrappers: [...document.querySelectorAll("#export *")].length,
  };
  button.onclick?.();
  await new Promise((resolve) => setTimeout(resolve, 5000));
  return { ...info, status: document.querySelector("#status")?.textContent || "", disabled: button.disabled };
});
console.log("clicked:", JSON.stringify(clicked));

const buttons = await page.evaluate(() =>
  [...document.querySelectorAll("button")].map((button) => button.textContent.trim()).slice(0, 20),
);
console.log("buttons:", JSON.stringify(buttons));

await browser.close();
