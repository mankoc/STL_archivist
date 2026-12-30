// Starting a job from a page or tab, and following the last one started there.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { showError } from "../notify";
import type { JobRequest } from "./jobs";
import { JOBS_QUERY, startJob } from "./queries";

/**
 * Start jobs and follow the last one: `last` is its id until `forget`, `current` the job as the list has
 * it now. `errorTitle` heads the notice when the server refuses one; `enabled: false` reads no job list
 * (for users who may not start any).
 */
export function useStartJob({ errorTitle = "Could not start", enabled = true }: { errorTitle?: string; enabled?: boolean } = {}) {
  const queryClient = useQueryClient();
  const jobs = useQuery({ ...JOBS_QUERY, enabled });
  const [last, setLast] = useState<number | null>(null);
  const start = async (request: JobRequest) => {
    try {
      setLast((await startJob(queryClient, request)).id);
    } catch (err) {
      showError(err, errorTitle);
    }
  };
  const current = (jobs.data ?? []).find((j) => j.id === last);
  return { jobs: jobs.data, start, last, current, forget: () => setLast(null) };
}
