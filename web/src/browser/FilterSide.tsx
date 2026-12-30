// The Library page's left pane: the Filters and Folders tabs, beside the table or, on a
// small screen, in a drawer.
import { Button, Center, Checkbox, CloseButton, Group, Loader, SegmentedControl, Text } from "@mantine/core";
import { IconFilterOff } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import type { MouseEvent } from "react";

import { api, unwrap } from "../api/client";
import classes from "./BrowserPage.module.css";
import { activeSections, setGroup } from "./chips";
import { FilterPane, type OpenRequest } from "./FilterPane";
import { EMPTY, type FilterSpec, groupCount, isEmpty } from "./filters";
import { FoldersTree } from "./FolderTree";

/** The sections of the filter pane the server counts. */
const SHOW = ["library", "author", "tags", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale", "presupports", "path"];

/** The left pane's tabs. */
export type PaneTab = "filters" | "folders";

/** The values each filter section offers under `filter`, with their counts; the last ones stay while new ones load. */
export function useFilterTree(filter: FilterSpec) {
  return useQuery({
    queryKey: ["tree", filter],
    queryFn: async () => unwrap(await api.POST("/api/filter-tree", { body: { filter, show: SHOW, counts: true } })),
    placeholderData: (previous) => previous,
  });
}

/** `onFolderMenu`: a folder's right-click (editors). `onClose`: only in the drawer, which choosing a folder closes too. */
export function FilterSide({ tree, filter, onFilter, tab, onTab, folder, onFolder, openRequest, onFolderMenu, onClose }: {
  tree: ReturnType<typeof useFilterTree>;
  filter: FilterSpec;
  onFilter: (f: FilterSpec) => void;
  tab: PaneTab;
  onTab: (t: PaneTab) => void;
  /** The folder chosen in the Folders tab. */
  folder: string | null;
  onFolder: (f: string | null) => void;
  /** A chip's wish to open a section. */
  openRequest: OpenRequest | null;
  onFolderMenu?: (folder: string, e: MouseEvent) => void;
  onClose?: () => void;
}) {
  return (
    <>
      <Group justify="space-between" px="xs" py={6} className={classes.toolbar} wrap="nowrap">
        <SegmentedControl
          size="xs"
          value={tab}
          onChange={(v) => onTab(v as PaneTab)}
          data={[
            { value: "filters", label: "Filters" },
            { value: "folders", label: "Folders" },
          ]}
          data-testid="pane-tab"
        />
        <Group gap={4} wrap="nowrap">
          <Button
            size="compact-xs"
            variant="subtle"
            leftSection={<IconFilterOff size={14} />}
            disabled={isEmpty(filter)}
            onClick={() => onFilter(EMPTY)}
          >
            Clear
          </Button>
          {onClose && <CloseButton size="sm" onClick={onClose} aria-label="Close the filters" />}
        </Group>
      </Group>
      {tree.data && tab === "folders" ? (
        <>
          <Checkbox
            size="xs"
            px="xs"
            py={6}
            label={`Only archives to check (${groupCount(tree.data, "check") ?? 0})`}
            checked={filter.has_value?.includes("check") ?? false}
            onChange={(e) => onFilter(setGroup(filter, "check", e.currentTarget.checked ? "has" : undefined))}
            data-testid="folders-to-check"
          />
          <FoldersTree
            tree={tree.data}
            spec={filter}
            chosen={folder}
            onChoose={(f) => {
              onFolder(f);
              onClose?.();
            }}
            onFolderMenu={onFolderMenu}
          />
        </>
      ) : tree.data ? (
        <FilterPane
          tree={tree.data}
          spec={filter}
          onChange={onFilter}
          active={activeSections(filter)}
          openRequest={openRequest}
          onFolderMenu={onFolderMenu}
        />
      ) : (
        <Center p="md">{tree.isError ? <Text c="red">{tree.error.message}</Text> : <Loader size="sm" />}</Center>
      )}
    </>
  );
}
