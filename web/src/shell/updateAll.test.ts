import { describe, expect, it } from "vitest";

import type { Job } from "../jobs/jobs";
import { updateAllState } from "./updateAll";

const job = (over: object): Job => ({ id: 1, kind: "update_folders", state: "running", request: { kind: "update_folders" }, ...over }) as Job;

describe("updateAllState", () => {
  it("is enabled with libraries and no update under way", () => {
    expect(updateAllState([], [{}], false)).toMatchObject({ enabled: true, busy: false });
    expect(updateAllState([job({ state: "done" }), job({ id: 2, state: "failed" })], [{}], false).enabled).toBe(true);
    expect(updateAllState([job({ kind: "crawl", request: { kind: "crawl", folder: "D:/STL" } })], [{}], false).enabled).toBe(true);
  });

  it("does not start a second update", () => {
    for (const state of ["queued", "running"]) {
      expect(updateAllState([job({ state })], [{}], false)).toMatchObject({ enabled: false, busy: true });
    }
    expect(updateAllState([], [{}], true)).toMatchObject({ enabled: false, busy: true });
  });

  it("ignores an update of some folders only", () => {
    const some = job({ request: { kind: "update_folders", folders: ["D:/STL"] } });
    expect(updateAllState([some], [{}], false).enabled).toBe(true);
  });

  it("is disabled without libraries, and until the lists are known", () => {
    expect(updateAllState([], [], false)).toMatchObject({ enabled: false, busy: false });
    expect(updateAllState(undefined, [{}], false).enabled).toBe(false);
    expect(updateAllState([], undefined, false).enabled).toBe(false);
  });
});
