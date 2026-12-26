// The archive browser: the folders holding catalogued archives as a tree
// (folderTree.ts), and the archives of the chosen one as thumbnails. Clicking
// a folder shows its archives and opens it; its chevron opens or closes it.
import { Box, Checkbox, getTreeExpandedState, Group, Modal, ScrollArea, Slider, Stack, Text, TextInput, Tree, useTree } from "@mantine/core";
import { IconChevronRight, IconFolder, IconPhoto } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useMemo, useState } from "react";

import { api, unwrap } from "../api/client";
import { CellGrid } from "../browser/CellGrid";
import { DetailPane } from "../browser/DetailPane";
import { CARD_MAX, CARD_MIN, loadCardWidth, saveCardWidth } from "../browser/grid";
import { rootsOf, useShortPath } from "../paths";
import { isLibraryNode, libraryTree, nodesTo } from "./folderTree";
import { count } from "../plural";

export function FoldersPage() {
  const folders = useQuery({ queryKey: ["folders"], queryFn: async () => unwrap(await api.GET("/api/folders")) });
  const [filter, setFilter] = useState("");
  const [folder, setFolder] = useState<string | null>(null);
  const short = useShortPath();
  const [subfolders, setSubfolders] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  // The thumbnails' size (the slider above them), remembered in this browser.
  const [cardWidth, setCardWidth] = useState(loadCardWidth);
  const shown = useMemo(
    () => (folders.data ?? []).filter((f) => f.toLowerCase().includes(filter.toLowerCase())),
    [folders.data, filter],
  );
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const tree = useMemo(() => libraryTree(shown, rootsOf(libraries.data ?? [])), [shown, libraries.data]);
  const controller = useTree();
  const loaded = folders.data != null;
  // The first level open (and the way to the chosen folder); everything while filtering.
  // Only when the filter changes or the list first loads: not on every refetch, which would close what was opened.
  const openTree = useEffectEvent(() => {
    const opened = filter ? "*" : [...tree.data.map((n) => n.value), ...(folder ? nodesTo(tree.data, folder) : [])];
    controller.setExpandedState(getTreeExpandedState(tree.data, opened));
  });
  useEffect(() => openTree(), [filter, loaded]);
  const cells = useQuery({
    queryKey: ["folder-cells", folder, subfolders],
    queryFn: async () => unwrap(await api.POST("/api/views/folder", { body: { folder: folder!, include_subfolders: subfolders } })),
    enabled: folder != null,
  });

  // Enter shows the focused folder's archives (Mantine's tree moves the focus).
  const onTreeKey = (e: React.KeyboardEvent) => {
    if (e.key !== "Enter") return;
    const value = (e.target as HTMLElement).closest("[role=treeitem]")?.getAttribute("data-value");
    if (value == null) return;
    e.preventDefault();
    if (!isLibraryNode(value)) setFolder(value);
  };

  return (
    <Group align="stretch" gap={0} wrap="nowrap" style={{ height: "100%" }}>
      <Stack w={320} gap="xs" p="sm" style={{ borderRight: "1px solid var(--mantine-color-default-border)", flex: "none" }}>
        <TextInput size="xs" placeholder="Filter folders" value={filter} onChange={(e) => setFilter(e.currentTarget.value)} />
        <Checkbox size="xs" label="Include subfolders" checked={subfolders} onChange={(e) => setSubfolders(e.currentTarget.checked)} />
        <ScrollArea style={{ flex: 1 }}>
          <div onKeyDownCapture={onTreeKey}>
            <Tree
              data={tree.data}
              tree={controller}
              levelOffset={14}
              renderNode={({ node, expanded, hasChildren, elementProps }) => (
                <Group
                  gap={4}
                  wrap="nowrap"
                  {...elementProps}
                  onClick={() => {
                    if (!isLibraryNode(node.value)) setFolder(node.value);
                    controller.expand(node.value);
                  }}
                  style={{
                    ...elementProps.style,
                    minHeight: 26,
                    borderRadius: 4,
                    background: node.value === folder ? "var(--mantine-primary-color-light)" : undefined,
                  }}
                  data-testid="folder"
                >
                  {hasChildren ? (
                    <IconChevronRight
                      size={14}
                      style={{ flexShrink: 0, cursor: "pointer", transform: expanded ? "rotate(90deg)" : undefined }}
                      onClick={(e) => {
                        e.stopPropagation();
                        controller.toggleExpanded(node.value);
                      }}
                    />
                  ) : (
                    <span style={{ width: 14, flexShrink: 0 }} />
                  )}
                  <IconFolder size={14} style={{ flexShrink: 0 }} />
                  <Text size="xs" truncate style={{ flex: 1 }} c={tree.archives.has(node.value) ? undefined : "dimmed"} title={isLibraryNode(node.value) ? undefined : node.value}>
                    {node.label}
                  </Text>
                </Group>
              )}
            />
          </div>
        </ScrollArea>
      </Stack>
      <Box style={{ flex: 1, minWidth: 0 }}>
        {folder == null ? (
          <Text c="dimmed" p="md">Choose a folder.</Text>
        ) : (
          <Stack gap={0} style={{ height: "100%" }}>
            <Group px="sm" pt="xs" gap="sm" wrap="nowrap">
              <Text size="xs" c="dimmed" truncate style={{ flex: 1 }} title={folder}>{short(folder)} · {cells.data ? count(cells.data.length, "archive") : "…"}</Text>
              <IconPhoto size={12} color="var(--mantine-color-dimmed)" style={{ flexShrink: 0 }} />
              <Slider size="xs" w={140} min={CARD_MIN} max={CARD_MAX} step={20} value={cardWidth} label={(v) => `${v} px`}
                onChange={setCardWidth} onChangeEnd={saveCardWidth} aria-label="Thumbnail size" data-testid="thumb-size" />
              <IconPhoto size={18} color="var(--mantine-color-dimmed)" style={{ flexShrink: 0 }} />
            </Group>
            {cells.data?.length === 0 && !subfolders && !tree.archives.has(folder) && (
              <Text size="sm" c="dimmed" px="sm" pt="xs">No archives are directly in this folder: tick Include subfolders to see those below it.</Text>
            )}
            <Box style={{ flex: 1, minHeight: 0 }}>
              <CellGrid count={cells.data?.length ?? 0} cell={(i) => cells.data?.[i]} cardWidth={cardWidth} selected={open} onOpen={(id) => setOpen(id)} />
            </Box>
          </Stack>
        )}
      </Box>
      <Modal opened={open != null} onClose={() => setOpen(null)} size="md" title="Model">
        <Box h="70vh">
          <DetailPane id={open} onEdit={() => {}} />
        </Box>
      </Modal>
    </Group>
  );
}
