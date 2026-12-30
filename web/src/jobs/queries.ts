// The queries and calls about jobs and libraries that several pages share: one place
// for each query key and what fills it.
import type { QueryClient } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { addJob, type Job, type JobRequest } from "./jobs";

/** The job list; the server's events keep it current (`api/events.ts`). */
export const JOBS_QUERY = { queryKey: ["jobs"], queryFn: async () => unwrap(await api.GET("/api/jobs")) };

/** The libraries with their folders. */
export const LIBRARIES_QUERY = { queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) };

/** A job with its result. Give it an `enabled` that waits for the job to end: a result is read once. */
export function jobResultQuery(id: number | null | undefined) {
  return {
    queryKey: ["job-result", id],
    queryFn: async () => unwrap(await api.GET("/api/jobs/{id}", { params: { path: { id: id! } } })),
  };
}

/** Queue a job on the server; throws when it is refused. */
export async function postJob(request: JobRequest): Promise<Job> {
  return unwrap(await api.POST("/api/jobs", { body: request }));
}

/** Queue a job and show it in the job list at once, before the server announces it. */
export async function startJob(queryClient: QueryClient, request: JobRequest): Promise<Job> {
  const job = await postJob(request);
  queryClient.setQueryData<Job[]>(JOBS_QUERY.queryKey, (old) => addJob(old, job));
  return job;
}
