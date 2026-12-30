import { deletion, deletionBlocked, deletionLabel, groupsOfPairs, keeper, latestJob, matches, type Member, pageCount, pageOf, percentLabel, resolve, scoreLabel, sortPairs, type Job } from "./duplicates";

const job = (id: number, kind: string): Job =>
  ({ id, kind, request: { kind }, state: "done", user: "ed", done: 0, total: 0, created_at: id }) as Job;

describe("duplicates", () => {
  it("sorts pairs by the larger archive, unknown sizes last", () => {
    const rows = [
      { id: 1, size_a: 10, size_b: 50 },
      { id: 2, size_a: null, size_b: null },
      { id: 3, size_a: 30, size_b: 20 },
      { id: 4, size_a: 70 },
    ];
    const ids = (s: "found" | "largest" | "smallest") => sortPairs(rows, s).map((r) => r.id);
    expect(ids("found")).toEqual([1, 2, 3, 4]);
    expect(ids("largest")).toEqual([4, 1, 3, 2]);
    expect(ids("smallest")).toEqual([3, 1, 4, 2]);
    expect(rows.map((r) => r.id)).toEqual([1, 2, 3, 4]);
  });

  it("picks the newest job of a finder", () => {
    const jobs = [job(1, "find_image_duplicates"), job(4, "crawl"), job(3, "find_image_duplicates"), job(2, "find_content_duplicates")];
    expect(latestJob(jobs, "images")?.id).toBe(3);
    expect(latestJob(jobs, "content")?.id).toBe(2);
    expect(latestJob(jobs, "metadata")).toBeUndefined();
    expect(latestJob(undefined, "images")).toBeUndefined();
  });

  it("labels scores", () => {
    expect(scoreLabel("dhash", 0)).toBe("identical");
    expect(scoreLabel("dhash", 1)).toBe("1 bit differs");
    expect(scoreLabel("dhash", 7)).toBe("7 bits differ");
    expect(scoreLabel("clip", 0.96234)).toBe("similarity 0.962");
    expect(percentLabel(0.8)).toBe("80 %");
    expect(percentLabel(2 / 3)).toBe("66.7 %");
  });

  it("filters by words", () => {
    expect(matches("", "a")).toBe(true);
    expect(matches("red drag", "Red Dragon", null)).toBe(true);
    expect(matches("red knight", "Red Dragon", "D:/x/knight.zip")).toBe(true);
    expect(matches("blue", "Red Dragon", undefined)).toBe(false);
  });

  it("pages rows", () => {
    const rows = Array.from({ length: 250 }, (_, i) => i);
    expect(pageCount(0)).toBe(1);
    expect(pageCount(250)).toBe(3);
    expect(pageOf(rows, 1)).toHaveLength(100);
    expect(pageOf(rows, 3)).toEqual(rows.slice(200));
    expect(pageOf(rows, 9)).toEqual(rows.slice(200));
    expect(pageOf(rows, 0)[0]).toBe(0);
  });

  it("follows an archive's deletion by its job", () => {
    const at = (state: Job["state"], message?: string): Job => ({ ...job(5, "delete_files"), state, message });
    expect(deletion(undefined)).toEqual({ state: "deleting" });
    expect(deletion(at("queued")).state).toBe("deleting");
    expect(deletion(at("running")).state).toBe("deleting");
    expect(deletion(at("done", "1 archive(s) deleted"))).toEqual({ state: "deleted" });
    expect(deletion(at("failed", "could not delete F:/a.7z: denied"))).toEqual({ state: "failed", message: "could not delete F:/a.7z: denied" });
    expect(deletion(at("cancelled")).message).toBe("cancelled");
    expect(deletionLabel({ state: "deleting" })).toBe("Deleting…");
    expect(deletionLabel({ state: "deleted" })).toBe("Deleted");
    expect(deletionLabel({ state: "failed", message: "denied" })).toBe("Not deleted: denied");
  });
});

describe("resolving groups", () => {
  const m = (id: number, over: Partial<Member> = {}): Member => ({ id, archive_size: 100, created_at: "2026-01-01 00:00:00", images: 1, library_id: 1, is_missing: false, ...over });

  it("joins pairs that share an archive into one group", () => {
    expect(groupsOfPairs([{ id_a: 1, id_b: 2 }, { id_a: 3, id_b: 4 }, { id_a: 2, id_b: 3 }, { id_a: 7, id_b: 8 }])).toEqual([[1, 2, 3, 4], [7, 8]]);
    expect(groupsOfPairs([])).toEqual([]);
  });

  it("keeps by the rule, an archive on disk first, then more images, a larger one, the lower id", () => {
    const g = [m(1, { archive_size: 50 }), m(2, { archive_size: 300, created_at: "2025-01-01 00:00:00" }), m(3, { images: 4, library_id: 2 })];
    expect(keeper(g, "largest")).toBe(2);
    expect(keeper(g, "newest")).toBe(3);
    expect(keeper(g, "images")).toBe(3);
    expect(keeper(g, "library", 2)).toBe(3);
    expect(keeper([m(5, { archive_size: 900, is_missing: true }), m(6)], "largest")).toBe(6);
    expect(keeper([m(9), m(8)], "largest")).toBe(8);
  });

  it("resolves the groups it knows, a choice by hand over the rule", () => {
    const members = new Map([1, 2, 3, 4].map((id) => [id, m(id, { archive_size: id * 10 })]));
    const groups = [[1, 2], [3, 4], [5, 6]];
    expect(resolve(groups, members, "largest", null, new Map([[3, 3]]))).toEqual([{ keep: 2, remove: [1] }, { keep: 3, remove: [4] }]);
  });

  it("deletes only when allowed, and to a trash folder that is set", () => {
    const s = { allow_file_delete: true, use_trash_folder: true, trash_folder_path: "D:/Trash" };
    expect(deletionBlocked(s)).toBeNull();
    expect(deletionBlocked({ ...s, allow_file_delete: false })).toContain("Allow Delete files");
    expect(deletionBlocked({ ...s, trash_folder_path: " " })).toContain("No trash folder is set");
    expect(deletionBlocked({ ...s, use_trash_folder: false, trash_folder_path: "" })).toBeNull();
  });
});
