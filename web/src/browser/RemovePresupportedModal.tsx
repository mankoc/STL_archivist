// Remove presupported files: the presupported .stl files of the selected models' archives as a tree,
// each archive with its files, to tick, to look at in the model viewer, and to remove in one job.
import { ActionIcon, Alert, Button, Checkbox, getTreeExpandedState, Group, Loader, Modal, ScrollArea, Stack, Text, Tooltip, Tree, useTree } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconChevronRight, IconCube, IconFile, IconFileZip } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";

import { api, unwrap } from "../api/client";
import { baseName, formatSize } from "../format";
import { postJob } from "../jobs/queries";
import { showError } from "../notify";
import { useShortPath } from "../paths";
import { count } from "../plural";
import { TREE_STEP, TreeLines } from "../TreeLines";
import { nodeTrails, TOP } from "../treeTrails";
import { ModelViewer } from "../viewer/ModelViewer";
import { CheckFirst, RemovalNote, useTrash } from "./RemoveFilesModal";
import { folderTick, toggleFiles } from "./removeFiles";
import { fileKey, fileKeys, firstTicks, type PresupportedArchive, toRemove } from "./removePresupported";

/** The archives start open up to this many files. */
const OPEN_FILES = 300;

/** What the model viewer shows: a file of an archive, or its first one (null). */
interface View {
  archive: PresupportedArchive;
  file: string | null;
}

export function RemovePresupportedModal({ ids, onClose }: { ids: number[]; onClose: () => void }) {
  // Always asked again: what is listed is what goes.
  const found = useQuery({
    queryKey: ["presupported-files", ids],
    queryFn: async () => unwrap(await api.POST("/api/models/presupported-files", { body: { ids } })),
    gcTime: 0,
    staleTime: 0,
  });
  const trash = useTrash();
  const archives = useMemo(() => found.data ?? [], [found.data]);
  // The ticks set here; until one is, those to start with.
  const [own, setOwn] = useState<ReadonlySet<string> | null>(null);
  const ticked = useMemo(() => own ?? firstTicks(archives), [own, archives]);
  const chosen = useMemo(() => toRemove(archives, ticked), [archives, ticked]);
  const only = archives.filter((a) => a.only_presupported).length;
  const [check, setCheck] = useState(false);
  const [sending, setSending] = useState(false);
  const [view, setView] = useState<View | null>(null);
  const remove = async () => {
    setSending(true);
    try {
      await postJob({ kind: "remove_files_from_archives", archives: chosen.archives, check_supports: check });
      notifications.show({ message: "Removing files queued: follow it on the Jobs page" });
      onClose();
    } catch (err) {
      showError(err);
      setSending(false);
    }
  };
  return (
    <>
      {/* Esc closes the viewer over it, not both. */}
      <Modal opened onClose={onClose} closeOnEscape={view == null} title="Remove presupported files" size="xl" data-testid="remove-presupported-modal">
        <Stack gap="sm">
          {found.isPending && <Loader size="sm" />}
          {found.isError && <Alert color="red">{found.error.message}</Alert>}
          {found.data && (
            <Text size="sm" data-testid="presupported-summary">
              {archives.length === 0
                ? "None of the selected models has the warning “Models with presupported stl” and presupported STL files in its archive."
                : <>{count(chosen.files, "file")} ({formatSize(chosen.size)} unpacked) will be removed from {count(chosen.archives.length, "archive")}.</>}
              {archives.length > 0 && archives.length < ids.length && ` Left out: ${count(ids.length - archives.length, "selected model")} without such files or warning.`}
            </Text>
          )}
          {only > 0 && (
            <Text size="xs" c="orange">
              {only === 1 ? "One archive has" : `${only.toLocaleString()} archives have`} only presupported model files and would be left with nothing else to print, so {only === 1 ? "it starts" : "they start"} unticked.
            </Text>
          )}
          {archives.length > 0 && (
            <>
              <ArchiveTree archives={archives} ticked={ticked} onTick={setOwn} onView={setView} />
              <CheckFirst checked={check} onChange={setCheck} />
              <RemovalNote archives={chosen.paths} trash={trash} />
              <Text size="xs" c="dimmed">
                An archive that cannot be changed (a solid .rar, for example) stays as it is; the job’s log names it.
              </Text>
            </>
          )}
          <Group justify="flex-end">
            <Button variant="default" onClick={onClose}>{found.data && archives.length === 0 ? "Close" : "Cancel"}</Button>
            {archives.length > 0 && (
              <Button color="red" onClick={() => void remove()} loading={sending} disabled={!trash || chosen.files === 0} data-testid="confirm-remove-presupported">
                Remove {count(chosen.files, "file")}
              </Button>
            )}
          </Group>
        </Stack>
      </Modal>
      {view && (
        <ModelViewer
          id={view.archive.id}
          title={baseName(view.archive.archive_path)}
          file={view.file}
          clientPath={null}
          onAddImage={null}
          onClose={() => setView(null)}
        />
      )}
    </>
  );
}

/** The archives, each with its presupported files below it. */
function ArchiveTree({ archives, ticked, onTick, onView }: {
  archives: PresupportedArchive[];
  ticked: ReadonlySet<string>;
  onTick: (ticked: ReadonlySet<string>) => void;
  onView: (view: View) => void;
}) {
  const short = useShortPath();
  const { data, rows } = useMemo(() => {
    const rows = new Map<string, { archive: PresupportedArchive; file: PresupportedArchive["files"][number] | null }>();
    const data = archives.map((archive) => {
      rows.set(String(archive.id), { archive, file: null });
      const files = [...archive.files].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true }));
      const children = files.map((file) => {
        const value = fileKey(archive.id, file.name);
        rows.set(value, { archive, file });
        return { value, label: file.name };
      });
      return { value: String(archive.id), label: archive.archive_path, children };
    });
    return { data, rows };
  }, [archives]);
  const trails = useMemo(() => nodeTrails(data), [data]);
  const controller = useTree({ initialExpandedState: rows.size - archives.length <= OPEN_FILES ? getTreeExpandedState(data, "*") : {} });
  const all = useMemo(() => archives.flatMap(fileKeys), [archives]);
  const allTicked = folderTick(ticked, all);
  return (
    <Stack gap={4}>
      <Group gap="xs" justify="space-between">
        <Checkbox
          size="xs"
          label="All files"
          checked={allTicked === "all"}
          indeterminate={allTicked === "some"}
          onChange={() => onTick(toggleFiles(ticked, all))}
          data-testid="tick-all-presupported"
        />
        <Group gap={4}>
          <Button size="compact-xs" variant="subtle" onClick={() => controller.expandAllNodes()}>Expand all</Button>
          <Button size="compact-xs" variant="subtle" onClick={() => controller.collapseAllNodes()}>Collapse all</Button>
        </Group>
      </Group>
      {/* shortcut: every archive is a row of the page, a virtual list when thousands are selected at once. */}
      <ScrollArea.Autosize mah="45vh" type="auto" offsetScrollbars>
        <Tree
          data={data}
          tree={controller}
          levelOffset={TREE_STEP}
          data-testid="presupported-tree"
          renderNode={({ node, expanded, hasChildren, elementProps }) => {
            const { archive, file } = rows.get(node.value)!;
            const keys = file ? [node.value] : fileKeys(archive);
            const tick = folderTick(ticked, keys);
            const name = file?.name ?? baseName(archive.archive_path);
            return (
              <Group gap={6} wrap="nowrap" {...elementProps} style={{ ...elementProps.style, position: "relative", minHeight: 24 }}>
                <TreeLines trail={trails.get(node.value) ?? TOP} start={7} reach={hasChildren ? 0 : 16} />
                {hasChildren ? (
                  <IconChevronRight size={14} style={{ flexShrink: 0, transform: expanded ? "rotate(90deg)" : undefined }} />
                ) : (
                  <span style={{ width: 14, flexShrink: 0 }} />
                )}
                <Checkbox
                  size="xs"
                  checked={tick === "all"}
                  indeterminate={tick === "some"}
                  onChange={() => onTick(toggleFiles(ticked, keys))}
                  onClick={(e) => e.stopPropagation()}
                  aria-label={`Select ${name}`}
                />
                {file ? <IconFile size={14} style={{ flexShrink: 0 }} /> : <IconFileZip size={14} style={{ flexShrink: 0 }} />}
                <Text size="xs" fw={file ? undefined : 600} title={file ? undefined : archive.archive_path} style={{ flex: 1, minWidth: 60, overflowWrap: "anywhere" }}>
                  {file ? file.name : short(archive.archive_path)}
                </Text>
                {!file && archive.only_presupported && <Text size="xs" c="orange" fs="italic" style={{ flexShrink: 0 }}>nothing else to print</Text>}
                <Text size="xs" c={file ? undefined : "dimmed"} ta="right" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>
                  {file ? formatSize(file.size) : `${archive.files.length} · ${formatSize(archive.files.reduce((n, f) => n + (f.size ?? 0), 0))}`}
                </Text>
                <Tooltip label={file ? "View" : "View the model"}>
                  <ActionIcon
                    size="sm"
                    variant="subtle"
                    aria-label={`View ${name}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onView({ archive, file: file?.name ?? null });
                    }}
                  >
                    <IconCube size={14} />
                  </ActionIcon>
                </Tooltip>
              </Group>
            );
          }}
        />
      </ScrollArea.Autosize>
    </Stack>
  );
}
