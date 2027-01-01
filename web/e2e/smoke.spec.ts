// The smoke suite: one signed-in session goes through the main flows in turn — crawl,
// search, filter, mass edit, the model viewer, settings. Each step leaves what the next
// one needs (the library, then its edits), so they run in order.
import { existsSync } from "node:fs";

import { expect, type Locator, type Page, test } from "@playwright/test";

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

/** A PNG (base64) with a black corner on `colour`. */
function picture(page: Page, colour: string): Promise<string> {
  return page.evaluate((c) => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 64, height: 64 });
    const g = canvas.getContext("2d")!;
    g.fillStyle = c;
    g.fillRect(0, 0, 64, 64);
    g.fillStyle = "black";
    g.fillRect(0, 0, 40, 24);
    return canvas.toDataURL("image/png").split(",")[1];
  }, colour);
}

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

test("details: images, tabs and printing", async () => {
  await rows().filter({ hasText: "Knight" }).first().click();
  const pane = page.getByTestId("detail-pane");
  // Two pictures dropped in: the second becomes the cover by its menu.
  const images = pane.getByTestId("detail-image");
  await pane.getByRole("tab", { name: /^Images/ }).click();
  const before = await images.count();
  for (const colour of ["red", "blue"]) {
    const buffer = Buffer.from(await picture(page, colour), "base64");
    await pane.getByTestId("image-drop").locator("input").setInputFiles({ name: `${colour}.png`, mimeType: "image/png", buffer });
  }
  await expect(images).toHaveCount(before + 2);
  const last = (await images.last().locator("img").getAttribute("src"))!;
  await images.last().click({ button: "right" });
  await page.getByTestId("image-menu").getByRole("menuitem", { name: "Set as cover" }).click();
  await expect(images.first().locator("img")).toHaveAttribute("src", last);
  await expect(pane.getByTestId("detail-cover").locator("img")).toHaveAttribute("src", last);

  await pane.getByRole("tab", { name: "Details" }).click();
  await expect(pane.getByTestId("detail-facts")).toContainText("Ann");
  await pane.getByTestId("detail-print-queue").click();
  await expect(pane.getByTestId("detail-print-queue")).toHaveText("In the print queue");
  await pane.getByTestId("detail-print-queue").click();
  await expect(pane.getByTestId("detail-print-queue")).toHaveText("Add to print queue");
});

test("the edge above the details tabs moves", async () => {
  // Orc is still to check: the box that says so is above the tabs, whole, however little room there is.
  await rows().filter({ hasText: "Orc" }).first().click();
  const pane = page.getByTestId("detail-pane");
  const box = pane.getByTestId("detail-to-check");
  await expect(box).toBeVisible();
  expect(await box.evaluate((e) => e.scrollHeight - e.clientHeight)).toBeLessThanOrEqual(0);
  const top = pane.getByTestId("detail-top");
  const edge = pane.getByTestId("detail-split");
  const height = async () => (await top.boundingBox())!.height;
  const before = await height();
  const grip = (await edge.boundingBox())!;
  await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
  await page.mouse.down();
  await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2 - 60, { steps: 4 });
  await page.mouse.up();
  expect(Math.abs((await height()) - (before - 60))).toBeLessThanOrEqual(2);
  expect((await pane.getByRole("tablist").boundingBox())!.y).toBeGreaterThanOrEqual((await edge.boundingBox())!.y);
  await edge.press("ArrowDown");
  expect(Math.abs((await height()) - (before - 44))).toBeLessThanOrEqual(2);
  await edge.dblclick();
  expect(Math.abs((await height()) - before)).toBeLessThanOrEqual(2);
});

test("keys, menus and dialogs of the Library page", async () => {
  const knight = rows().filter({ hasText: "Knight" }).first();
  // The keys: select all, clear, the shortcuts, and the editor on the open model.
  await knight.click();
  await page.keyboard.press("Control+a");
  await expect(page.getByTestId("selection-summary")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("detail-rail")).toBeVisible();
  await page.keyboard.press("Shift+?");
  await expect(page.getByRole("dialog", { name: /shortcuts/i })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: /shortcuts/i })).toBeHidden();
  await knight.click();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: /edit/i })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: /edit/i })).toBeHidden();
  // A row's right-click menu, and the export dialog it opens.
  await knight.click({ button: "right" });
  await page.getByTestId("row-menu").getByRole("menuitem", { name: /^Export/ }).click();
  await expect(page.getByTestId("row-menu")).toBeHidden();
  await expect(page.getByRole("dialog", { name: /export/i })).toBeVisible();
  await page.keyboard.press("Escape");
  // The images view and back; the Folders tab with a folder's menu.
  await page.getByTestId("view-toggle").getByText("Images").click({ force: true });
  await expect(rows()).toHaveCount(0);
  await page.getByTestId("view-toggle").getByText("Table").click({ force: true });
  await expect(rows()).toHaveCount(MODELS.length);
  await page.getByTestId("pane-tab").getByText("Folders").click();
  await expect(page.getByTestId("folders-to-check")).toBeVisible();
  await page.getByTestId("pane-tab").getByText("Filters", { exact: true }).click();
  await expect(rows()).toHaveCount(MODELS.length);
});

test("menus stay inside a small window", async () => {
  const size = page.viewportSize()!;
  const inside = async (menu: Locator) => {
    await expect(async () => {
      const box = (await menu.boundingBox())!;
      expect(box.y).toBeGreaterThanOrEqual(0);
      expect(box.y + box.height).toBeLessThanOrEqual(page.viewportSize()!.height);
    }).toPass({ timeout: 5_000 });
    const last = menu.getByTestId("remove-models");
    await last.scrollIntoViewIfNeeded();
    await expect(last).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Escape");
    await expect(menu).toBeHidden();
  };
  // A window the menu fits in, but neither below nor above the pointer, and one lower than the menu.
  for (const height of [620, 400]) {
    await page.setViewportSize({ width: 1000, height });
    await rows().first().click({ button: "right" });
    await inside(page.getByTestId("row-menu"));
    await page.getByTestId("actions-menu").click();
    await inside(page.getByRole("menu"));
  }
  await page.setViewportSize(size);
});

test("sort by a column and edit a cell", async () => {
  const table = page.getByTestId("model-table");
  const titles = () => rows().locator("[data-column=title]").allInnerTexts();
  const header = table.getByRole("button", { name: "Title" });
  await header.click();
  await expect.poll(titles).toEqual(["Dragon", "Knight", "Orc"]);
  await header.click();
  await expect.poll(titles).toEqual(["Orc", "Knight", "Dragon"]);
  await header.click();
  const cell = rows().filter({ hasText: "Orc" }).locator("[data-column=title]");
  const editor = page.getByTestId("cell-editor");
  await cell.dblclick();
  await editor.fill("Orc chief");
  await editor.press("Enter");
  await expect(table.getByText("Orc chief", { exact: true })).toBeVisible();
  await rows().filter({ hasText: "Orc chief" }).locator("[data-column=title]").dblclick();
  await editor.fill("Orc");
  await editor.press("Enter");
  await expect(table.getByText("Orc", { exact: true })).toBeVisible();
});

test("the Image column's edge resizes the thumbnails, also after a reload", async () => {
  const row = rows().filter({ hasText: "Knight" });
  const thumb = row.locator("[data-column=thumb] img");
  const sizes = async () => [(await thumb.boundingBox())?.width, (await thumb.boundingBox())?.height, (await row.boundingBox())?.height];
  await expect.poll(sizes).toEqual([40, 40, 48]);
  const next = await row.locator("[data-column=title]").boundingBox();
  const header = await page.getByTestId("model-table").getByRole("button", { name: "Title" }).boundingBox();
  const [x, y] = [next!.x - 2, header!.y + header!.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 60, y, { steps: 5 });
  await page.mouse.up();
  await expect.poll(sizes).toEqual([128, 128, 136]);
  await page.reload();
  await expect.poll(sizes).toEqual([128, 128, 136]);
});

test("duplicates: two models with the same picture", async () => {
  // Knight has this picture since the details test.
  await rows().filter({ hasText: "Orc" }).first().click();
  const pane = page.getByTestId("detail-pane");
  await pane.getByRole("tab", { name: /^Images/ }).click();
  const images = pane.getByTestId("detail-image");
  const before = await images.count();
  const buffer = Buffer.from(await picture(page, "red"), "base64");
  await pane.getByTestId("image-drop").locator("input").setInputFiles({ name: "same.png", mimeType: "image/png", buffer });
  await expect(images).toHaveCount(before + 1);
  await page.goto("/#/duplicates");
  await page.getByRole("tab", { name: /image/i }).click();
  await page.getByTestId("find").click();
  const pair = page.getByTestId("dupe-row").filter({ hasText: "Knight" }).filter({ hasText: "Orc" });
  await expect(pair).toHaveCount(1);
  await expect(pair).toContainText("matching image pair");
  await expect(pair.getByRole("button", { name: "Compare" })).toBeVisible();
});

test("tags and creators", async () => {
  await page.goto("/#/settings/tags");
  const row = (name: string) => page.getByTestId("lookup-row").filter({ hasText: name });
  await page.getByTestId("lookup-new-name").fill("aa-new");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(row("aa-new")).toHaveCount(1);
  await page.getByRole("button", { name: "Rename aa-new" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("aa-renamed");
  await page.getByRole("dialog").getByRole("button", { name: "Rename" }).click();
  await expect(row("aa-renamed")).toHaveCount(1);
  await page.getByRole("checkbox", { name: "Select aa-renamed" }).click();
  await page.getByTestId("delete-selected").click();
  await page.getByTestId("confirm-delete-selected").click();
  await expect(row("aa-renamed")).toHaveCount(0);
  await page.getByRole("tab", { name: "Creators" }).click();
  await page.getByRole("button", { name: "Profile of Ann" }).click();
  await expect(page.getByLabel("Patreon")).toBeVisible();
  await page.keyboard.press("Escape");
});

test("the header: pages, About and the user menu", async () => {
  await page.getByTestId("pages").getByRole("button", { name: "Jobs" }).click();
  await expect(page).toHaveURL(/#\/jobs/);
  await page.getByTestId("tools-menu").click();
  await page.getByRole("menuitem", { name: "Statistics" }).click();
  await expect(page).toHaveURL(/#\/stats/);
  await page.getByTestId("about-button").click();
  await expect(page.getByRole("dialog")).toContainText("Version:");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByRole("button", { name: new RegExp(ADMIN) }).click();
  await page.getByRole("menuitem", { name: "Change password" }).click();
  await expect(page.getByLabel(/Current password/)).toBeVisible();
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

test("choose the trash folder in the folder dialog", async () => {
  await page.goto("/#/settings/library");
  await expect(page.getByRole("textbox", { name: "Thumbnails per archive" })).toBeVisible();
  await expect(page.getByTestId("trash-folder")).toHaveCount(0);
  await page.getByRole("tab", { name: "Archive files" }).click();
  await expect(page).toHaveURL(/#\/settings\/archives$/);
  await expect(page.getByRole("textbox", { name: "Thumbnails per archive" })).toHaveCount(0);
  const field = page.getByTestId("trash-folder");
  await expect(field).toHaveValue("");
  await page.getByTestId("choose-trash-folder").click();
  await page.getByTestId("folder-entry").first().click();
  await expect(page.getByTestId("pick-folder")).toBeEnabled();
  await page.getByTestId("pick-folder").click();
  await expect(field).not.toHaveValue("");
  await page.getByRole("button", { name: "Clear the trash folder" }).click();
  await expect(field).toHaveValue("");
});

test("remove a file from inside an archive", async () => {
  await page.goto("/#/library");
  await rows().filter({ hasText: "Dragon" }).first().click();
  const pane = page.getByTestId("detail-pane");
  await pane.getByRole("tab", { name: /^Files/ }).click();
  const list = pane.getByTestId("file-list");
  const box = list.getByRole("checkbox", { name: "Select info.json" });
  await expect(list).toContainText("info.json");
  await expect(box).toHaveCount(0); // until the library settings allow it
  const saved = await page.request.patch("/api/settings/library", { data: { allow_archive_edit: true }, headers: HEADERS });
  expect(saved.ok(), await saved.text()).toBeTruthy();
  await page.reload();
  // A thumbnail marks the file it was made from: ticked in the Files tab, nothing removed yet.
  await pane.getByRole("tab", { name: /^Images/ }).click();
  const thumb = pane.getByTestId("detail-image").first();
  await thumb.click({ button: "right" });
  await expect(page.getByTestId("mark-file")).toContainText("wrong.png");
  await page.getByTestId("mark-file").click();
  const wrong = list.getByRole("checkbox", { name: "Select wrong.png" });
  await expect(wrong).toBeChecked();
  await expect(box).not.toBeChecked();
  await expect(page.getByTestId("remove-files-modal")).toHaveCount(0);
  // The tick stays while other tabs are open, and the cover's menu takes it away.
  await pane.getByRole("tab", { name: /^Images/ }).click();
  await pane.getByTestId("detail-cover").click({ button: "right" });
  await page.getByTestId("mark-file").filter({ hasText: "Unmark its file" }).click();
  await pane.getByRole("tab", { name: /^Files/ }).click();
  await expect(wrong).not.toBeChecked();
  // Without a trash folder to keep the archive in, nothing can be removed.
  await box.check();
  await pane.getByTestId("remove-files").click();
  await expect(page.getByTestId("confirm-remove-files")).toBeDisabled();
  await page.keyboard.press("Escape");
  const trash = `${process.env.E2E_ARCHIVES}-trash`;
  await page.request.patch("/api/settings/library", { data: { trash_folder_path: trash }, headers: HEADERS });
  await page.reload();
  await box.check();
  await pane.getByTestId("remove-files").click();
  await expect(page.getByTestId("remove-files-list")).toHaveText(/^info\.json/);
  await expect(page.getByRole("dialog", { name: /Remove files/ })).toContainText(trash);
  await page.getByTestId("confirm-remove-files").click();
  await expect(list).not.toContainText("info.json");
  await expect(list).toContainText("dragon.stl");
  expect(existsSync(`${trash}/Dragon.zip`)).toBeTruthy();
  // All that is left cannot go: that is the archive itself.
  await list.getByRole("checkbox", { name: "Select dragon.stl" }).check();
  await wrong.check();
  await pane.getByTestId("remove-files").click();
  await expect(page.getByTestId("confirm-remove-files")).toHaveCount(0);
});

test("mark a file as not presupported", async () => {
  await page.goto("/#/library");
  await rows().filter({ hasText: "Orc" }).first().click();
  const pane = page.getByTestId("detail-pane");
  await pane.getByRole("tab", { name: /^Files/ }).click();
  const file = pane.locator('[data-file="orc_supported.stl"]');
  const item = page.getByTestId("mark-not-presupported");
  await expect(pane.getByTestId("warning-sections")).toContainText("Models with presupported stl");
  await file.click({ button: "right" });
  await expect(item).toContainText("Not presupported (false positive)");
  await item.click();
  await expect(file).toContainText("not presupported");
  await expect(pane.getByText("Models with presupported stl")).toHaveCount(0);
  await file.click({ button: "right" });
  await expect(item).toContainText("Detect as presupported again");
  await item.click();
  await expect(pane.getByTestId("warning-sections")).toContainText("Models with presupported stl");
});

test("a warning filter adds the Warning importance column", async () => {
  await page.goto("/#/library");
  await expect(rows().first()).toBeVisible();
  const header = page.getByRole("button", { name: "Warning importance" });
  await expect(header).toHaveCount(0);
  await page.goto("/#/library?warning=presupported");
  await expect(rows().filter({ hasText: "Orc" }).locator("[data-column=warning_importance]")).toHaveText(/^\d.* (B|KB)$/);
  await header.click();
  await header.click();
  await expect(page).toHaveURL(/sort=-warning_importance/);
  await expect(rows().first().locator("[data-column=warning_importance]")).toHaveText(/\d/);
});

test("select the presupported files from the warning", async () => {
  await page.goto("/#/library");
  await rows().filter({ hasText: "Orc" }).first().click();
  const pane = page.getByTestId("detail-pane");
  await pane.getByRole("tab", { name: /^Images/ }).click();
  await pane.getByTestId("tick-presupported").click();
  await expect(pane.getByRole("checkbox", { name: "Select orc_supported.stl" })).toBeChecked();
  await expect(pane.getByTestId("remove-files")).toContainText("Remove 1 ");
  await expect(page.getByTestId("remove-files-modal")).toHaveCount(0);
  // The dialog offers to check them for supports first: this one has no triangles, so it stays.
  await pane.getByTestId("remove-files").click();
  await expect(page.getByTestId("check-before-removing")).not.toBeChecked();
  await page.getByTestId("check-before-removing").check();
  await page.getByTestId("confirm-remove-files").click();
  await page.goto("/#/jobs");
  await expect(page.getByText(/0 file\(s\) removed; 1 kept, without supports seen/).first()).toBeVisible();
});

test("check models for supports", async () => {
  await page.goto("/#/library");
  await rows().filter({ hasText: "Orc" }).first().click({ button: "right" });
  await page.getByTestId("check-supports").click();
  await page.goto("/#/jobs");
  // orc_supported.stl has no triangles: it is said to be unreadable, not to be without supports.
  await expect(page.getByText(/1 file\(s\) of 1 model\(s\) checked: 0 with supports/).first()).toBeVisible();
});

test("remove the presupported files of the selected models", async () => {
  await page.goto("/#/library");
  await rows().filter({ hasText: "Knight" }).first().click();
  await rows().filter({ hasText: "Orc" }).first().click({ modifiers: ["Control"] });
  await page.getByTestId("actions-menu").click();
  await page.getByTestId("remove-presupported").click();
  const dialog = page.getByTestId("remove-presupported-modal");
  await expect(dialog.getByTestId("presupported-summary")).toContainText("1 file");
  await expect(dialog.getByTestId("presupported-summary")).toContainText("1 selected model without such files");
  const tree = dialog.getByTestId("presupported-tree");
  await expect(tree).toContainText("Orc.zip");
  const file = tree.getByRole("checkbox", { name: "Select orc_supported.stl" });
  await expect(file).toBeChecked();
  // The viewer opens over the dialog, and Esc closes the viewer alone.
  await tree.getByRole("button", { name: "View Orc.zip" }).click();
  await expect(page.getByTestId("model-viewer")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("model-viewer")).toHaveCount(0);
  await expect(tree).toBeVisible();
  // Unticking the archive unticks its files.
  const remove = page.getByTestId("confirm-remove-presupported");
  await tree.getByRole("checkbox", { name: "Select Orc.zip" }).uncheck();
  await expect(file).not.toBeChecked();
  await expect(remove).toBeDisabled();
  await file.check();
  await remove.click();
  await expect(tree).toHaveCount(0);
  await page.goto("/#/jobs");
  await expect(page.getByText(/1 file\(s\) removed from 1 of 1 archive\(s\)/).first()).toBeVisible();
  expect(existsSync(`${process.env.E2E_ARCHIVES}-trash/Orc.zip`)).toBeTruthy();
});

test("limit a user to a filter", async ({ browser }) => {
  const added = await page.request.post("/api/users", { data: { name: "kid", password: PASSWORD, role: "editor" }, headers: HEADERS });
  expect(added.ok(), await added.text()).toBeTruthy();
  await page.goto("/#/library?q=knight");
  await expect(rows()).toHaveCount(1);
  await page.getByTestId("views-menu").click();
  await page.getByTestId("limit-user-item").click();
  await page.getByTestId("limit-user-select").click();
  await page.getByRole("option", { name: /^kid/ }).click();
  await page.getByTestId("confirm-limit-user").click();
  await expect(page.getByTestId("limit-user")).toHaveCount(0);

  const context = await browser.newContext();
  const kid = await context.newPage();
  await kid.goto("/");
  await kid.getByLabel("Name").fill("kid");
  await kid.getByLabel("Password").fill(PASSWORD);
  await kid.getByRole("button", { name: "Sign in" }).click();
  await expect(kid.getByTestId("row")).toHaveCount(1);
  await expect(kid.getByTestId("row")).toContainText("Knight");
  await expect(kid.getByTestId("pages")).toHaveText(/Library/);
  await expect(kid.getByTestId("pages")).not.toHaveText(/Jobs|Libraries/);
  // An editor still edits what they see, without the jobs and removals.
  await kid.getByTestId("row").click({ button: "right" });
  await expect(kid.getByTestId("mark-checked")).toBeVisible();
  await expect(kid.getByTestId("remove-models")).toHaveCount(0);
  await kid.keyboard.press("Escape");
  await kid.goto("/#/settings/users");
  await expect(kid.getByRole("tab")).toHaveText(["Account"]);
  await kid.goto("/#/jobs");
  await expect(kid.getByTestId("row")).toHaveCount(1);
  await expect(kid.getByTestId("page-error")).toHaveCount(0);

  await page.goto("/#/settings/users");
  const access = page.getByTestId("user-row").filter({ hasText: "kid" }).getByTestId("user-access");
  await expect(access).toContainText("Part of it");
  await access.getByRole("button").click();
  await page.getByTestId("confirm-open-all").click();
  await expect(access).toHaveCount(0);
  await kid.goto("/");
  await expect(kid.getByTestId("row").nth(1)).toBeVisible();

  // Without Download, then without Edit (a viewer).
  const menu = kid.getByTestId("row-menu");
  const openMenu = async () => {
    await kid.reload();
    await kid.getByTestId("row").first().click({ button: "right" });
    await expect(menu.getByTestId("copy-link")).toBeVisible();
  };
  await openMenu();
  await expect(menu.getByText("Download")).toBeVisible();
  for (const name of ["kid may download", "kid may edit"]) {
    const answered = page.waitForResponse((r) => r.request().method() === "PATCH" && r.ok());
    await page.getByLabel(name).locator("xpath=..").click();
    await answered;
    await expect(page.getByLabel(name)).not.toBeChecked();
    await openMenu();
    await expect(menu.getByText("Download")).toHaveCount(0);
    await expect(kid.getByTestId("mark-checked")).toHaveCount(name === "kid may download" ? 1 : 0);
  }
  await context.close();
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
