import { describe, expect, it } from "vitest";

import type { Job } from "./jobs";
import { activeCount, endNotice, jobFromHash, jobHash, JobWatch } from "./notices";

const job = (id: number, state: Job["state"], extra: Partial<Job> = {}): Job =>
  ({ id, state, kind: "crawl", request: { folder: "D:/STL" }, done: 0, total: 0, paused: false, created_at: 0, user: "ed", ...extra }) as Job;

describe("job notices", () => {
  it("tell each watched job once, when it ends", () => {
    const told: number[] = [];
    const w = new JobWatch((j) => told.push(j.id));
    w.watch(1);
    w.seen(job(1, "running"));
    w.seen(job(2, "done"));
    expect(told).toEqual([]);
    w.seen(job(1, "done"));
    w.seen(job(1, "done"));
    expect(told).toEqual([1]);
  });

  it("tell a job that ended before its submit answered", () => {
    const told: number[] = [];
    const w = new JobWatch((j) => told.push(j.id));
    w.seen(job(3, "failed"));
    w.watch(3);
    expect(told).toEqual([3]);
    w.reset();
    w.seen(job(4, "done"));
    w.reset();
    w.watch(4);
    expect(told).toEqual([3]);
  });

  it("say how the job ended", () => {
    expect(endNotice(job(1, "done", { message: "12 added" }))).toEqual({ title: "Crawl D:/STL done", message: "12 added", color: "green" });
    expect(endNotice(job(1, "failed")).color).toBe("red");
    expect(endNotice(job(1, "cancelled")).title).toBe("Crawl D:/STL stopped");
  });

  it("count the jobs under way", () => {
    expect(activeCount([job(1, "queued"), job(2, "running"), job(3, "done")])).toBe(2);
    expect(activeCount(undefined)).toBe(0);
  });

  it("address a job on the Jobs page", () => {
    expect(jobFromHash(jobHash(12))).toBe(12);
    expect(jobFromHash("#/jobs")).toBeNull();
    expect(jobFromHash("#/jobs?job=x")).toBeNull();
  });
});
