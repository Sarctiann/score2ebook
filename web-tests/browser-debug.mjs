// Step-by-step diagnosis of the browser client. Prints state after each step.
import { chromium } from "playwright-core";

const file = process.argv[2] ?? "fixtures-web/WithCaption.pdf";
const url = process.argv[3] ?? "http://localhost:5173/";

const browser = await chromium.launch({
  executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
const page = await browser.newPage();
page.on("console", (message) => console.log(`[console.${message.type()}]`, message.text().slice(0, 300)));
page.on("pageerror", (error) => console.log("[pageerror]", String(error).slice(0, 300)));
page.on("requestfailed", (request) =>
  console.log("[requestfailed]", request.url(), request.failure()?.errorText),
);
page.on("response", (response) => {
  if (response.status() >= 400) {
    console.log("[http]", response.status(), response.url());
  }
});

const step = async (label, work) => {
  try {
    const value = await work();
    console.log(`ok   ${label}`, value === undefined ? "" : JSON.stringify(value).slice(0, 400));
  } catch (error) {
    console.log(`FAIL ${label}`, String(error).slice(0, 400));
  }
};

await step("goto", async () => {
  await page.goto(url, { waitUntil: "load" });
  return page.title();
});
await step("shell", async () => {
  return page.evaluate(() => ({
    marker: window.__s2e ?? null,
    shell: performance.getEntriesByType("resource").filter((entry) => entry.name.includes("/shell/")).map((entry) => entry.name.split("/").pop()),
  }));
});
await step("input", async () => {
  await page.setInputFiles("input[type=file]", file);
  return page.evaluate(() => document.querySelector("input[type=file]").files[0]?.name);
});
await step("click", async () => {
  await page.getByRole("button", { name: "Open editor" }).click();
  return page.locator("status, .status").first().textContent().catch(() => null);
});
await step("wait 20s", async () => {
  await page.waitForTimeout(10000);
  return { url: page.url(), text: (await page.locator("body").innerText()).slice(0, 200) };
});
await step("dom", async () => {
  return page.evaluate(() => ({
    url: location.pathname,
    ids: [...document.querySelectorAll("[id]")].map((node) => node.id).slice(0, 40),
    classes: [...new Set([...document.querySelectorAll("*")].map((node) => node.className).filter((name) => typeof name === "string" && name.length > 0))].slice(0, 30),
    imgs: [...document.images].map((image) => image.src.slice(-24)),
  }));
});
await step("meta", async () => {
  return page.evaluate(async () => {
    const response = await fetch("/api/meta");
    return { status: response.status, body: (await response.text()).slice(0, 200) };
  });
});

await Promise.race([browser.close(), new Promise((resolve) => setTimeout(resolve, 5000))]);
process.exit(0);
