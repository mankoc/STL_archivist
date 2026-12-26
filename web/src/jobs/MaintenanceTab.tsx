// Settings → Maintenance (the desktop's Database Maintenance dialog): checks that
// produce a record list (Verify, duplicate entries), the actions on that list
// (Find Moved in DB, Search in Folder, Merge Moved, Remove), warning re-checks and
// the store jobs. Sidecars, backups and workers have tabs of their own.
import { Alert, Badge, Button, Card, Checkbox, Group, Modal, NumberInput, Progress, Stack, Table, Text, Title } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useMemo, useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { hasRole, useUser } from "../auth/user";
import { FolderPicker } from "./FolderPicker";
import { describe, isActive, type Job, type JobRequest, percent, progressText } from "./jobs";
import { JobLog } from "./JobsPage";
import classes from "./JobsPage.module.css";
import { useShortPath } from "../paths";
import { isMissing, isMoved, latestRecordsJob, type RecordRow, STATUS_COLOR, targets } from "./maintenance";
import { RemovedCard, showRemoved } from "./RemovedPackages";
import { useStartJob } from "./useStartJob";
import { count } from "../plural";

export function MaintenanceTab() {
  const user = useUser();
  const editor = hasRole(user, "editor");
  const admin = hasRole(user, "admin");
  const { jobs, start, current } = useStartJob();
  const [keep, setKeep] = useState<number>(5);
  const [replaceLinks, setReplaceLinks] = useState(false);
  const [confirmMissing, setConfirmMissing] = useState(false);
  const queryClient = useQueryClient();
  const removeMissing = async () => {
    setConfirmMissing(false);
    try {
      const r = unwrap(await api.POST("/api/maintenance/remove-missing"));
      showRemoved(queryClient, `${count(r.removed, "missing archive record")} removed.`, r.restore);
    } catch (err) {
      notifications.show({ color: "red", title: "Could not remove", message: (err as Error).message });
    }
  };

  return (
    <div className={classes.layout}>
      <Modal opened={confirmMissing} onClose={() => setConfirmMissing(false)} title="Remove missing archives" size="sm">
        <Text size="sm" mb="md">
          Delete the records, tags and thumbnails of every archive marked missing? The archive files are not touched; an archive
          that comes back is added again by the next crawl. The records are kept 30 days for Restore.
        </Text>
        <Group justify="flex-end" gap="xs">
          <Button size="xs" variant="default" onClick={() => setConfirmMissing(false)}>Cancel</Button>
          <Button size="xs" color="red" onClick={() => void removeMissing()} data-testid="confirm-remove-missing">Remove</Button>
        </Group>
      </Modal>
      <Stack gap="md" className={classes.column}>
        {!editor && (
          <Alert>Maintenance runs as server jobs, which need the editor role.</Alert>
        )}
        <Card withBorder>
          <Title order={5} mb="xs">
            Records
          </Title>
          <Stack gap="xs">
            <Action label="Verify archives" disabled={!editor} onClick={() => start({ kind: "verify_archives" })} testId="verify">
              Looks up every archive on disk, unchanged in size; the list beside shows the missing and moved ones.
            </Action>
            <Action label="Find duplicate entries" disabled={!editor} onClick={() => start({ kind: "find_duplicate_entries" })}>
              Lists records with the same content, or the same file name and size.
            </Action>
            <Action label="Read missing file lists" disabled={!editor} onClick={() => start({ kind: "read_file_lists" })} testId="read-file-lists">
              Reads the file and STL lists of archives that have none (crawls open only new and changed archives; sidecars carry neither).
            </Action>
          </Stack>
        </Card>
        <Card withBorder>
          <Title order={5} mb="xs">
            Warnings
          </Title>
          <Stack gap="xs">
            <Action label="Check images warning" disabled={!editor} onClick={() => start({ kind: "recheck_warnings", warning: "no_images" })}>
              Re-reads every archive's file list and sets or clears <i>Archive without images</i>, without a rescan.
            </Action>
            <Action label="Check presupport warning" disabled={!editor} onClick={() => start({ kind: "recheck_warnings", warning: "presupported" })}>
              The same for <i>Models with presupported stl</i>, with the presupport patterns of the settings.
            </Action>
          </Stack>
        </Card>
        <Card withBorder>
          <Title order={5} mb="xs">
            Links and info.json
          </Title>
          <Stack gap="xs">
            <Action label="Re-read links and info.json" disabled={!editor} onClick={() => start({ kind: "reread_links", overwrite: replaceLinks })} testId="reread-links">
              Reads every archive's .url link and info.json again, as a crawl does (inside the archive, beside it, or in the folder
              above), without a rescan: URL, title, creator, type, description and release; their tags are added.
            </Action>
            <Checkbox size="xs" ml={ACTION_WIDTH + 12} label="Replace stored values (otherwise only empty fields are filled)" checked={replaceLinks}
              onChange={(e) => setReplaceLinks(e.currentTarget.checked)} />
          </Stack>
        </Card>
        <Card withBorder>
          <Title order={5} mb="xs">
            Images and storage
          </Title>
          <Stack gap="xs">
            <Action label="Compute missing image hashes" disabled={!editor} onClick={() => start({ kind: "recompute_dhashes", all: false })}>
              The perceptual hashes Duplicates compares images by, for the images that have none.
            </Action>
            <Action label="Recompute all image hashes" disabled={!editor} onClick={() => start({ kind: "recompute_dhashes", all: true })}>
              Every image's hash again.
            </Action>
            <Action label="Compute missing embeddings" disabled={!editor} onClick={() => start({ kind: "compute_embeddings", all: false })}>
              The CLIP embeddings Find by Image searches, for the images that have none.
            </Action>
            <Action label="Recompute all embeddings" disabled={!editor} onClick={() => start({ kind: "compute_embeddings", all: true })}>
              Every image's embedding again (after changing the CLIP model).
            </Action>
            <Action label="Prune images" disabled={!editor} onClick={() => start({ kind: "prune_images", keep })}>
              <Group gap="xs" wrap="nowrap" align="center">
                <NumberInput size="xs" aria-label="Images per model" min={0} w={80} value={keep} onChange={(v) => setKeep(Number(v) || 0)} />
                <span>images kept per model; the others are deleted with their thumbnails.</span>
              </Group>
            </Action>
            <Action label="Render missing previews" disabled={!editor} onClick={() => start({ kind: "render_previews" })} testId="render-previews">
              Draws a picture of each model that has no image, from its archive's largest model file (STL, OBJ, 3MF…),
              on the server. Crawls do it by themselves while <i>Draw a picture of the largest model file</i> is on in
              Settings → Library.
            </Action>
            <Action label="Remove PDF images" disabled={!editor} onClick={() => start({ kind: "remove_pdf_images" })} testId="remove-pdf-images">
              Deletes the thumbnails crawls made of PDFs' first pages, then checks the images warning again. To make no more,
              turn off <i>Make thumbnails of PDFs</i> in Settings → Library.
            </Action>
            {admin && (
              <Action label="Compact database" onClick={() => start({ kind: "compact_database" })}>
                Gives the space of deleted records back to the disk.
              </Action>
            )}
            <Action label="Remove missing archives" color="red" disabled={!editor} onClick={() => setConfirmMissing(true)} testId="remove-missing">
              Deletes the records of every archive marked missing (monitored folders mark vanished archives missing); the files are not touched.
            </Action>
          </Stack>
        </Card>
        <RemovedCard editor={editor} />
        {current && <JobLog id={current.id} job={current} />}
      </Stack>
      <Stack gap="md" className={classes.column}>
        <RecordList job={latestRecordsJob(jobs)} editor={editor} start={start} />
      </Stack>
    </div>
  );
}

function RecordList({ job, editor, start }: { job: Job | undefined; editor: boolean; start: (r: JobRequest) => Promise<void> }) {
  const short = useShortPath();
  const queryClient = useQueryClient();
  const finished = job != null && !isActive(job);
  const detail = useQuery({
    queryKey: ["job-result", job?.id],
    queryFn: async () => unwrap(await api.GET("/api/jobs/{id}", { params: { path: { id: job!.id } } })),
    enabled: finished,
  });
  const result = detail.data?.result;
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [gone, setGone] = useState<Set<number>>(new Set());
  const [picker, setPicker] = useState(false);
  const [confirm, setConfirm] = useState<RecordRow[] | null>(null);
  const rows = useMemo(
    () => (result?.type === "records" ? result.rows.filter((r) => !gone.has(r.id)) : []),
    [result, gone],
  );
  const pct = job ? percent(job) : null;
  const missing = targets(rows, selected, isMissing);
  const moved = targets(rows, selected, isMoved);
  const toggle = (id: number) => setSelected((s) => {
    const n = new Set(s);
    if (n.has(id)) n.delete(id);
    else n.add(id);
    return n;
  });
  const dropped = (ids: number[]) => {
    setGone((g) => new Set([...g, ...ids]));
    setSelected(new Set());
    void reloadAfterWrite(queryClient, ["ids"]);
  };

  const merge = async () => {
    try {
      const r = unwrap(await api.POST("/api/maintenance/merge-moved", { body: { items: moved.map((m) => ({ id: m.id, path: m.match_path })) } }));
      notifications.show({ message: `${count(r.merged, "record")} merged into their new location${r.errors ? `; ${r.errors} no longer exist` : ""}` });
      dropped(moved.map((m) => m.id));
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
  };
  const remove = async (list: RecordRow[]) => {
    setConfirm(null);
    try {
      const r = unwrap(await api.POST("/api/maintenance/remove", { body: { ids: list.map((m) => m.id) } }));
      const pruned = Object.entries(r.pruned).map(([t, n]) => `${n} ${t}`).join(", ");
      showRemoved(queryClient, `${count(r.removed, "record")} removed${pruned ? `; unused lookups pruned: ${pruned}` : ""}`, r.restore);
      dropped(list.map((m) => m.id));
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
  };

  return (
    <Card withBorder style={{ flex: 1, minHeight: 320, display: "flex", flexDirection: "column" }}>
      <Group justify="space-between" mb="xs">
        <Title order={5}>{job ? describe(job, short) : "Record list"}</Title>
        {job?.message && finished && <Text size="xs" c="dimmed" data-testid="records-message">{job.message}</Text>}
      </Group>
      {!job && <Text size="sm" c="dimmed">Run Verify archives or Find duplicate entries to list records here.</Text>}
      {job && !finished && (
        <Stack gap={4}>
          <Text size="xs" c="dimmed">{job.phase ?? "Working…"}</Text>
          <Progress value={pct ?? 100} animated striped={pct == null} />
          {progressText(job, Date.now() / 1000) && <Text size="xs" c="dimmed">{progressText(job, Date.now() / 1000)}</Text>}
        </Stack>
      )}
      {finished && result?.type === "records" && (
        <>
          {editor && (
            <Group gap="xs" mb="xs">
              <Button size="xs" variant="light" disabled={!missing.length} onClick={() => start({ kind: "find_moved", ids: missing.map((r) => r.id) })}>
                Find moved in DB ({missing.length})
              </Button>
              <Button size="xs" variant="light" disabled={!missing.length} onClick={() => setPicker(true)}>
                Search in folder… ({missing.length})
              </Button>
              <Button size="xs" variant="light" disabled={!moved.length} onClick={merge} data-testid="merge-moved">
                Merge moved ({moved.length})
              </Button>
              <Button size="xs" variant="light" color="red" disabled={!selected.size} onClick={() => setConfirm(rows.filter((r) => selected.has(r.id)))}>
                Remove selected ({selected.size})
              </Button>
              <Button size="xs" variant="light" color="red" disabled={!rows.some(isMissing)} onClick={() => setConfirm(rows.filter(isMissing))}>
                Remove all missing
              </Button>
            </Group>
          )}
          {rows.length === 0 ? (
            <Text size="sm" c="dimmed">Nothing to show: no problems found.</Text>
          ) : (
            <div style={{ overflow: "auto", minHeight: 0 }}>
              <Table fz="sm" striped highlightOnHover stickyHeader>
                <Table.Thead>
                  <Table.Tr>
                    <Table.Th w={32}>
                      <Checkbox size="xs" checked={selected.size > 0 && selected.size === rows.length}
                        indeterminate={selected.size > 0 && selected.size < rows.length}
                        onChange={() => setSelected(selected.size ? new Set() : new Set(rows.map((r) => r.id)))} />
                    </Table.Th>
                    <Table.Th w={130}>Status</Table.Th>
                    <Table.Th>Record</Table.Th>
                    <Table.Th>Match</Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {rows.map((r) => (
                    <Table.Tr key={`${r.id}-${r.status}`} data-testid="record-row">
                      <Table.Td><Checkbox size="xs" checked={selected.has(r.id)} onChange={() => toggle(r.id)} /></Table.Td>
                      <Table.Td><Badge size="sm" variant="light" color={STATUS_COLOR[r.status] ?? "gray"}>{r.status}</Badge></Table.Td>
                      <Table.Td>
                        <Text size="sm">{r.title || `#${r.id}`}</Text>
                        <Text size="xs" c="dimmed" style={{ wordBreak: "break-all" }}>{r.path}</Text>
                      </Table.Td>
                      <Table.Td><Text size="xs" style={{ wordBreak: "break-all" }}>{r.match_path}</Text></Table.Td>
                    </Table.Tr>
                  ))}
                </Table.Tbody>
              </Table>
            </div>
          )}
        </>
      )}
      <FolderPicker
        opened={picker}
        onClose={() => setPicker(false)}
        onPick={(folder) => {
          setPicker(false);
          void start({ kind: "search_folder", folder, ids: missing.map((r) => r.id) });
        }}
      />
      <Modal opened={confirm != null} onClose={() => setConfirm(null)} title="Remove records">
        <Stack>
          <Text size="sm">
            Remove {count(confirm?.length ?? 0, "record")} from the library? Their metadata and images are deleted (kept 30 days for Restore); the archive files are not touched.
          </Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setConfirm(null)}>Cancel</Button>
            <Button color="red" onClick={() => confirm && remove(confirm)} data-testid="confirm-remove">Remove</Button>
          </Group>
        </Stack>
      </Modal>
    </Card>
  );
}

/** The maintenance buttons' width, so that their explanations line up. */
const ACTION_WIDTH = 230;

/** A maintenance button and a line saying what it does. */
function Action({ label, onClick, disabled, color, testId, children }: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  color?: string;
  testId?: string;
  children: ReactNode;
}) {
  return (
    <Group gap="sm" wrap="nowrap" align="flex-start">
      <Button size="xs" variant="default" color={color} w={ACTION_WIDTH} style={{ flexShrink: 0 }} disabled={disabled} onClick={onClick} data-testid={testId}>
        {label}
      </Button>
      <Text size="xs" c="dimmed" component="div" pt={5} style={{ flex: 1 }}>
        {children}
      </Text>
    </Group>
  );
}
