// Loads the web client in a real browser and reports what it logged and what it drew. With
// --login it also drives the title screen through a login, which is the only way to see the web
// client's networking work without a person at a keyboard.
//
//   node web/check.mjs [url] [seconds] [--login user pass] [--world] [--headed]
//
// --world also clicks past the character design screen a new account opens on, which is what it
// takes to see the 3D viewport rather than an interface drawn over it.
//
// --headed opens a real window, which is the only way to reach WebGPU: headless has no GPU
// behind it and falls back to WebGL, so a WebGPU-only fault looks like a pass without it.
import { chromium } from "playwright-core";

const args = process.argv.slice(2);
const world = args.includes("--world");
const headed = args.includes("--headed");
const flag = args.indexOf("--login");
const [user, pass] = flag === -1 ? [] : args.slice(flag + 1, flag + 3);
const positional = (flag === -1 ? args : args.slice(0, flag)).filter(
  (a) => a !== "--world" && a !== "--headed",
);
const url = positional[0] ?? "http://localhost:8099/";
const seconds = Number(positional[1] ?? 25);

// The client draws at 765x503 and puts its title screen buttons at fixed offsets from the
// middle of that, which is where these come from (see TitleScreen::handle_click).
const WIDTH = 765;
const HEIGHT = 503;
const EXISTING_USER = { x: WIDTH / 2 + 80, y: HEIGHT / 2 + 40 };
const LOGIN_BUTTON = { x: WIDTH / 2 - 80, y: HEIGHT / 2 + 70 };
const ACCEPT = { x: 260, y: 286 };

const browser = await chromium.launch({
  executablePath:
    process.env.CHROME ??
    `${process.env.LOCALAPPDATA}/ms-playwright/chromium-1248/chrome-win64/chrome.exe`,
  headless: !headed,
  // Headless has no real GPU behind it, so everything goes through the software renderer; a
  // headed browser wants none of this and uses the card.
  args: headed
    ? []
    : ["--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
});
const page = await browser.newPage({ viewport: { width: 900, height: 700 } });

page.on("console", (message) => console.log(`[${message.type()}] ${message.text()}`));
page.on("pageerror", (error) => console.log(`[pageerror] ${error.message}`));
page.on("requestfailed", (request) =>
  console.log(`[requestfailed] ${request.url()} ${request.failure()?.errorText}`),
);

await page.goto(url, { waitUntil: "load" });

const canvas = page.locator("#client");
if (user) {
  // The client only reaches its login screen once the cache is in and the scene is built, and
  // there is nothing in the DOM that says so - so wait for the client to say it itself.
  await page.waitForEvent("console", {
    predicate: (message) => message.text().includes("Login screen shown"),
    timeout: 120_000,
  });
  await page.waitForTimeout(500);

  await canvas.click({ position: EXISTING_USER });
  await page.waitForTimeout(200);
  await page.keyboard.type(user, { delay: 30 });
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  await page.keyboard.type(pass, { delay: 30 });
  await page.waitForTimeout(100);
  await canvas.click({ position: LOGIN_BUTTON });

  if (world) {
    await page.waitForTimeout(6000);
    // The server closes the design screen when it feels like it, so this asks more than once.
    for (let i = 0; i < 4; i++) {
      await canvas.click({ position: ACCEPT });
      await page.waitForTimeout(1500);
    }
  }
}

await page.waitForTimeout(seconds * 1000);

const status = await page.textContent("#status").catch(() => "(no status element)");
console.log(`[status] ${status}`);

await page.screenshot({ path: "web/check.png" });
await browser.close();
