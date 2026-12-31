// Jobs: the job queue and a live log. Libraries (crawls) and Database
// Maintenance have their own places (LibrariesPage, Settings → Maintenance).
import { ActionIcon, Badge, Box, Button, Card, CloseButton, Group, Progress, ScrollArea, SegmentedControl, Stack, Text, Title, UnstyledButton } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconPlayerPause, IconPlayerPlay, IconPlayerStop } from "@tabler/icons-react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";

import { api, unwrap } from "../api/client";
import { type ServerEvent, useServerEvent } from "../api/events";
import { hasRole, useUser } from "../auth/user";
import { changesText, countsText, describe, elapsed, isActive, type Job, percent, progressText, sortJobs, stateColor, stateLabel } from "./jobs";
import { jobFromHash } from "./notices";
import classes from "./JobsPage.module.css";
import { useShortPath } from "../paths";
import { count as counted } from "../plural";
import { showError } from "../notify";
import { useNow } from "../useNow";
import { JOBS_QUERY } from "./queries";

export function JobsPage() {
  const short = useShortPath();
  const user = useUser();
  const editor = hasRole(user, "editor");
  const jobs = useQuery(JOBS_QUERY);
  // A notice's "Open result" names the job in the address (`#/jobs?job=12`).
  const [selected, setSelected] = useState<number | null>(() => jobFromHash(location.hash));
  useEffect(() => {
    const follow = () => {
      const id = jobFromHash(location.hash);
      if (id != null) setSelected(id);
    };
    window.addEventListener("hashchange", follow);
    return () => window.removeEventListener("hashchange", follow);
  }, []);
  const list = sortJobs(jobs.data ?? []);
  const now = useNow(list.some(isActive));
  const shown = list.some((j) => j.id === selected) ? selected : list[0]?.id ?? null;
  const queryClient = useQueryClient();
  const clear = async () => {
    try {
      const { count } = unwrap(await api.DELETE("/api/jobs"));
      notifications.show({ message: count ? `Cleared ${counted(count, "finished job")}` : "Nothing to clear: the jobs left hold results" });
      await queryClient.invalidateQueries({ queryKey: ["jobs"] });
    } catch (err) {
      showError(err);
    }
  };

  return (
    <div className={classes.layout}>
      <Stack gap="md" className={classes.column}>
        <Card withBorder className={classes.jobs}>
          <Group justify="space-between" mb="xs">
            <Title order={5}>Jobs</Title>
            {editor && list.some((j) => !isActive(j)) && (
              <Button
                size="compact-xs"
                variant="default"
                title="Removes finished jobs from the list. Jobs holding results (duplicate searches, record lists, AI suggestions) stay."
                onClick={clear}
                data-testid="jobs-clear"
              >
                Clear finished
              </Button>
            )}
          </Group>
          <ScrollArea.Autosize mah="calc(100vh - 160px)">
            {list.map((job) => {
              const p = percent(job);
              return (
                <UnstyledButton
                  key={job.id}
                  className={classes.job}
                  data-selected={job.id === shown || undefined}
                  onClick={() => setSelected(job.id)}
                  data-testid="job"
                >
                  <Group justify="space-between" wrap="nowrap">
                    <Text size="sm" truncate flex={1}>
                      {describe(job, short)}
                    </Text>
                    <Badge color={stateColor(job)} variant="light" size="sm">
                      {stateLabel(job)}
                    </Badge>
                    {editor && isActive(job) && (
                      <ActionIcon
                        size="sm"
                        variant="subtle"
                        aria-label={job.paused ? "Continue" : "Pause"}
                        title={job.paused ? "Continue" : "Pause (at the job's next checkpoint)"}
                        data-testid="job-pause"
                        onClick={async (e) => {
                          e.stopPropagation();
                          const path = job.paused ? "/api/jobs/{id}/resume" : "/api/jobs/{id}/pause";
                          await api.POST(path, { params: { path: { id: job.id } } });
                        }}
                      >
                        {job.paused ? <IconPlayerPlay size={14} /> : <IconPlayerPause size={14} />}
                      </ActionIcon>
                    )}
                    {editor && isActive(job) && (
                      <ActionIcon
                        size="sm"
                        variant="subtle"
                        color="red"
                        aria-label="Cancel"
                        onClick={async (e) => {
                          e.stopPropagation();
                          await api.DELETE("/api/jobs/{id}", { params: { path: { id: job.id } } });
                        }}
                      >
                        <IconPlayerStop size={14} />
                      </ActionIcon>
                    )}
                  </Group>
                  {job.state === "running" && <Progress value={p ?? 100} striped={p === null} animated={p === null && !job.paused} color={job.paused ? "yellow" : undefined} size="sm" mt={4} />}
                  <Text size="xs" c="dimmed" truncate>
                    {[job.phase && job.state === "running" ? job.phase : job.message, progressText(job, now), elapsed(job, now), job.user].filter(Boolean).join(" · ")}
                  </Text>
                  {countsText(job) && (
                    <Text size="xs" c="dimmed" truncate>
                      {countsText(job)}
                    </Text>
                  )}
                </UnstyledButton>
              );
            })}
            {list.length === 0 && (
              <Text size="sm" c="dimmed">
                No jobs yet.
              </Text>
            )}
          </ScrollArea.Autosize>
        </Card>
      </Stack>

      <Stack gap="md" className={classes.column}>
        {shown != null && <JobLog id={shown} job={list.find((j) => j.id === shown)} />}
      </Stack>

    </div>
  );
}

/** A job's log: what the server kept when it was opened, then new lines as they arrive; `onClose` adds a
 * button that hides it. */
export function JobLog({ id, job, onClose }: { id: number; job: Job | undefined; onClose?: () => void }) {
  const short = useShortPath();
  const detail = useQuery({
    queryKey: ["job-log", id],
    queryFn: async () => unwrap(await api.GET("/api/jobs/{id}", { params: { path: { id } } })).log,
    staleTime: Infinity,
  });
  const [extra, setExtra] = useState<string[]>([]);
  const viewport = useRef<HTMLDivElement>(null);
  useEffect(() => setExtra([]), [id]);
  const onEvent = useCallback(
    (e: ServerEvent) => {
      if (e.type === "job_log" && e.id === id) setExtra((x) => [...x.slice(-5000), e.line]);
    },
    [id],
  );
  useServerEvent(onEvent);
  // Lines sent while the event stream was down are only in the server's log: read it again at the end.
  const ended = !!job && !isActive(job);
  const { refetch } = detail;
  useEffect(() => {
    if (ended) void refetch().then((r) => r.isSuccess && setExtra([]));
  }, [ended, id, refetch]);
  const lines = [...(detail.data ?? []), ...extra];
  // A crawl opens on the archives it changed; its log is one click away.
  const counts = job?.counts;
  const [view, setView] = useState<"log" | "changes" | null>(null);
  useEffect(() => setView(null), [id]);
  const showChanges = !!counts && (view ?? "changes") === "changes";
  const changes = useQuery({
    queryKey: ["job-changes", id, counts?.new, counts?.updated, counts?.deleted],
    queryFn: async () => unwrap(await api.GET("/api/jobs/{id}", { params: { path: { id } } })).changes,
    enabled: showChanges,
    placeholderData: keepPreviousData,
  });
  useEffect(() => {
    if (!showChanges) viewport.current?.scrollTo({ top: viewport.current.scrollHeight });
  }, [lines.length, showChanges]);
  return (
    <Card withBorder className={classes.logCard}>
      <Group justify="space-between" mb="xs" wrap="nowrap">
        {counts ? (
          <SegmentedControl
            size="xs"
            value={showChanges ? "changes" : "log"}
            onChange={(v) => setView(v as "log" | "changes")}
            data={[
              { value: "changes", label: "Changes" },
              { value: "log", label: "Log" },
            ]}
          />
        ) : (
          <Title order={5}>Log</Title>
        )}
        <Group gap={4} wrap="nowrap" style={{ minWidth: 0 }}>
          {job && (
            <Text size="xs" c="dimmed" truncate>
              {describe(job, short)}
            </Text>
          )}
          {onClose && <CloseButton size="sm" aria-label="Hide the log" onClick={onClose} />}
        </Group>
      </Group>
      <ScrollArea viewportRef={viewport} className={classes.log} data-testid="job-log">
        <Box component="pre" m={0} fz="xs" ff="monospace">
          {showChanges ? (
            changesText(counts, changes.data)
          ) : (
            <>
              {lines.map((line, i) => (
                <span key={i} style={line.startsWith("Error:") ? { color: "var(--mantine-color-red-text)" } : undefined}>
                  {i ? "\n" : ""}
                  {line}
                </span>
              ))}
              {job?.message && !isActive(job) ? `\n\n${job.message}` : ""}
            </>
          )}
        </Box>
      </ScrollArea>
    </Card>
  );
}
