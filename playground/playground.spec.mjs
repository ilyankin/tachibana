import { test, expect } from "@playwright/test";

test("lookup uses the engine's spans and dictionary forms", async ({ page }) => {
  await page.goto("./");
  const first = page.locator("article h3").first();
  await expect(first).toHaveText("食べるたべる");
  await expect(page.locator("#sentence .match")).toHaveText([..."食べました"]);
  await expect(page.locator("dd")).toHaveText(["食べました", "Polite Past", "9 .. 14", "27 .. 42"]);
  await page.locator("#sentence span").getByText("寿").click();
  await expect(first).toHaveText("寿司すし");
  for (const [index, word] of ["読む", "見る", "暑い", "橋"].entries()) {
    await page.selectOption("select", {index: index + 1});
    await expect(first).toContainText(word);
  }
});

test("custom text preserves UTF-16 indices and clears stale results", async ({ page }) => {
  await page.goto("./");
  await page.click("#edit");
  await page.fill("textarea", "🐈猫です。");
  await page.click(".primary");
  await expect(page.locator("#words")).toContainText("No entry");
  await page.locator("#sentence").press("ArrowRight");
  await expect(page.locator("dd")).toHaveText(["猫", "None", "2 .. 3", "4 .. 7"]);
  await page.click("summary");
  await expect(page.locator("pre")).toContainText('"term": "猫"');
  await page.selectOption("select", "0");
  await expect(page.locator("#words")).toContainText("to eat");
});

test("bad ZIP leaves the working dictionary available", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("#words")).toContainText("to eat");
  await page.setInputFiles("input", {name: "bad.zip", mimeType: "application/zip", buffer: Buffer.from("broken")});
  await expect(page.locator("#error")).toContainText("Could not open");
  await page.locator("#sentence span").getByText("友").click();
  await expect(page.locator("#words")).toContainText("friend");
  await page.setInputFiles("input", ".test-pages/tachibana/sample.zip");
  await expect(page.locator("#import")).toBeEnabled();
  await expect(page.locator("#error")).toBeEmpty();
  await expect(page.locator("#words")).toContainText("friend");
});

test("phone layout fits the viewport", async ({ page }) => {
  await page.setViewportSize({width: 360, height: 800});
  await page.goto("./");
  await expect(page.locator("#words")).toContainText("to eat");
  await page.click("summary");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBe(360);
});

test("large Yomitan dictionary", async ({ page }) => {
  test.skip(!process.env.JITENDEX_ZIP, "Set JITENDEX_ZIP to exercise a full import");
  test.setTimeout(180000);
  await page.goto("./");
  await expect(page.locator("#words")).toContainText("to eat");
  await page.setInputFiles("input", process.env.JITENDEX_ZIP);
  await expect(page.locator("#source")).toContainText("Jitendex", {timeout: 170000});
  await expect(page.locator("article").first()).toContainText("to eat");
});

test("lookups continue offline after loading the sample", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("#words")).toContainText("to eat");
  await page.context().setOffline(true);
  await page.selectOption("select", "4");
  await expect(page.locator("#words")).toContainText("bridge");
  await expect(page.locator("#words")).toContainText("chopsticks");
});
