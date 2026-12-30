// When the header's Update button can start *Update all*.
import { isActive, type Job } from "../jobs/jobs";

/** How the *Update all* button looks. */
export interface UpdateAllState {
  enabled: boolean;
  /** An update is starting, waiting or running. */
  busy: boolean;
  /** The button's tooltip. */
  hint: string;
}

/** Whether `job` updates every library (`update_folders` without a list of folders). */
function updatesAll(job: Job): boolean {
  const { folders } = job.request as { folders?: string[] };
  return job.kind === "update_folders" && !folders?.length;
}

/** The button's state; disabled until both lists are known. */
export function updateAllState(jobs: Job[] | undefined, libraries: unknown[] | undefined, starting: boolean): UpdateAllState {
  if (starting || jobs?.some((j) => updatesAll(j) && isActive(j))) {
    return { enabled: false, busy: true, hint: "The libraries are being updated (see Jobs)" };
  }
  if (libraries?.length === 0) return { enabled: false, busy: false, hint: "No libraries to update" };
  return {
    enabled: jobs !== undefined && libraries !== undefined,
    busy: false,
    hint: "Update all libraries: find new, changed, moved and deleted archives",
  };
}
