import { test, expect } from "@playwright/test";

test("lookup uses the engine's spans and dictionary forms", async ({ page }) => {
  await page.goto("./");
  const first = page.locator("article h3").first();
  await expect(first).toHaveText("食べるたべる");
  await expect(page.locator("#sentence .match")).toHaveText([..."食べました"]);
  await expect(page.locator("dd")).toHaveText(["食べました", "食べる", "9 .. 14", "27 .. 42"]);
  await expect(page.locator("#path span")).toHaveText("Polite Past");
  await expect(page.locator(".tag")).toHaveText(["Ichidan verb", "Transitive"]);
  await expect(page.locator("article ol li")).toHaveText(["to eat", "to make a living"]);
  await expect(page.locator("article")).toContainText("Yesterday I had sushi with a friend.");
  await expect(page.locator(".attribution")).toHaveText("Sample dictionary");
  await page.locator("#sentence span").getByText("寿").click();
  await expect(page.locator("#path")).toBeEmpty();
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
  await expect(page.locator("dd")).toHaveText(["猫", "猫", "2 .. 3", "4 .. 7"]);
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
  await expect(page.locator(".attribution").first()).toContainText("Jitendex");
  await expect(page.locator("article")).toContainText("to eat");
  await expect(page.locator("article ruby rt").first()).toBeAttached();
  await expect(page.locator("[data-kind=example-sentence-b]").first()).toBeVisible();
  await expect(page.locator("article")).not.toContainText("Yesterday I had sushi with a friend.");
});

test("lookups continue offline after loading the sample", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("#words")).toContainText("to eat");
  await page.context().setOffline(true);
  await page.selectOption("select", "4");
  await expect(page.locator("#words")).toContainText("bridge");
  const buttons = page.locator("#candidates button");
  await expect(buttons).toHaveText(["橋はし", "箸はし", "端はし", "は"]);
  await buttons.nth(1).click();
  await expect(page.locator("#words")).toContainText("chopsticks");
  await expect(page.locator("#words")).not.toContainText("bridge");
  await expect(buttons.nth(1)).toHaveAttribute("aria-pressed", "true");
  await buttons.last().press("Enter");
  await expect(page.locator("#sentence .match")).toHaveText(["は"]);
  await expect(page.locator("dd")).toHaveText(["は", "は", "0 .. 1", "0 .. 3"]);
  await page.selectOption("select", "5");
  await expect(buttons).toHaveCount(0);
});

test("each transformation comes from the selected engine hit", async ({ page }) => {
  await page.goto("./");
  for (const [index, term] of [[5, "食べる"], [6, "読む"], [7, "書く"]]) {
    await page.selectOption("select", String(index));
    await expect(page.locator("h3")).toContainText(term);
    await expect(page.locator("#sentence .match").first()).toHaveText(term[0]);
    const response = JSON.parse(await page.locator("pre").textContent());
    const steps = response.words[0].hits[0].transformations;
    if (index !== 7) expect(steps.length).toBeGreaterThan(1);
    await expect(page.locator("#path div")).toHaveText([steps[0].from, ...steps.map(s => s.to)]);
    await expect(page.locator("#path span")).toHaveText(steps.map(s => s.inflection.replace(/([a-z])([A-Z])/g, "$1 $2")));
  }
});

test("renders plain glosses, formatted content and local images without executing dictionary markup", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("article")).toBeVisible();
  await page.evaluate(async () => {
    const { renderWord } = await import("./article.js");
    const glossary = [
      {type: "Text", text: "plain definition"},
      {type: "FormOf", term: "書く"},
      {type: "StructuredContent", raw_json: JSON.stringify({content: [
        {tag: "strong", content: "note"},
        {tag: "a", href: "https://example.org/", content: "reference"},
        {tag: "script", content: "window.executed = true"},
        {tag: "img", path: "missing.png", description: "missing image"},
      ]})},
      {type: "Image", path: "example.png"},
    ];
    const word = {term: "書き", sections: [{
      snapshot_id: "test", title: "Test dictionary", tags: [],
      articles: [{definition_tags: [], term_tags: [], glossary}],
    }]};
    const db = {
      async loadResource(id, path) {
        if (id !== "test" || path !== "example.png") return null;
        const canvas = document.createElement("canvas");
        return new Uint8Array(await (await new Promise(resolve => canvas.toBlob(resolve))).arrayBuffer());
      },
    };
    document.querySelector("#words").replaceChildren(renderWord(word, db));
  });
  const body = page.locator("article");
  await expect(body.locator("img")).toHaveCount(1);
  await expect(body).toContainText("plain definition");
  await expect(body).toContainText("Form of 書く");
  await expect(body).toContainText("missing image");
  await expect(body.locator("strong")).toHaveText("note");
  await expect(body.locator("script, a")).toHaveCount(0);
  await expect(body.locator("[data-kind=example-sentence]")).toHaveCount(0);
});
