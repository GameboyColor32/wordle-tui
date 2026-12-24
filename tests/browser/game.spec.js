import { test, expect } from "@playwright/test";

async function open(page) {
  await page.goto("/");
  await expect(page.getByRole("gridcell")).toHaveCount(30);
  await expect(page.locator(".key")).toHaveCount(28);
  await expect(page.locator("#message")).toBeEmpty();
}

async function shot(page, name) {
  // Playwright injects a style when capturing WebKit. Keep CSP checks strict in every engine.
  if (process.env.WORDLE_SCREENSHOTS && test.info().project.name === "chromium") {
    await page.screenshot({caret: "initial", path: process.env.WORDLE_SCREENSHOTS + "/" + test.info().project.name + "-" + name + ".png"});
  }
}

test("keyboard, feedback, win, stats and reload", async ({ page }) => {
  const errors = [];
  let submits = 0;
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
  page.on("request", r => { if (r.url().endsWith("/api/guess")) submits++; });
  await page.setViewportSize({width: 1440, height: 900});
  await open(page);
  await shot(page, "fresh");
  await page.keyboard.type("ab");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Enter five letters")).toBeVisible();
  expect(submits).toBe(0);
  for (let i = 0; i < 2; i++) await page.keyboard.press("Backspace");
  await page.keyboard.type("zzzzz");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Not in the word list")).toBeVisible();
  expect(submits).toBe(1);
  for (let i = 0; i < 5; i++) await page.keyboard.press("Backspace");
  await page.keyboard.type("alley");
  await page.keyboard.press("Enter");
  await expect(page.locator(".tile[data-mark]")).toHaveCount(5);
  await expect(page.locator(".tile.active")).toHaveCount(5);
  await expect(page.locator("#feedback")).toContainText("A correct, L present, L absent");
  const row = page.getByRole("row").first();
  await expect(row.getByRole("gridcell", { name: "L, present" })).toHaveCount(1);
  await expect(row.getByRole("gridcell", { name: "L, absent" })).toHaveCount(1);
  await expect(page.locator('button[data-key="L"]')).toHaveAttribute("data-mark", "present");
  await page.keyboard.type("cr");
  await shot(page, "playing");
  await page.reload();
  await expect(page.locator(".tile[data-mark]")).toHaveCount(5);
  await expect(page.locator("#feedback")).toContainText("Guess 1");
  await page.keyboard.type("apple");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Solved in 2/)).toBeVisible();
  await expect(page.locator("#share")).toBeVisible();
  await page.getByRole("button", {name: "Statistics"}).click();
  await expect(page.locator("#played")).toHaveText("1");
  await expect(page.locator("#wins")).toHaveText("100");
  await expect(page.locator("#streak")).toHaveText("1");
  await expect(page.locator(".bar.today")).toHaveText("1");
  await shot(page, "stats");
  await page.keyboard.press("Escape");
  await page.reload();
  await expect(page.getByText(/Solved in 2/)).toBeVisible();
  expect(submits).toBe(3);
  expect(errors).toEqual([]);
});

test("mobile touch targets, accessibility settings and help", async ({ page }) => {
  await page.setViewportSize({width: 390, height: 844});
  await open(page);
  await shot(page, "phone");
  await page.getByRole("button", {name:"Settings"}).click();
  await page.getByRole("switch", {name:/Reduce motion/}).click();
  await page.getByRole("switch", {name:/High contrast/}).click();
  await page.getByRole("button", {name:"Close"}).click();
  await page.reload();
  await expect(page.locator("body")).toHaveClass(/contrast/);
  await expect(page.locator("body")).toHaveClass(/reduced/);
  await page.getByRole("button", {name:"How to play"}).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  for (const key of ["Q","Backspace","A","P","P","L","E","Enter"]) {
    await page.locator('button[data-key="' + key + '"]').click();
  }
  await expect(page.getByText(/Solved in 1/)).toBeVisible();
  await expect(page.locator("#feedback")).toContainText("E correct");
  await shot(page, "phone-won");
  for (const [width, height] of [[320,568], [375,667], [414,896], [768,1024], [1440,740],
                                  [568,320], [667,375], [844,390], [920,460]]) {
    await page.setViewportSize({width,height});
    if (width === 844) await shot(page, "landscape");
    for (const selector of ["header","#board","#keyboard","#status"]) {
      const area = await page.locator(selector).boundingBox();
      expect(area.x).toBeGreaterThanOrEqual(0);
      expect(area.x + area.width).toBeLessThanOrEqual(width + 1);
      expect(area.y).toBeGreaterThanOrEqual(0);
      expect(area.y + area.height).toBeLessThanOrEqual(height + 1);
    }
  }
});

test("a failed WebAssembly download offers a working retry", async ({page}) => {
  await page.route("**/*.wasm", route => route.abort(), {times: 1});
  await page.goto("/");
  await expect(page.getByText("Could not load today’s puzzle.")).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.locator(".key")).toHaveCount(28);
  await page.locator("#ssh").focus();
  await page.keyboard.type("apple");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Solved in 1/)).toBeVisible();
});

test("a lost response can be retried without losing a second turn", async ({page}) => {
  await open(page);
  await page.route("**/api/guess", async route => {
    await route.fetch();
    await route.abort();
  }, {times: 1});
  await page.keyboard.type("crane");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/Connection lost/)).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.locator(".tile[data-mark]")).toHaveCount(5);
  await page.reload();
  await expect(page.locator(".tile[data-mark]")).toHaveCount(5);
});

test("a stale tab refreshes without consuming a move and shares a spoiler-free score", async ({page, context}) => {
  await context.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      value: {writeText: async text => { window.copied = text; }}
    });
  });
  await open(page);
  const second = await context.newPage();
  await open(second);
  await page.keyboard.type("crane");
  await page.keyboard.press("Enter");
  await expect(page.locator(".tile[data-mark]")).toHaveCount(5);
  await second.keyboard.type("apple");
  await second.keyboard.press("Enter");
  await expect(second.getByText("Board updated in another session")).toBeVisible();
  await expect(second.locator(".tile[data-mark]")).toHaveCount(5);
  await second.keyboard.type("apple");
  await second.keyboard.press("Enter");
  await expect(second.getByText(/Solved in 2/)).toBeVisible();
  await second.locator("#share").click();
  await expect(second.getByText("Score copied")).toBeVisible();
  const score = await second.evaluate(() => window.copied);
  expect(score.split("\n")).toHaveLength(3);
  expect(score).toContain("2/6");
  expect(score).toContain("🟩🟩🟩🟩🟩");
  expect(score).not.toMatch(/apple|crane/i);
  await page.reload();
  await expect(page.getByText(/Solved in 2/)).toBeVisible();
});

test("six unsuccessful guesses reveal the answer and close the board", async ({page}) => {
  await page.emulateMedia({reducedMotion: "reduce"});
  await open(page);
  for (let turn = 1; turn <= 6; turn++) {
    await page.keyboard.type("crane");
    await page.keyboard.press("Enter");
    await expect(page.locator(".tile[data-mark]")).toHaveCount(turn * 5);
  }
  await expect(page.getByText("The word was APPLE")).toBeVisible();
  await expect(page.locator(".key:disabled")).toHaveCount(28);
  await page.getByRole("button", {name:"Statistics"}).click();
  await expect(page.locator("#played")).toHaveText("1");
  await expect(page.locator("#wins")).toHaveText("0");
});
