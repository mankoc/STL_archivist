// The smoke suite: one signed-in session goes through the main flows in turn — crawl,
// search, filter, mass edit, the model viewer, settings. Each step leaves what the next
// one needs (the library, then its edits), so they run in order.
import { expect, type Page, test } from "@playwright/test";

import { ADMIN, MODELS, PASSWORD } from "./fixtures";

const HEADERS = { "X-Requested-With": "stl-web" };

test.describe.configure({ mode: "serial" });
test.skip(!!process.env.E2E_DATA_DIR, "a given data directory is for large.spec.ts");

let page: Page;

test.beforeAll(async ({ browser }) => {
  page = await browser.newPage();
});

test.afterAll(async () => {
  await page.close();
});

const rows = () => page.getByTestId("row");

test("sign in", async () => {
  await page.goto("/");
  await page.getByLabel("Name").fill(ADMIN);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByTestId("settings-button")).toBeVisible();
});

test("crawl a library", async () => {
  // The folder dialog browses the server's disks: the library is added through the API
  // (the signed-in session), the crawl started from the page.
  const added = await page.request.post("/api/libraries", { data: { path: process.env.E2E_ARCHIVES }, headers: HEADERS });
  expect(added.ok(), await added.text()).toBeTruthy();
  await page.goto("/#/libraries");
  await page.getByTestId("library-folder-row").getByRole("button", { name: "Crawl" }).click();
  await page.getByTestId("start-crawl").click();
  await page.goto("/#/library");
  await expect(rows()).toHaveCount(MODELS.length, { timeout: 60_000 });
  for (const m of MODELS) await expect(page.getByText(m.title, { exact: true }).first()).toBeVisible();
});

test("search", async () => {
  const search = page.getByPlaceholder(/^Search/);
  await search.fill("dragon");
  await search.press("Enter");
  await expect(rows()).toHaveCount(1);
  await expect(rows().first()).toContainText("Dragon");
  await search.fill("");
  await search.press("Enter");
  await expect(rows()).toHaveCount(MODELS.length);
});

test("filter by creator", async () => {
  // A narrow window has the filters in a drawer; a wide one beside the table.
  const drawer = page.getByTestId("open-filters");
  if (await drawer.isVisible()) await drawer.click();
  await page.getByRole("button", { name: "Expand Creators" }).click();
  await page.getByRole("button", { name: /^Ann\b/ }).click();
  await expect(rows()).toHaveCount(2);
  await expect(page.getByTestId("filter-chip").first()).toBeVisible();
  if (await page.getByTestId("filter-drawer").isVisible()) await page.keyboard.press("Escape");
});

test("mass edit the filtered models", async () => {
  await page.getByTestId("select-all-checkbox").click();
  await page.getByTestId("summary-mass-edit").click();
  const tags = page.getByTestId("mass-editor").getByLabel("Tags");
  await tags.fill("e2e-tag");
  // The crawl's notification is still there: it must not lie over the button.
  await page.getByTestId("mass-save").click({ timeout: 2_000 });
  await expect(page.getByTestId("mass-editor")).toBeHidden();
  // Back to every model; the new tag finds the two edited ones.
  await page.getByTestId("filter-chips").getByRole("button").last().click();
  await expect(rows()).toHaveCount(MODELS.length);
  const search = page.getByPlaceholder(/^Search/);
  await search.fill("e2e-tag");
  await search.press("Enter");
  await expect(rows()).toHaveCount(2);
  await search.fill("");
  await search.press("Enter");
  await expect(rows()).toHaveCount(MODELS.length);
});

test("open the model viewer", async () => {
  await rows().filter({ hasText: "Knight" }).first().click();
  await page.getByTestId("view-model").click();
  await expect(page.getByTestId("model-viewer")).toBeVisible();
  await expect(page.getByTestId("model-canvas")).toBeVisible();
  await expect(page.getByTestId("page-error")).toHaveCount(0);
  await page.keyboard.press("Escape");
});

test("save a library setting", async () => {
  await page.goto("/#/settings/library");
  const toggle = page.getByLabel(/^Draw a picture of the largest model file/);
  const before = await toggle.isChecked();
  await toggle.click();
  await page.getByTestId("save-settings").click();
  await expect
    .poll(async () => (await (await page.request.get("/api/settings/library", { headers: HEADERS })).json()).render_previews)
    .toBe(!before);
  await page.reload();
  await expect(page.getByLabel(/^Draw a picture of the largest model file/)).toBeChecked({ checked: !before });
});

test("open a page and a model from the command palette", async () => {
  await page.goto("/#/library");
  await page.keyboard.press("Control+K");
  const input = page.getByPlaceholder("Go to a page, run an action, or find a model…");
  await input.fill("jobs");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#\/jobs/);
  await expect(input).toBeHidden();
  await page.keyboard.press("Control+K");
  await expect(input).toBeVisible();
  await input.fill("knight");
  await page.getByRole("button", { name: /Knight/ }).first().click();
  await expect(page).toHaveURL(/model=\d+/);
  await expect(page.getByTestId("page-error")).toHaveCount(0);
});
