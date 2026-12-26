// The notices of jobs submitted from this tab: a notice in the page when one ends, with
// "Open result", and a system notification too when the tab is hidden and the user chose
// it (Settings → Account).
import { Anchor, Stack, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";

import { api, unwrap } from "../api/client";
import type { ServerEvent } from "../api/events";
import type { Job } from "../jobs/jobs";
import { endNotice, jobHash, JobWatch, watchSubmissions } from "../jobs/notices";
import { useShortPath } from "../paths";

/** The per-user setting (`/api/me/settings`): a system notification when a job ends while the tab is hidden. */
export const JOB_NOTIFICATIONS = "job_notifications";

/** Whether this browser can show system notifications. */
export function canNotify(): boolean {
  return typeof window !== "undefined" && "Notification" in window;
}

let current: { short: (path: string) => string; system: boolean } = { short: (p) => p, system: false };

function tell(job: Job) {
  const n = endNotice(job, current.short);
  const id = `job-${job.id}`;
  const open = () => {
    location.hash = jobHash(job.id);
    notifications.hide(id);
  };
  notifications.show({
    id,
    title: n.title,
    color: n.color,
    autoClose: n.color === "red" ? false : 10000,
    message: (
      <Stack gap={4} align="flex-start">
        {n.message && <Text size="sm" lineClamp={3}>{n.message}</Text>}
        <Anchor component="button" size="sm" onClick={open} data-testid="open-job-result">
          Open result
        </Anchor>
      </Stack>
    ),
  });
  if (current.system && document.hidden && canNotify() && Notification.permission === "granted") {
    try {
      const shown = new Notification(n.title, { body: n.message, tag: id });
      shown.onclick = () => {
        window.focus();
        open();
        shown.close();
      };
    } catch {
      // Some browsers allow notifications only from a service worker: the notice in the page stays.
    }
  }
}

const watch = new JobWatch(tell);
watchSubmissions(api, (id) => watch.watch(id));

/** For `useServerEvents`: each job event (a stable function). */
export function onJobEvent(e: ServerEvent): void {
  if (e.type === "job") watch.seen(e.job);
}

/** Keep the notices' path spelling and the user's choice current (once, in the shell). */
export function useJobNotices(): void {
  const short = useShortPath();
  const prefs = useQuery({ queryKey: ["me-settings"], queryFn: async () => unwrap(await api.GET("/api/me/settings")) as Record<string, unknown> });
  const system = prefs.data?.[JOB_NOTIFICATIONS] === true;
  useEffect(() => {
    current = { short, system };
  }, [short, system]);
}
