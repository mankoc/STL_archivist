// The archive's files, as the last crawl or rescan read its catalog: the model's
// warnings and why each is raised, then a folder tree with the files behind them and the
// folders holding them highlighted. The
// model files the server can show (`/viewable`, read from the archive now) open in the
// model viewer. The detail pane's Files tab. Administrators tick files and folders to remove
// them from the archive, once the library settings allow it. Editors right-click a file that is
// taken for presupported, or a folder of them, to say that it is not.
import { ActionIcon, Alert, Button, Checkbox, getTreeExpandedState, Group, Loader, Menu, Stack, Text, Tooltip, Tree, useTree } from "@mantine/core";
import { IconAlertTriangle, IconChevronRight, IconCube, IconFile, IconFolder, IconTrash, IconZoomCheck, IconZoomCancel } from "@tabler/icons-react";
import { queryOptions, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { hasRole, useUser } from "../auth/user";
import { formatSize } from "../format";
import { showError } from "../notify";
import { TREE_STEP, TreeLines } from "../TreeLines";
import { nodeTrails, TOP } from "../treeTrails";
import { fileTree } from "./fileTree";
import { useRemovable } from "./MarkFileItem";
import { type DetectedFile, markLabel, type PresupportMark, presupportMark } from "./notPresupported";
import { PointerMenu } from "./PointerMenu";
import { chosenFiles, folderTick, toggleFiles } from "./removeFiles";
import { RemoveFilesModal } from "./RemoveFilesModal";
import { warningsByFile, whyText } from "./warnings";
import classes from "./DetailPane.module.css";

/** The files in a model's archive, as last read from its catalog. */
export const archiveFilesQuery = (id: number) =>
  queryOptions({
    queryKey: ["model-files", id],
    queryFn: async () => unwrap(await api.GET("/api/models/{id}/archive-files", { params: { path: { id } } })),
  });

/** The files in a model's archive as a tree; model files open in the viewer. */
export function FileList({ id, archive, missing, warned, ticked, onTick, show, onView }: {
  id: number;
  /** The archive's file name. */
  archive: string;
  missing: boolean;
  warned: boolean;
  /** The files ticked for removal (kept by the pane, so that thumbnails can tick theirs too). */
  ticked: ReadonlySet<string>;
  onTick: (names: ReadonlySet<string>) => void;
  /** A file to scroll to. */
  show: string | null;
  onView: (file: string) => void;
}) {
  const removable = useRemovable(missing);
  const q = useQuery(archiveFilesQuery(id));
  // The same query as the model viewer's file list; none when the archive cannot be read.
  const models = useQuery({
    queryKey: ["model-viewable", id],
    queryFn: async () => unwrap(await api.GET("/api/models/{id}/viewable", { params: { path: { id } } })),
    retry: false,
  });
  const viewable = useMemo(() => new Set((models.data ?? []).map((f) => f.name)), [models.data]);
  // The same query as Warning details; it opens the archive, so only with warnings to explain.
  const details = useQuery({
    queryKey: ["model-warnings", id],
    queryFn: async () => unwrap(await api.GET("/api/models/{id}/warnings", { params: { path: { id } } })),
    enabled: warned,
    retry: false,
  });
  const warnings = useMemo(() => warningsByFile(details.data?.sections ?? []), [details.data]);
  const archiveSize = useMemo(() => (q.data ?? []).reduce((a, f) => a + (f.size ?? 0), 0), [q.data]);
  if (q.isPending) return <Loader size="sm" />;
  if (q.isError) return <Alert color="red">{q.error.message}</Alert>;
  if (!q.data.length) {
    return (
      <Text size="sm" c="dimmed">
        No file list yet: Rescan reads it, or Settings → Maintenance → Read missing file lists for every archive without one.
      </Text>
    );
  }
  return (
    <Stack gap="sm">
      {details.data && details.data.sections.length > 0 && (
        <Stack gap={4} data-testid="warning-sections">
          {details.data.sections.map((s) => (
            <Group key={s.warning} gap={6} wrap="nowrap" align="flex-start">
              <IconAlertTriangle size={14} color="var(--mantine-color-orange-text)" style={{ flexShrink: 0, marginTop: 2 }} />
              <Text size="xs">
                <Text span size="xs" fw={600} c="orange">
                  {s.warning}
                </Text>
                <Text span size="xs" c="dimmed">
                  {" — "}
                  {s.note ?? whyText(s.warning, s.members, archiveSize)}
                </Text>
              </Text>
            </Group>
          ))}
          {details.data.error && (
            <Text size="xs" c="dimmed">
              {details.data.error}
            </Text>
          )}
        </Stack>
      )}
      <FileTreeView key={id} id={id} archive={archive} removable={removable} files={q.data} viewable={viewable} warnings={warnings} ticked={ticked} onTick={onTick} show={show} onView={onView} />
    </Stack>
  );
}

/** The archive's folders and files, all folders open; model files have a view button, and files behind a warning stand out. */
function FileTreeView({ id, archive, removable, files, viewable, warnings, ticked, onTick, show, onView }: {
  id: number;
  archive: string;
  /** Files can be ticked and removed. */
  removable: boolean;
  files: (DetectedFile & { size?: number | null; supports_found: boolean })[];
  /** The model files the viewer can show. */
  viewable: Set<string>;
  /** The warnings each file triggers. */
  warnings: Map<string, string[]>;
  ticked: ReadonlySet<string>;
  onTick: (names: ReadonlySet<string>) => void;
  show: string | null;
  onView: (file: string) => void;
}) {
  const tree = useMemo(() => fileTree(files), [files]);
  const trails = useMemo(() => nodeTrails(tree.data), [tree]);
  const controller = useTree({ initialExpandedState: getTreeExpandedState(tree.data, "*") });
  const [confirming, setConfirming] = useState(false);
  const chosen = useMemo(() => chosenFiles(files, ticked), [files, ticked]);
  const editor = hasRole(useUser(), "editor");
  const queryClient = useQueryClient();
  const marked = useMemo(() => new Set(files.filter((f) => f.not_presupported).map((f) => f.name)), [files]);
  const found = useMemo(() => new Set(files.filter((f) => f.supports_found && !f.not_presupported).map((f) => f.name)), [files]);
  const [menu, setMenu] = useState<{ x: number; y: number; mark: PresupportMark; about: string } | null>(null);
  const setMark = async (body: PresupportMark) => {
    try {
      unwrap(await api.POST("/api/models/{id}/not-presupported", { params: { path: { id } }, body }));
      await reloadAfterWrite(queryClient, ["model-files", "model-warnings", "model", "rows", "ids", "tree"]);
    } catch (err) {
      showError(err);
    }
  };
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (show != null) root.current?.querySelector(`[data-file="${CSS.escape(show)}"]`)?.scrollIntoView({ block: "center" });
  }, [show]);
  return (
    <Stack gap={4} ref={root} data-testid="file-list">
      <Group gap="xs" justify="space-between">
        <Text size="xs" c="dimmed">
          {files.length} file{files.length === 1 ? "" : "s"}
          {warnings.size > 0 && `, ${warnings.size} with a warning`}
        </Text>
        <Group gap={4}>
          <Button size="compact-xs" variant="subtle" onClick={() => controller.expandAllNodes()}>Expand all</Button>
          <Button size="compact-xs" variant="subtle" onClick={() => controller.collapseAllNodes()}>Collapse all</Button>
        </Group>
      </Group>
      {removable && chosen.files.length > 0 && (
        <Group gap="xs" className={classes.removeBar} data-testid="remove-files-bar">
          <Tooltip label="These are all its files: delete the archive instead" disabled={!chosen.everything}>
            <Button size="compact-xs" color="red" variant="light" leftSection={<IconTrash size={12} />} data-disabled={chosen.everything || undefined}
              onClick={() => !chosen.everything && setConfirming(true)} data-testid="remove-files">
              Remove {chosen.files.length} ({formatSize(chosen.size)})…
            </Button>
          </Tooltip>
          <Button size="compact-xs" variant="subtle" onClick={() => onTick(new Set())}>Clear</Button>
        </Group>
      )}
      {confirming && (
        <RemoveFilesModal
          id={id}
          archive={archive}
          files={chosen.files}
          size={chosen.size}
          onClose={() => setConfirming(false)}
          onRemoved={() => {
            setConfirming(false);
            onTick(new Set());
          }}
        />
      )}
      <PointerMenu at={menu} onClose={() => setMenu(null)} testId="file-menu">
        {menu && (
          <Menu.Item leftSection={menu.mark.marked ? <IconZoomCancel size={14} /> : <IconZoomCheck size={14} />} onClick={() => void setMark(menu.mark)} data-testid="mark-not-presupported">
            {markLabel(menu.mark)}
            <Text size="xs" c="dimmed" maw={280} style={{ overflowWrap: "anywhere" }}>{menu.about}</Text>
          </Menu.Item>
        )}
      </PointerMenu>
      <Tree
        data={tree.data}
        tree={controller}
        levelOffset={TREE_STEP}
        renderNode={({ node, expanded, hasChildren, elementProps }) => {
          const info = tree.info.get(node.value)!;
          const reasons = info.kind === "file" ? warnings.get(info.name!) : undefined;
          // A folder stands out too, so a closed one does not hide its files.
          const warned = reasons != null || (info.files ?? []).some((f) => warnings.has(f));
          const color = warned ? "orange" : undefined;
          const names = info.kind === "file" ? [info.name!] : info.files!;
          const tick = removable ? folderTick(ticked, names) : "none";
          const name = <Text size="xs" c={color} fw={reasons ? 600 : undefined} style={{ flex: 1, minWidth: 60, overflowWrap: "anywhere" }}>{node.label}</Text>;
          return (
            <Group gap={6} wrap="nowrap" {...elementProps} data-file={info.name} style={{ ...elementProps.style, position: "relative", minHeight: 24 }}
              onContextMenu={(e) => {
                const mark = editor ? presupportMark(files, names) : null;
                if (!mark) return; // the browser's own menu
                e.preventDefault();
                setMenu({ x: e.clientX, y: e.clientY, mark, about: info.name ?? String(node.label) });
              }}>
              <TreeLines trail={trails.get(node.value) ?? TOP} start={7} reach={hasChildren ? 0 : 16} />
              {hasChildren ? (
                <IconChevronRight size={14} style={{ flexShrink: 0, transform: expanded ? "rotate(90deg)" : undefined }} />
              ) : (
                <span style={{ width: 14, flexShrink: 0 }} />
              )}
              {removable && (
                <Checkbox
                  size="xs"
                  checked={tick === "all"}
                  indeterminate={tick === "some"}
                  onChange={() => onTick(toggleFiles(ticked, names))}
                  onClick={(e) => e.stopPropagation()}
                  aria-label={`Select ${info.name ?? node.label}`}
                />
              )}
              {info.kind === "folder" ? (
                <IconFolder size={14} color={warned ? "var(--mantine-color-orange-text)" : undefined} style={{ flexShrink: 0 }} />
              ) : reasons ? (
                <IconAlertTriangle size={14} color="var(--mantine-color-orange-text)" style={{ flexShrink: 0 }} />
              ) : (
                <IconFile size={14} style={{ flexShrink: 0 }} />
              )}
              {reasons ? <Tooltip label={reasons.join(", ")}>{name}</Tooltip> : name}
              {info.kind === "file" && found.has(info.name!) && (
                <Tooltip label="Check for supports found some in the file's shape">
                  <Text size="xs" c="dimmed" fs="italic" style={{ flexShrink: 0 }}>supports found</Text>
                </Tooltip>
              )}
              {info.kind === "file" && marked.has(info.name!) && (
                <Tooltip label="Marked as a false positive: it is not counted as presupported">
                  <Text size="xs" c="dimmed" fs="italic" style={{ flexShrink: 0 }}>not presupported</Text>
                </Tooltip>
              )}
              {info.kind === "folder" ? (
                <Text size="xs" c="dimmed" ta="right" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>{info.files!.length} · {formatSize(info.size)}</Text>
              ) : (
                <Text size="xs" ta="right" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>{formatSize(info.size)}</Text>
              )}
              <span style={{ width: 24, flexShrink: 0 }}>
                {info.kind === "file" && viewable.has(info.name!) && (
                  <Tooltip label="View">
                    <ActionIcon
                      size="sm"
                      variant="subtle"
                      aria-label={`View ${info.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onView(info.name!);
                      }}
                    >
                      <IconCube size={14} />
                    </ActionIcon>
                  </Tooltip>
                )}
              </span>
            </Group>
          );
        }}
      />
    </Stack>
  );
}
