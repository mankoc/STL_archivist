// The status bar at the bottom of every page: Update all (editors), the running job
// (click: the Jobs page) and how many archives the libraries hold. Both lists stay current
// through the server's events (`api/events.ts`).
import { Box, Group, Progress, Text, UnstyledButton } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";

import { hasRole, useUser } from "../auth/user";
import { status, totalsText } from "./status";
import { UpdateAllButton } from "./UpdateAllButton";
import { useNow } from "../useNow";
import { JOBS_QUERY, LIBRARIES_QUERY } from "../jobs/queries";

/** Its height in pixels, which the page leaves free. */
export const STATUS_BAR_HEIGHT = 26;

/** The line at the bottom: the running job, the archives catalogued. */
export function StatusBar() {
  const jobs = useQuery(JOBS_QUERY);
  const libs = useQuery(LIBRARIES_QUERY);
  const running = (jobs.data ?? []).some((j) => j.state === "running");
  const s = status(jobs.data, libs.data, useNow(running));
  const editor = hasRole(useUser(), "editor");

  return (
    <Group h={STATUS_BAR_HEIGHT} px="md" gap="md" justify="space-between" wrap="nowrap" data-testid="status-bar">
      {editor && <UpdateAllButton />}
      <UnstyledButton onClick={() => (location.hash = "#/jobs")} style={{ minWidth: 0, flex: 1 }} aria-label="Jobs">
        <Group gap="xs" wrap="nowrap">
          {s.job ? (
            <>
              <Box w={120} style={{ flexShrink: 0 }}>
                <Progress size="sm" value={s.job.percent ?? 100} striped={s.job.percent == null} animated={s.job.percent == null} />
              </Box>
              <Text size="xs" truncate>
                <b>{s.job.label}</b>
                {s.job.detail ? ` · ${s.job.detail}` : ""}
              </Text>
            </>
          ) : (
            <Text size="xs" c="dimmed">No job running</Text>
          )}
          {s.others > 0 && (
            <Text size="xs" c="dimmed" style={{ flexShrink: 0 }}>
              {s.others} more running
            </Text>
          )}
          {s.queued > 0 && (
            <Text size="xs" c="dimmed" style={{ flexShrink: 0 }}>
              {s.queued} queued
            </Text>
          )}
        </Group>
      </UnstyledButton>
      <Text size="xs" c="dimmed" style={{ flexShrink: 0 }} data-testid="status-totals">
        {totalsText(s)}
      </Text>
    </Group>
  );
}
