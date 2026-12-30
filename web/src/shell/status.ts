// The status bar's content: a running job, how many others there are, and the size of the libraries.
import { describe, type Job, percent, progressText, sortJobs } from "../jobs/jobs";

/** What the status bar says. */
export interface Status {
  /** A running job, if any: the first that is not paused. */
  job: { label: string; detail: string | null; percent: number | null } | null;
  /** Other jobs running beside it. */
  others: number;
  /** Jobs that wait their turn. */
  queued: number;
  /** Archives catalogued in all libraries (null until known). */
  archives: number | null;
  libraries: number;
}

/** What the status bar shows, from the job list and the libraries' record counts. */
export function status(jobs: Job[] | undefined, libraries: { models: number }[] | undefined, now: number): Status {
  const list = sortJobs(jobs ?? []);
  const allRunning = list.filter((j) => j.state === "running");
  const running = allRunning.find((j) => !j.paused) ?? allRunning[0];
  return {
    job: running
      ? {
          label: describe(running) + (running.paused ? " (paused)" : ""),
          detail: [running.phase, progressText(running, now)].filter(Boolean).join(" · ") || null,
          percent: percent(running),
        }
      : null,
    others: Math.max(0, allRunning.length - 1),
    queued: list.filter((j) => j.state === "queued").length,
    archives: libraries ? libraries.reduce((n, l) => n + l.models, 0) : null,
    libraries: libraries?.length ?? 0,
  };
}

/** "12,345 archives in 3 libraries". */
export function totalsText(s: Status): string {
  if (s.archives == null) return "";
  const archives = `${s.archives.toLocaleString()} archive${s.archives === 1 ? "" : "s"}`;
  return `${archives} in ${s.libraries} librar${s.libraries === 1 ? "y" : "ies"}`;
}
