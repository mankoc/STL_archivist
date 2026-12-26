// Libraries page: the relocatable collections crawls catalogue. A library
// has a name and one or more folders; each folder has a root on the server, a
// path pattern and records stored relative to the root. A library can be
// renamed, given another folder or removed; a folder can be crawled,
// monitored, moved to a new root (checked first, nothing re-read), moved to
// another library with its records, or removed.
import { ActionIcon, Alert, Anchor, Badge, Button, Card, Checkbox, Group, Menu, Modal, Select, Stack, Table, Text, TextInput, Title, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconArrowsExchange, IconArrowsMove, IconChevronDown, IconChevronRight, IconDots, IconEye, IconEyeOff, IconFolderOff, IconFolderPlus, IconPencil, IconPlayerPlay, IconTrash, IconX } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Fragment, useEffect, useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { dialogOf, useDialog } from "../dialog";
import { HelpLink } from "../help/HelpPage";
import { FolderPatterns } from "./FolderPatterns";
import { FolderPicker } from "./FolderPicker";
import { StoredPattern } from "./StoredPattern";
import { type JobRequest } from "./jobs";
import {
  folderAt,
  folderBadges,
  folderMoveText,
  folderRemovalText,
  folderStatus,
  groupKey,
  loadOpenGroups,
  saveOpenGroups,
  withGroup,
  type LibraryFolder,
  type LibraryInfo,
  libraryRemovalText,
  moveTargets,
  patternGroups,
  relativeTo,
  type Relocation,
  relocationText,
} from "./libraries";

const ADD_HASH = "#/libraries/add";

const fail = (title: string) => (err: unknown) => notifications.show({ color: "red", title, message: (err as Error).message });

/** What is being removed: a whole library, or one of its folders. */
type Removal = { lib: LibraryInfo; folder?: LibraryFolder };
type Renaming = { lib: LibraryInfo; name: string };
type Transfer = { lib: LibraryInfo; folder: LibraryFolder; to: string | null; name: string };

/** The card's dialogs, one at a time (`useDialog`). */
type Dialog =
  /** The folder picker: for a new library (`into` null) or to add a folder to one. */
  | { kind: "add"; into: LibraryInfo | null }
  | ({ kind: "rename" } & Renaming)
  | ({ kind: "remove" } & Removal)
  | { kind: "move"; folder: LibraryFolder }
  /** The picker of a folder to exclude, then the confirmation. */
  | { kind: "exclude"; folder: LibraryFolder }
  | { kind: "exclusion"; folder: LibraryFolder; rel: string }
  | ({ kind: "transfer" } & Transfer);

/** The move-to-library dialog's choice of a new library. */
const NEW = "new";

export function LibrariesCard({ editor, onCrawl, start }: {
  editor: boolean;
  /** Open the crawl dialog for a folder (a library folder's root) with its pattern. */
  onCrawl: (folder: string, pattern: string) => void;
  start: (r: JobRequest) => Promise<void>;
}) {
  const queryClient = useQueryClient();
  const libs = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const all = libs.data ?? [];
  const refresh = () => reloadAfterWrite(queryClient, ["libraries"]);
  const { dialog, open, close } = useDialog<Dialog>();
  /** The folder picker is open: for a new library (`null`) or to add a folder to one. */
  const adding = dialog?.kind === "add" ? dialog.into : undefined;
  const setAdding = (into: LibraryInfo | null | undefined) => (into === undefined ? close("add") : open({ kind: "add", into }));
  // `#/libraries/add` (the Library page's welcome panel) opens the picker for a new library.
  useEffect(() => {
    const fromHash = () => {
      if (location.hash !== ADD_HASH) return;
      history.replaceState(null, "", "#/libraries");
      open({ kind: "add", into: null });
    };
    fromHash();
    window.addEventListener("hashchange", fromHash);
    return () => window.removeEventListener("hashchange", fromHash);
  }, [open]);
  const renaming = dialogOf(dialog, "rename");
  const setRenaming = (r: Renaming | null) => (r ? open({ kind: "rename", ...r }) : close("rename"));
  const removing = dialogOf(dialog, "remove");
  const setRemoving = (r: Removal | null) => (r ? open({ kind: "remove", ...r }) : close("remove"));
  const moving = dialogOf(dialog, "move")?.folder ?? null;
  const setMoving = (folder: LibraryFolder | null) => (folder ? open({ kind: "move", folder }) : close("move"));
  const excluding = dialogOf(dialog, "exclude")?.folder ?? null;
  const setExcluding = (folder: LibraryFolder | null) => (folder ? open({ kind: "exclude", folder }) : close("exclude"));
  const exclusion = dialogOf(dialog, "exclusion");
  const setExclusion = (e: { folder: LibraryFolder; rel: string } | null) => (e ? open({ kind: "exclusion", ...e }) : close("exclusion"));
  /** The library folder whose folders' patterns are open. */
  const [patterns, setPatterns] = useState<number | null>(null);
  const transfer = dialogOf(dialog, "transfer");
  const setTransfer = (t: Transfer | null) => (t ? open({ kind: "transfer", ...t }) : close("transfer"));

  const rename = async (id: number, name: string) => {
    try {
      unwrap(await api.PATCH("/api/libraries/{id}", { params: { path: { id } }, body: { name } }));
    } catch (err) {
      fail("Library")(err);
    }
    await refresh();
  };
  const patchFolder = async (id: number, body: { pattern?: string; monitored?: boolean; library?: number; new_library?: string; subfolder?: { folder: string; pattern: string }; folder_patterns?: { folders: string[]; pattern: string }; exclude?: string; include?: string }) => {
    try {
      unwrap(await api.PATCH("/api/libraries/folders/{id}", { params: { path: { id } }, body }));
    } catch (err) {
      fail("Library folder")(err);
    }
    await refresh();
  };

  return (
    <Card withBorder data-testid="libraries-card">
      <Group justify="space-between" mb="xs">
        <Group gap={4}>
          <Title order={5}>Libraries</Title>
          <HelpLink topic="libraries" label="Help: libraries" />
        </Group>
        {editor && (
          <Group gap="xs">
            <Button size="xs" variant="light" leftSection={<IconFolderPlus size={14} />} onClick={() => setAdding(null)}>
              Add library
            </Button>
            <Button size="xs" variant="light" leftSection={<IconPlayerPlay size={14} />} disabled={!all.length} onClick={() => void start({ kind: "update_folders" })}>
              Update all
            </Button>
          </Group>
        )}
      </Group>
      <Table fz="sm" highlightOnHover>
        <Table.Tbody>
          {all.map((l) => (
            <Fragment key={l.id}>
              <Table.Tr data-testid="library-row">
                <Table.Td>
                  <Group gap={6}>
                    <Text size="sm" fw={600}>{l.name}</Text>
                    <Text size="xs" c="dimmed">
                      {l.models} record{l.models === 1 ? "" : "s"}
                      {l.folders.length > 1 ? ` · ${l.folders.length} folders` : ""}
                    </Text>
                  </Group>
                </Table.Td>
                {editor && (
                  <Table.Td w={330}>
                    <Group gap={4} wrap="nowrap" justify="flex-end">
                      <Button size="compact-xs" variant="light" leftSection={<IconFolderPlus size={12} />} onClick={() => setAdding(l)}>
                        Add folder
                      </Button>
                      <Menu position="bottom-end" withinPortal>
                        <Menu.Target>
                          <ActionIcon variant="subtle" color="gray" aria-label={`More for ${l.name}`}>
                            <IconDots size={16} />
                          </ActionIcon>
                        </Menu.Target>
                        <Menu.Dropdown>
                          <Menu.Item leftSection={<IconPencil size={14} />} onClick={() => setRenaming({ lib: l, name: l.name })}>
                            Rename…
                          </Menu.Item>
                          <Menu.Divider />
                          <Menu.Item color="red" leftSection={<IconTrash size={14} />} onClick={() => setRemoving({ lib: l })}>
                            Remove library…
                          </Menu.Item>
                        </Menu.Dropdown>
                      </Menu>
                    </Group>
                  </Table.Td>
                )}
              </Table.Tr>
              {l.folders.map((f) => (
                <Table.Tr key={f.id} data-testid="library-folder-row">
                  <Table.Td pl="xl">
                    <Group gap={6}>
                      <Text size="sm" style={{ wordBreak: "break-all" }}>{f.root || "(no folder)"}</Text>
                      {folderBadges(f).map(([color, label]) => (
                        <Badge key={label} size="xs" variant="light" color={color}>{label}</Badge>
                      ))}
                    </Group>
                    <Text size="xs" c="dimmed" data-testid="folder-status">{folderStatus(f)}</Text>
                    {patterns === f.id ? (
                      <Stack gap={4} mt={4}>
                        <Anchor component="button" size="xs" onClick={() => setPatterns(null)} style={{ alignSelf: "flex-start" }}>
                          Hide the patterns of its folders
                        </Anchor>
                        <FolderPatterns folder={f} editor={editor} />
                      </Stack>
                    ) : (
                    <>
                      <Group gap={6}>
                        {f.pattern && <Text size="xs" c="dimmed">Pattern: {f.pattern}</Text>}
                        {f.root && (
                          <Anchor component="button" size="xs" onClick={() => setPatterns(f.id)} data-testid="show-folder-patterns">
                            {editor ? "Patterns of its folders…" : "Patterns of its folders"}
                          </Anchor>
                        )}
                      </Group>
                      {/* Each pattern once, its folders below it. */}
                      {patternGroups(f.subfolder_patterns).map(({ pattern: p, folders }) =>
                        folders.length === 1 ? (
                          // Lined up with the groups' text, past their chevrons.
                          <div key={p} style={{ paddingLeft: 20 }}>
                            <StoredPattern folder={folders[0]} pattern={p} editor={editor} onSave={(pattern) => void patchFolder(f.id, { subfolder: { folder: folders[0], pattern } })} />
                          </div>
                        ) : (
                          <PatternGroup
                            folderId={f.id}
                            key={p}
                            pattern={p}
                            folders={folders}
                            editor={editor}
                            onSaveAll={(pattern) => void patchFolder(f.id, { folder_patterns: { folders, pattern } })}
                            onSave={(folder, pattern) => void patchFolder(f.id, { subfolder: { folder, pattern } })}
                          />
                        ),
                      )}
                    </>
                    )}
                    {f.excluded_folders.map((x) => (
                      <Group key={x} gap={4} data-testid="excluded-folder">
                        <Text size="xs" c="dimmed">Not crawled: {x}</Text>
                        {editor && (
                          <Tooltip label="Crawl this folder again (its archives come back with the next crawl)">
                            <ActionIcon size="xs" variant="subtle" color="gray" aria-label={`Include ${x}`} onClick={() => void patchFolder(f.id, { include: x })}>
                              <IconX size={12} />
                            </ActionIcon>
                          </Tooltip>
                        )}
                      </Group>
                    ))}
                  </Table.Td>
                  {editor && (
                    <Table.Td w={330} style={{ verticalAlign: "top" }}>
                      <Group gap={4} wrap="nowrap" justify="flex-end">
                        {f.reachable ? (
                          <Button size="compact-xs" variant="light" leftSection={<IconPlayerPlay size={12} />} onClick={() => onCrawl(f.root, f.pattern ?? "")}>
                            Crawl
                          </Button>
                        ) : (
                          <Button size="compact-xs" variant="light" color="red" leftSection={<IconArrowsMove size={12} />} onClick={() => setMoving(f)}>
                            Find it…
                          </Button>
                        )}
                        <Tooltip label={f.monitored ? "Checked for new or changed archives, and crawled by itself: click to stop" : "Check for new or changed archives and crawl by itself"}>
                          <Button
                            size="compact-xs"
                            variant={f.monitored ? "light" : "subtle"}
                            color={f.monitored ? "blue" : "gray"}
                            leftSection={f.monitored ? <IconEye size={12} /> : <IconEyeOff size={12} />}
                            aria-pressed={f.monitored}
                            onClick={() => void patchFolder(f.id, { monitored: !f.monitored })}
                          >
                            {f.monitored ? "Monitored" : "Monitor"}
                          </Button>
                        </Tooltip>
                        <Menu position="bottom-end" withinPortal>
                          <Menu.Target>
                            <ActionIcon variant="subtle" color="gray" aria-label={`More for ${f.root}`}>
                              <IconDots size={16} />
                            </ActionIcon>
                          </Menu.Target>
                          <Menu.Dropdown>
                            <Menu.Item leftSection={<IconFolderOff size={14} />} disabled={!f.reachable} onClick={() => setExcluding(f)}>
                              Exclude a folder inside it…
                            </Menu.Item>
                            <Menu.Item leftSection={<IconArrowsMove size={14} />} onClick={() => setMoving(f)}>
                              Move to another folder…
                            </Menu.Item>
                            <Menu.Item
                              leftSection={<IconArrowsExchange size={14} />}
                              onClick={() => setTransfer({ lib: l, folder: f, to: moveTargets(l, all)[0]?.value ?? NEW, name: "" })}
                            >
                              Move to another library…
                            </Menu.Item>
                            <Menu.Divider />
                            <Menu.Item color="red" leftSection={<IconTrash size={14} />} onClick={() => setRemoving({ lib: l, folder: f })}>
                              Remove from library…
                            </Menu.Item>
                          </Menu.Dropdown>
                        </Menu>
                      </Group>
                    </Table.Td>
                  )}
                </Table.Tr>
              ))}
            </Fragment>
          ))}
        </Table.Tbody>
      </Table>
      {libs.data?.length === 0 && (
        <Text size="sm" c="dimmed">No libraries yet{editor ? ": add a folder of archives to catalogue it." : "."}</Text>
      )}

      <FolderPicker
        opened={excluding !== null}
        start={excluding?.root}
        onClose={() => setExcluding(null)}
        onPick={(path) => {
          const f = excluding;
          setExcluding(null);
          if (!f) return;
          const rel = relativeTo(f.root, path);
          if (rel === null) {
            fail("Exclude a folder")(new Error(`Choose a folder inside ${f.root}`));
            return;
          }
          setExclusion({ folder: f, rel });
        }}
      />
      <FolderPicker
        opened={adding !== undefined}
        onClose={() => setAdding(undefined)}
        onPick={async (path) => {
          const into = adding;
          setAdding(undefined);
          try {
            const l = unwrap(await api.POST("/api/libraries", { body: into ? { path, library: into.id } : { path } }));
            await refresh();
            const f = folderAt(l, path);
            if (f) onCrawl(f.root, f.pattern ?? "");
          } catch (err) {
            fail(into ? `Add a folder to ${into.name}` : "Add library")(err);
          }
        }}
      />

      <Modal opened={exclusion != null} onClose={() => setExclusion(null)} title={`Exclude ${exclusion?.rel ?? ""}`} size="sm">
        {exclusion && (
          <Stack>
            <Text size="sm">
              Crawls of {exclusion.folder.root} will skip {exclusion.rel} and the folders inside it, and the records of their archives
              are removed now. The files stay; including the folder again brings them back with the next crawl.
            </Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setExclusion(null)}>Cancel</Button>
              <Button
                color="red"
                data-testid="confirm-exclude-folder"
                onClick={() => {
                  void patchFolder(exclusion.folder.id, { exclude: exclusion.rel });
                  setExclusion(null);
                }}
              >
                Exclude
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>

      <Modal opened={renaming != null} onClose={() => setRenaming(null)} title="Rename library" size="sm">
        {renaming && (
          <Stack>
            <TextInput label="Name" value={renaming.name} onChange={(e) => setRenaming({ ...renaming, name: e.currentTarget.value })} data-autofocus />
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setRenaming(null)}>Cancel</Button>
              <Button
                disabled={!renaming.name.trim()}
                onClick={() => {
                  void rename(renaming.lib.id, renaming.name.trim());
                  setRenaming(null);
                }}
              >
                Rename
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>

      <Modal
        opened={removing != null}
        onClose={() => setRemoving(null)}
        title={removing?.folder ? `Remove ${removing.folder.root} from ${removing.lib.name}` : `Remove ${removing?.lib.name ?? ""}`}
        size="sm"
      >
        {removing && (
          <Stack>
            <Text size="sm">{removing.folder ? folderRemovalText(removing.folder, removing.lib, all) : libraryRemovalText(removing.lib, all)}</Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setRemoving(null)}>Cancel</Button>
              <Button
                color="red"
                data-testid="confirm-remove-library"
                onClick={async () => {
                  const r = removing;
                  setRemoving(null);
                  try {
                    if (r.folder) unwrap(await api.POST("/api/libraries/folders/{id}/remove", { params: { path: { id: r.folder.id } } }));
                    else unwrap(await api.POST("/api/libraries/{id}/remove", { params: { path: { id: r.lib.id } } }));
                  } catch (err) {
                    fail("Remove")(err);
                  }
                  await refresh();
                }}
              >
                Remove
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>

      <Modal opened={transfer != null} onClose={() => setTransfer(null)} title={`Move ${transfer?.folder.root ?? ""} to another library`} size="md">
        {transfer && (
          <Stack>
            <Select
              label="Library"
              data={[...moveTargets(transfer.lib, all), { value: NEW, label: "A new library…" }]}
              value={transfer.to}
              onChange={(to) => setTransfer({ ...transfer, to })}
              allowDeselect={false}
              data-testid="move-to-library"
            />
            {transfer.to === NEW && (
              <TextInput label="Name of the new library" value={transfer.name} onChange={(e) => setTransfer({ ...transfer, name: e.currentTarget.value })} data-autofocus />
            )}
            <Text size="sm">{folderMoveText(transfer.lib)}</Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setTransfer(null)}>Cancel</Button>
              <Button
                disabled={!transfer.to || (transfer.to === NEW && !transfer.name.trim())}
                onClick={() => {
                  const t = transfer;
                  setTransfer(null);
                  void patchFolder(t.folder.id, t.to === NEW ? { new_library: t.name.trim() } : { library: Number(t.to) });
                }}
              >
                Move
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>

      {moving && <MoveFolder folder={moving} onClose={() => { setMoving(null); void queryClient.invalidateQueries({ queryKey: ["libraries"] }); }} />}
    </Card>
  );
}

/** Move a library folder to a new root: check every archive there first, then move. */
/** A pattern several folders use, their list folded away until its chevron opens it. */
function PatternGroup({ folderId, pattern, folders, editor, onSaveAll, onSave }: {
  folderId: number;
  pattern: string;
  folders: string[];
  editor: boolean;
  onSaveAll: (pattern: string) => void;
  onSave: (folder: string, pattern: string) => void;
}) {
  // Open or folded as it was left (remembered in this browser).
  const key = groupKey(folderId, pattern);
  const [open, setOpenState] = useState(() => loadOpenGroups().has(key));
  const setOpen = (o: boolean) => {
    setOpenState(o);
    saveOpenGroups(withGroup(loadOpenGroups(), key, o));
  };
  return (
    <div data-testid="pattern-group">
      <Group gap={2} wrap="nowrap">
        <ActionIcon size="xs" variant="subtle" color="gray" aria-label={open ? "Hide the folders" : "Show the folders"} aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? <IconChevronDown size={12} /> : <IconChevronRight size={12} />}
        </ActionIcon>
        <StoredPattern folder={`${folders.length} folders`} pattern={pattern} group={folders.length} editor={editor} onSave={onSaveAll} />
      </Group>
      {open && (
        <Stack gap={0} pl={36}>
          {folders.map((folder) => (
            <StoredPattern key={folder} folder={folder} pattern={pattern} bare editor={editor} onSave={(p) => onSave(folder, p)} />
          ))}
        </Stack>
      )}
    </div>
  );
}

function MoveFolder({ folder, onClose }: { folder: LibraryFolder; onClose: () => void }) {
  const [root, setRoot] = useState("");
  const [fixCase, setFixCase] = useState(true);
  const [picker, setPicker] = useState(false);
  const [checkJob, setCheckJob] = useState<number | null>(null);
  const job = useQuery({
    queryKey: ["relocation", checkJob],
    queryFn: async () => unwrap(await api.GET("/api/jobs/{id}", { params: { path: { id: checkJob! } } })),
    enabled: checkJob != null,
    refetchInterval: (q) => (q.state.data && !["queued", "running"].includes(q.state.data.job.state) ? false : 700),
  });
  const state = job.data?.job.state;
  const result = job.data?.result && job.data.result.type === "relocation" ? (job.data.result as Relocation) : null;
  const running = checkJob != null && (state === undefined || state === "queued" || state === "running");

  const submit = async (apply: boolean) => {
    try {
      const j = unwrap(await api.POST("/api/jobs", { body: { kind: "relocate_library", id: folder.id, root: root.trim(), apply, fix_case: fixCase } }));
      if (apply) {
        notifications.show({ message: `Moving ${folder.root}: follow the job on the right.` });
        onClose();
      } else {
        setCheckJob(j.id);
      }
    } catch (err) {
      fail("Move folder")(err);
    }
  };

  return (
    <Modal opened onClose={onClose} title={`Move ${folder.root || folder.name}`} size="lg">
      <Stack>
        <Text size="sm">
          After moving or re-mounting this folder (another disk, another machine), point it at its new place.
          Records, tags, edits and thumbnails stay; nothing is re-read.
        </Text>
        <Text size="xs" c="dimmed">Now: {folder.root || "(no folder)"}{folder.reachable ? "" : " — not found"}</Text>
        <Group align="flex-end" gap="xs">
          <TextInput label="New folder" value={root} onChange={(e) => { setRoot(e.currentTarget.value); setCheckJob(null); }} style={{ flex: 1 }} data-testid="new-root" />
          <Button variant="default" onClick={() => setPicker(true)}>Browse…</Button>
        </Group>
        <Checkbox label="Adopt the letter case found on disk (after moving from Windows to Linux)" checked={fixCase} onChange={(e) => setFixCase(e.currentTarget.checked)} />
        {job.data?.job.state === "failed" && <Alert color="red" p="xs">{job.data.job.message}</Alert>}
        {result && (
          <Alert color={result.missing ? "orange" : "green"} p="xs" data-testid="relocation-check">
            <Text size="sm">{relocationText(result)}.</Text>
            {result.missing_examples.length > 0 && (
              <Text size="xs" c="dimmed" mt={4}>Not found: {result.missing_examples.slice(0, 5).join(", ")}{result.missing > 5 ? ", …" : ""}</Text>
            )}
            {result.missing > 0 && <Text size="xs" mt={4}>Records not found stay, and are marked missing by the next crawl.</Text>}
          </Alert>
        )}
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          <Button variant="light" disabled={!root.trim() || running} loading={running} onClick={() => void submit(false)} data-testid="check-move">
            Check
          </Button>
          <Button disabled={!result || running} onClick={() => void submit(true)} data-testid="apply-move">
            Move
          </Button>
        </Group>
      </Stack>
      <FolderPicker opened={picker} onClose={() => setPicker(false)} onPick={(p) => { setPicker(false); setRoot(p); setCheckJob(null); }} />
    </Modal>
  );
}
