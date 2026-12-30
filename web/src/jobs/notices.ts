// Notices when a job submitted from this tab ends, and the count of jobs under way for
// the Jobs button. The submitted ids come from every POST /api/jobs this tab makes
// (`watchSubmissions`), the ends from the server's job events.
import type { api as Api } from "../api/client";
import { describe, isActive, type Job } from "./jobs";

/** A job that is over: done, failed or stopped. */
export function hasEnded(job: Job): boolean {
  return !isActive(job);
}

/** Jobs queued or running (the Jobs button's badge). */
export function activeCount(jobs: Job[] | undefined): number {
  return (jobs ?? []).filter(isActive).length;
}

/** The notice shown when a job ends. */
export interface EndNotice {
  title: string;
  message: string;
  color: "green" | "red" | "orange";
}

/** What the notice says about an ended job. */
export function endNotice(job: Job, short?: (path: string) => string): EndNotice {
  const what = describe(job, short);
  const message = (job.message ?? "").trim();
  if (job.state === "failed") return { title: `${what} failed`, message: message || "See its log on the Jobs page.", color: "red" };
  if (job.state === "cancelled") return { title: `${what} stopped`, message, color: "orange" };
  return { title: `${what} done`, message, color: "green" };
}

/** The Jobs page's address with a job chosen. */
export function jobHash(id: number): string {
  return `#/jobs?job=${id}`;
}

/** The job a Jobs page address chooses (`#/jobs?job=12`), if any. */
export function jobFromHash(hash: string): number | null {
  const query = hash.split("?")[1];
  if (!query) return null;
  const id = Number(new URLSearchParams(query).get("job"));
  return Number.isInteger(id) && id > 0 ? id : null;
}

/** How many ended jobs not (yet) watched are remembered: a quick job's end can arrive before its submit's answer. */
const REMEMBERED = 50;

/**
 * The jobs this tab submitted, told once when they end. A job's end may come before
 * `watch` (its events beat the submit's answer): ends of jobs not watched are kept a
 * while for that.
 */
export class JobWatch {
  private watched = new Set<number>();
  private ended = new Map<number, Job>();
  constructor(private notify: (job: Job) => void) {}

  watch(id: number): void {
    const job = this.ended.get(id);
    if (job) {
      this.ended.delete(id);
      this.notify(job);
    } else {
      this.watched.add(id);
    }
  }

  /** A job event. */
  seen(job: Job): void {
    if (!hasEnded(job)) return;
    if (this.watched.delete(job.id)) {
      this.notify(job);
      return;
    }
    this.ended.set(job.id, job);
    if (this.ended.size > REMEMBERED) this.ended.delete(this.ended.keys().next().value!);
  }

  /** Forget everything (a restarted server numbers its jobs from 1 again). */
  reset(): void {
    this.watched.clear();
    this.ended.clear();
  }
}

/** Watch every job this tab submits through `client` (once per client). */
export function watchSubmissions(client: typeof Api, watch: (id: number) => void): void {
  client.use({
    async onResponse({ request, response }) {
      if (request.method !== "POST" || !response.ok || new URL(request.url, location.href).pathname !== "/api/jobs") return;
      try {
        const body = (await response.clone().json()) as { id?: unknown };
        if (typeof body.id === "number") watch(body.id);
      } catch {
        // Not JSON: nothing to watch.
      }
    },
  });
}
