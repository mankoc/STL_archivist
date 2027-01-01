// The Library page: filter pane, table or images, and detail pane. It holds the state they
// share; the overlays, the keys and what the actions do have files of their own.
import { Badge, Box, Button, Center, CloseButton, Drawer, Group, Modal, Text, Tooltip } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { IconFilter, IconLayoutSidebarRight } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";

import { usePrefs, useWriteSetting } from "../settings/useUserSetting";
import { canManage, hasRole, useUser } from "../auth/user";
import { currentHash, pageFromHash } from "../shell/route";
import { SMALL_SCREEN } from "../shell/screen";
import { DetailPane } from "./DetailPane";
import { type OpenRequest } from "./FilterPane";
import { FolderBar } from "./FolderBar";
import { inFolder } from "./folders";
import { FilterChips } from "./FilterChips";
import { activeSections, chipsOf } from "./chips";
import { markChecked } from "./marks";
import { SelectionSummary } from "./SelectionSummary";
import { GridView } from "./GridView";
import { usePaneWidths } from "./usePaneWidths";
import { ColumnsMenu } from "./ColumnsMenu";
import { useLibraryAddress } from "./useLibraryAddress";
import { EMPTY, type FilterSpec, isEmpty } from "./filters";
import { EmptyState } from "./EmptyState";
import { emptyKind } from "./empty";
import { choiceFrom, COLUMN_ORDER_KEY, moveColumn } from "./columns";
import { ViewsMenu } from "./ViewsMenu";
import { COLUMNS, ModelTable, type Sort, useModelIds } from "./ModelTable";
import { loadOptions, saveOptions, type SearchOptions } from "./search";
import { SearchBox } from "./SearchBox";
import { NONE, click, contextClick, coverage, prune, pruneTo, selectAll, type Selection } from "./selection";
import { HIGHLIGHT_WARNINGS } from "./warnings";
import { RELATIVE_PATHS } from "./cells";
import classes from "./BrowserPage.module.css";
import { count } from "../plural";
import { BrowserOverlays } from "./BrowserOverlays";
import { FilterSide, type PaneTab, useFilterTree } from "./FilterSide";
import { PaneSplitter } from "./PaneSplitter";
import { type ListView, ToolbarActions } from "./ToolbarActions";
import { useBrowserKeys } from "./useBrowserKeys";
import { queueJob, useModelActions } from "./useModelActions";
import { useOverlays } from "./useOverlays";
import { decodeLibrary, EMPTY_STATE, type LibraryState } from "./urlState";
import { LIBRARIES_QUERY } from "../jobs/queries";

/** `sel` with `model` open: unchanged when it already is, else that model alone (none: nothing). */
function opened(sel: Selection, model: number | null): Selection {
  if (model == null) return sel.current == null ? sel : NONE;
  return sel.current === model ? sel : { ids: new Set([model]), anchor: model, current: model };
}

/** The order while the ids load (one array, so that effects and memos keep still). */
const NO_IDS: number[] = [];

/** The folded details pane's width. */
const RAIL_WIDTH = 32;

/** `active`: shown. The page stays mounted while another one shows (Shell). */
export function BrowserPage({ active = true }: { active?: boolean }) {
  // The search, filters, sort and open model start from the address (urlState.ts).
  const [initial] = useState<LibraryState>(() => {
    const hash = currentHash(location.hash);
    return pageFromHash(hash) === "library" ? decodeLibrary(hash) : EMPTY_STATE;
  });
  const [filter, setFilter] = useState<FilterSpec>(initial.filter);
  // The search text once typing pauses (the box keeps what is being typed).
  const [search, setSearch] = useState(initial.search);
  // Bumped to give the search box new text (it keeps its own): `searchText`.
  const [searchBox, setSearchBox] = useState(0);
  const [searchText, setSearchText] = useState(initial.search);
  const setSearchBoxText = (text: string) => {
    setSearchText(text);
    setSearchBox((k) => k + 1);
  };
  const searchRef = useRef<HTMLInputElement>(null);
  // A filter chip asks the filter pane to open its section.
  const [openRequest, setOpenRequest] = useState<OpenRequest | null>(null);
  // What floats over the page: one dialog, drawer or menu at a time (overlays.ts).
  const overlays = useOverlays(active);
  const { open, edit } = overlays;
  const actions = useModelActions(overlays);
  // Raised by the V key: the details pane opens the model viewer.
  const [viewRequest, setViewRequest] = useState(0);
  // With several models selected, the details of the last clicked one instead of the summary.
  const [showCurrent, setShowCurrent] = useState(false);
  const [savedOptions, setSavedOptions] = useState<SearchOptions>(loadOptions);
  // The options a link asked for, until the user chooses others.
  const [linkOptions, setLinkOptions] = useState(initial.options);
  const searchOptions = linkOptions ?? savedOptions;
  const setSearchOptions = (o: SearchOptions) => {
    setLinkOptions(null);
    setSavedOptions(o);
    saveOptions(o);
  };
  const [sort, setSort] = useState<Sort | null>(initial.sort);
  // The side pane's tab; in the Folders tab, the folder whose archives show (directly in it, or with its subfolders).
  const [tab, setTab] = useState<PaneTab>(initial.tab);
  const [folder, setFolder] = useState<string | null>(initial.folder);
  const [subfolders, setSubfolders] = useState(initial.subfolders);
  const [selection, setSelection] = useState<Selection>(() => opened(NONE, initial.model));
  // The address follows the state, and sets it when it changes (useLibraryAddress.ts).
  useLibraryAddress(active, { filter, search, options: linkOptions, sort, model: selection.current, tab, folder, subfolders }, (st) => {
    setFilter(st.filter);
    setSearch(st.search);
    setSearchBoxText(st.search);
    setLinkOptions(st.options);
    setSort(st.sort);
    setTab(st.tab);
    setFolder(st.folder);
    setSubfolders(st.subfolders);
    setSelection((sel) => opened(sel, st.model));
  });
  const [view, setView] = useState<ListView>("table");
  // The side panes' widths, dragged by their inner edges.
  const layoutRef = useRef<HTMLDivElement>(null);
  const widths = usePaneWidths(layoutRef);
  // A small screen: the filter pane slides out (its button in the toolbar), and the details open full-screen
  // when a model is clicked, until closed.
  const small = useMediaQuery(SMALL_SCREEN) ?? false;
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [detailsClosed, setDetailsClosed] = useState<number | null>(null);
  // The table's columns and paths: per-user settings (ColumnsMenu changes them).
  const prefs = usePrefs();
  const choice = choiceFrom(prefs);
  // The column order, by dragging a header.
  const writeSetting = useWriteSetting();
  const moveCol = (from: string, to: string) => void writeSetting(COLUMN_ORDER_KEY, moveColumn(COLUMNS, choice.order, from, to));
  const relativePaths = prefs?.[RELATIVE_PATHS] === true;
  // Text selected on the other page (Ctrl+A there) would cover this one too.
  useEffect(() => {
    if (active) window.getSelection()?.removeAllRanges();
  }, [active]);
  const user = useUser();
  const editor = hasRole(user, "editor");
  const manage = canManage(user);
  const queryClient = useQueryClient();
  // The Folders tab narrows the list to its folder; the filter pane's tree and chips keep the filters alone.
  const listed = tab === "folders" ? inFolder(filter, folder, subfolders) : filter;
  const query = { filter: listed, search, searchFields: searchOptions.fields, fuzzy: searchOptions.fuzzy, sort };
  const ids = useModelIds(query);
  const libraries = useQuery(LIBRARIES_QUERY);
  const order = ids.data ?? NO_IDS;
  // Only against a real list: while loading, or after an error (no placeholder then), nothing is pruned.
  // The same query giving a new list means an edit took models out of it: the next model opens
  // in place of the one that left (pruneTo); other filters just drop it.
  const queryKey = JSON.stringify(query);
  const lastList = useRef<{ key: string; order: number[] } | null>(null);
  useEffect(() => {
    if (!ids.data || ids.isPlaceholderData) return;
    const before = lastList.current;
    const now = ids.data;
    setSelection((s) => (before != null && before.key === queryKey ? pruneTo(s, now, before.order) : prune(s, now)));
    lastList.current = { key: queryKey, order: now };
  }, [ids.data, ids.isPlaceholderData, queryKey]);
  // The selected models in table order, worked out again only when either changes
  // (the table can hold every model of the library).
  const selected = useMemo(() => order.filter((i) => selection.ids.has(i)), [order, selection.ids]);
  const covered = coverage(selection, order);
  const selectEvery = (all: boolean) => setSelection((s) => (all ? selectAll(s, order) : NONE));
  useEffect(() => setShowCurrent(false), [selection.ids.size]);
  // Nothing selected: the details pane folds to a strip.
  const folded = selection.ids.size === 0 && selection.current == null;
  const some = selected.length > 0;
  // The keys also read the library settings ahead for the action menus, whose items depend
  // on them: none may appear under the pointer.
  useBrowserKeys({
    active,
    editor,
    order,
    selection,
    selected,
    setSelection,
    overlays,
    searchRef,
    onView: () => {
      setShowCurrent(true);
      setViewRequest((n) => n + 1);
    },
  });
  // The right-click menu of a row or image: editors act on the selection it
  // makes, viewers on the clicked model (its archive).
  const openMenu = (id: number, e: React.MouseEvent) => {
    const r = contextClick(selection, order, id);
    setSelection(r.selection);
    open({ kind: "menu", x: e.clientX, y: e.clientY, ids: editor ? r.ids : [id] });
  };

  const tree = useFilterTree(filter);
  const filterBody = (
    <FilterSide
      tree={tree}
      filter={filter}
      onFilter={setFilter}
      tab={tab}
      onTab={setTab}
      folder={folder}
      onFolder={setFolder}
      openRequest={openRequest}
      onFolderMenu={manage ? (f, e) => open({ kind: "folderMenu", at: { x: e.clientX, y: e.clientY, folder: f } }) : undefined}
      onClose={small ? () => setFiltersOpen(false) : undefined}
    />
  );
  const detailBody =
    selection.ids.size > 1 && !showCurrent ? (
      <SelectionSummary ids={selected} editor={editor} actions={actions} onShowCurrent={selection.current != null ? () => setShowCurrent(true) : undefined} />
    ) : (
      <DetailPane id={selection.current} onEdit={edit} viewRequest={viewRequest} />
    );
  const detailsOpen = small && selection.current != null && detailsClosed !== selection.current;

  return (
    <div className={classes.layout} ref={layoutRef} data-small={small || undefined} style={{ "--detail-width": `${folded ? RAIL_WIDTH : widths.detailWidth}px`, "--filter-width": `${widths.filterWidth}px` } as CSSProperties}>
      {!small && (
        <Box className={classes.filters}>
          <PaneSplitter pane="filter" widths={widths} />
          {filterBody}
        </Box>
      )}
      <Box className={classes.table}>
        <Group px="xs" py={6} className={classes.toolbar}>
          {small && (
            <Button size="compact-sm" variant="default" leftSection={<IconFilter size={14} />} onClick={() => setFiltersOpen(true)} data-testid="open-filters"
              rightSection={activeSections(filter).size > 0 ? <Badge size="xs" circle>{activeSections(filter).size}</Badge> : undefined}>
              Filters
            </Button>
          )}
          <ViewsMenu state={{ filter, search, options: linkOptions, sort, model: null, tab, folder, subfolders }} columns={choice}
            query={{ filter: listed, search, search_fields: searchOptions.fields, fuzzy: searchOptions.fuzzy, sort: null }} total={ids.isPlaceholderData ? undefined : ids.data?.length} />
          <SearchBox key={searchBox} initial={searchText} inputRef={searchRef} options={searchOptions} onOptions={setSearchOptions} onSearch={setSearch} />
          <Group gap={4} wrap="nowrap">
            <Text size="xs" c="dimmed">
              {ids.data ? count(ids.data.length, "model") : ""}
              {selection.ids.size > 0 ? ` · ${selection.ids.size.toLocaleString()} selected` : ""}
            </Text>
            {selection.ids.size > 0 && (
              <CloseButton size="xs" onClick={() => setSelection(NONE)} aria-label="Clear the selection" title="Clear the selection" data-testid="clear-selection" />
            )}
          </Group>
          <ToolbarActions
            selected={selection.ids.size > 0 ? selected : null}
            editor={editor}
            actions={actions}
            view={view}
            onView={setView}
            onExport={() => open({ kind: "export", ids: some ? selected : null })}
            onShortcuts={() => open({ kind: "shortcuts" })}
          />
        </Group>
        <FilterChips
          chips={chipsOf(filter, tree.data, search)}
          onRemove={(c) => (c.key === "search" ? setSearchBoxText("") : setFilter(c.remove(filter)))}
          onOpen={(c) => {
            if (!c.section) return searchRef.current?.focus();
            if (small) setFiltersOpen(true);
            setTab("filters");
            setOpenRequest({ section: c.section, n: Date.now() });
          }}
          onClearAll={() => {
            setFilter(EMPTY);
            setSearchBoxText("");
          }}
        />
        {tab === "folders" && (
          <FolderBar
            folder={folder}
            archives={folder != null ? ids.data?.length : undefined}
            selected={selected.length}
            subfolders={subfolders}
            editor={editor}
            manage={manage}
            onSubfolders={setSubfolders}
            onSelectAll={() => selectEvery(true)}
            onSetPattern={() => folder != null && open({ kind: "setPattern", folder })}
            onRescan={() => void queueJob({ kind: "rescan", ids: some ? selected : order }, "Rescan")}
            onMassEdit={() => {
              if (!some) selectEvery(true);
              open({ kind: "massEdit" });
            }}
            onChecked={() => void markChecked(queryClient, some ? selected : order)}
          />
        )}
        <Box className={classes.tableBody}>
          {ids.data?.length === 0 && !(tab === "folders" && folder != null) ? (
            <EmptyState
              kind={emptyKind(libraries.data?.length, !isEmpty(filter) || search.trim() !== "", user.limited)}
              editor={editor}
              onClear={() => {
                setFilter(EMPTY);
                setSearchBoxText("");
              }}
            />
          ) : view === "grid" ? (
            <GridView ids={order} selected={selection.current} marked={selection.ids} sort={sort} onSort={setSort} onOpen={(id, mods) => {
                setDetailsClosed(null);
                setSelection((s) => click(s, order, id, mods));
              }}
              onContextMenu={openMenu} />
          ) : (
            <ModelTable
              query={query}
              onSort={setSort}
              selection={selection}
              onRowClick={(id, mods) => {
                setDetailsClosed(null);
                setSelection((s) => click(s, order, id, mods));
              }}
              onRowContextMenu={openMenu}
              editable={editor}
              choice={choice}
              highlightWarnings={prefs?.[HIGHLIGHT_WARNINGS] === true}
              onMoveColumn={moveCol}
              checkboxes={{ coverage: covered, onAll: selectEvery }}
              relativePaths={relativePaths}
              corner={<ColumnsMenu choice={choice} relativePaths={relativePaths} />}
            />
          )}
        </Box>
      </Box>
      {!small && (
        <Box className={classes.detail}>
          {folded ? (
            <Tooltip label="Select a model to see its details" position="left">
              <Center className={classes.rail} data-testid="detail-rail">
                <IconLayoutSidebarRight size={16} />
              </Center>
            </Tooltip>
          ) : (
            <>
              <PaneSplitter pane="detail" widths={widths} />
              {detailBody}
            </>
          )}
        </Box>
      )}
      {small && (
        <>
          <Drawer opened={filtersOpen} onClose={() => setFiltersOpen(false)} position="left" size="85%" withCloseButton={false} padding={0}
            styles={{ body: { height: "100%", display: "flex", flexDirection: "column" } }} data-testid="filter-drawer">
            {filterBody}
          </Drawer>
          <Modal opened={detailsOpen} onClose={() => setDetailsClosed(selection.current)} fullScreen title="Details"
            styles={{ body: { padding: 0, height: "calc(100% - 60px)", display: "flex", flexDirection: "column" } }} data-testid="detail-modal">
            {detailBody}
          </Modal>
        </>
      )}
      <BrowserOverlays
        overlays={overlays}
        active={active}
        editor={editor}
        actions={actions}
        selection={selection}
        selected={selected}
        onRemoved={() => setSelection(NONE)}
        total={order.length}
        query={query}
        columns={choice}
      />
    </div>
  );
}
