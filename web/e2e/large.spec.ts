// Timings of the Library page on a large library (U5), in the browser: only with
// E2E_DATA_DIR set to a data directory made by `python tools/large_library.py make`.
//   E2E_DATA_DIR=<dir> npm run e2e -- large
// Prints each step's time; fails only past generous limits (debug server, any machine).
import { expect, type Page, test } from "@playwright/test";

test.skip(!process.env.E2E_DATA_DIR, "set E2E_DATA_DIR to a library made by tools/large_library.py");
test.describe.configure({ mode: "serial" });

let page: Page;
const rows = () => page.getByTestId("row");

async function timed(what: string, limitMs: number, step: () => Promise<void>) {
  const t = Date.now();
  await step();
  const ms = Date.now() - t;
  console.log(`${what}: ${ms} ms`);
  expect(ms, what).toBeLessThan(limitMs);
}

test.beforeAll(async ({ browser }) => {
  page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
});

test("first load, filter, scroll, folders", async () => {
  await page.goto("/");
  await page.getByLabel("Name").fill("large");
  await page.getByLabel("Password").fill("large-password");
  await timed("sign in to first rows", 20_000, async () => {
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(rows().first()).toBeVisible({ timeout: 30_000 });
  });
  await timed("filter tree shown", 20_000, async () => {
    await expect(page.getByRole("button", { name: /^Expand Creators/ })).toBeVisible({ timeout: 30_000 });
  });
  await page.getByRole("button", { name: /^Expand Creators/ }).click();
  const first = rows().first();
  const before = await first.textContent();
  const tree = await page.request.post("/api/filter-tree", { data: { filter: {}, show: ["author"], counts: false }, headers: { "X-Requested-With": "stl-web" } });
  const creator: string = (await tree.json()).creators[0];
  // Long lists come grouped by initial: the value box finds the name.
  await page.getByRole("textbox", { name: "Filter values" }).first().fill(creator);
  await timed("filter by a creator", 5_000, async () => {
    await page.getByRole("button", { name: new RegExp(`^${creator}\\b`) }).first().click();
    await expect(first).not.toHaveText(before ?? "");
  });
  await page.getByRole("button", { name: "Clear" }).first().click();
  await expect(page.getByTestId("filter-chip")).toHaveCount(0);
  const table = page.getByTestId("model-table");
  await timed("scroll the whole table", 15_000, async () => {
    for (let i = 0; i < 20; i++) {
      await table.hover();
      await page.mouse.wheel(0, 20_000);
      await page.waitForTimeout(50);
    }
    await expect(rows().first()).toBeVisible();
  });
  await timed("open the Folders tab", 15_000, async () => {
    await page.getByText("Folders", { exact: true }).first().click();
    await expect(page.getByTestId("folders-tree")).toBeVisible({ timeout: 30_000 });
  });
});
