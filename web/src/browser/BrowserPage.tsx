// The browser: filter pane, table and detail pane (the desktop's main window).
import { ActionIcon, Badge, Box, Button, Center, Checkbox, CloseButton, Drawer, Group, Loader, Menu, Modal, SegmentedControl, Text, Tooltip, VisuallyHidden } from "@mantine/core";
import { useHotkeys, useMediaQuery } from "@mantine/hooks";
import { notifications } from "@mantine/notifications";
import { IconChevronDown, IconEdit, IconFilter, IconFilterOff, IconKeyboard, IconLayoutSidebarRight, IconPhoto, IconTable } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type CSSProperties, type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { api, unwrap } from "../api/client";
import { hasRole, useUser } from "../auth/user";
import { currentHash, pageFromHash } from "../shell/route";
import { SMALL_SCREEN } from "../shell/screen";
import type { JobRequest } from "../jobs/jobs";
import { DetailPane } from "./DetailPane";
import { EditorDrawer } from "./EditorDrawer";
import { FilterPane, FoldersTree, type OpenRequest } from "./FilterPane";
import { FolderBar } from "./FolderBar";
import { inFolder } from "./folders";
import { FilterChips } from "./FilterChips";
import { activeSections, chipsOf, setGroup } from "./chips";
import { markChecked, setPrintMarks } from "./marks";
import { localDay } from "./printing";
import { SelectionSummary } from "./SelectionSummary";
import { ShortcutsModal } from "./ShortcutsModal";
import { SHORTCUTS, type ShortcutId, step } from "./shortcuts";
import { GridView } from "./GridView";
import { usePaneWidths } from "./usePaneWidths";
import { ColumnsMenu } from "./ColumnsMenu";
import { ConfirmModal } from "./ConfirmModal";
import { FolderMenu, type FolderMenuAt, FolderPatternModal } from "./FolderMenu";
import { SETTINGS_QUERY } from "../settings/librarySettings";
import { RenameModal } from "./RenameModal";
import { SortModal } from "./SortModal";
import { AiCheckDrawer } from "./AiCheckDrawer";
import { AiTaggerDrawer } from "./AiTaggerDrawer";
import { MassEditDrawer } from "./MassEditDrawer";
import { EMPTY, type FilterSpec, groupCount, isEmpty } from "./filters";
import { EmptyState } from "./EmptyState";
import { emptyKind } from "./empty";
import { choiceFrom, COLUMN_ORDER_KEY, moveColumn } from "./columns";
import { COLUMNS, ModelTable, type Sort, useModelIds } from "./ModelTable";
import { loadOptions, saveOptions, type SearchOptions } from "./search";
import { SearchBox } from "./SearchBox";
import { NONE, click, contextClick, coverage, prune, pruneTo, selectAll, type Selection } from "./selection";
import { HIGHLIGHT_WARNINGS } from "./warnings";
import { RELATIVE_PATHS } from "./cells";
import { type ModelActionHandlers, ModelActionItems } from "./ModelActions";
import classes from "./BrowserPage.module.css";
import { count } from "../plural";
import { decodeLibrary, EMPTY_STATE, encodeLibrary, type LibraryState, pushes, rememberLibraryHash } from "./urlState";

/** `sel` with `model` open: unchanged when it already is, else that model alone (none: nothing). */
function opened(sel: Selection, model: number | null): Selection {
  if (model == null) return sel.current == null ? sel : NONE;
  return sel.current === model ? sel : { ids: new Set([model]), anchor: model, current: model };
}

/** The order while the ids load (one array, so that effects and memos keep still). */
const NO_IDS: number[] = [];

/** The folded details pane's width. */
const RAIL_WIDTH = 32;

const SHOW = ["library", "author", "tags", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale", "presupports", "path"];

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
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  // Raised by the V key: the details pane opens the model viewer.
  const [viewRequest, setViewRequest] = useState(0);
  // With several models selected, the details of the last clicked one instead of the summary.
  const [showCurrent, setShowCurrent] = useState(false);
  const [searchOptions, setSearchOptionsState] = useState<SearchOptions>(loadOptions);
  const setSearchOptions = (o: SearchOptions) => {
    setSearchOptionsState(o);
    saveOptions(o);
  };
  const [sort, setSort] = useState<Sort | null>(initial.sort);
  // The side pane's tab; in the Folders tab, the folder whose archives show (directly in it, or with its subfolders).
  const [tab, setTab] = useState<"filters" | "folders">(initial.tab);
  const [folder, setFolder] = useState<string | null>(initial.folder);
  const [subfolders, setSubfolders] = useState(initial.subfolders);
  // *Set pattern…* from the Folders tab's bar.
  const [patternFor, setPatternFor] = useState<string | null>(null);
  const [selection, setSelection] = useState<Selection>(() => opened(NONE, initial.model));
  // The address follows the state: replaced while typing or filtering, a new entry when a model
  // opens (Back closes it). Another address for the Library (Back, a link, another page's
  // link into it) sets the state.
  const address = encodeLibrary({ filter, search, sort, model: selection.current, tab, folder, subfolders });
  const written = useRef<string | null>(null);
  useEffect(() => {
    if (!active) return;
    rememberLibraryHash(address);
    const now = currentHash(location.hash);
    if (now !== address && pageFromHash(now) === "library") {
      const before = written.current != null ? decodeLibrary(written.current) : null;
      if (pushes(before, decodeLibrary(address))) history.pushState(null, "", address);
      else history.replaceState(null, "", address);
    }
    written.current = address;
  }, [active, address]);
  useEffect(() => {
    const follow = () => {
      const hash = currentHash(location.hash);
      if (pageFromHash(hash) !== "library" || hash === written.current) return;
      const s = decodeLibrary(hash);
      written.current = encodeLibrary(s);
      setFilter(s.filter);
      setSearch(s.search);
      setSearchText(s.search);
      setSearchBox((k) => k + 1);
      setSort(s.sort);
      setTab(s.tab);
      setFolder(s.folder);
      setSubfolders(s.subfolders);
      setSelection((sel) => opened(sel, s.model));
    };
    window.addEventListener("hashchange", follow);
    window.addEventListener("popstate", follow);
    return () => {
      window.removeEventListener("hashchange", follow);
      window.removeEventListener("popstate", follow);
    };
  }, []);
  const [editing, setEditing] = useState<number | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [massEdit, setMassEdit] = useState(false);
  // *Set pattern* → *Save and apply…*: Mass edit on the archives that use the new pattern.
  const [applying, setApplying] = useState<{ ids: number[]; pattern: string } | null>(null);
  const [aiTagger, setAiTagger] = useState(false);
  // The models the AI check is about: the selection, or the right-clicked ones.
  const [aiCheck, setAiCheck] = useState<number[] | null>(null);
  const [view, setView] = useState<"table" | "grid">("table");
  // The side panes' widths, dragged by their inner edges.
  const layoutRef = useRef<HTMLDivElement>(null);
  const { detailWidth, filterWidth, dragging, startDrag, reset } = usePaneWidths(layoutRef);
  // A small screen: the filter pane slides out (its button in the toolbar), and the details open full-screen
  // when a model is clicked, until closed.
  const small = useMediaQuery(SMALL_SCREEN) ?? false;
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [detailsClosed, setDetailsClosed] = useState<number | null>(null);
  // The table's columns and paths: per-user settings (ColumnsMenu changes them).
  const prefs = useQuery({ queryKey: ["me-settings"], queryFn: async () => unwrap(await api.GET("/api/me/settings")) as Record<string, unknown> });
  const choice = choiceFrom(prefs.data);
  // Read ahead for the action menus, whose items depend on it: none may appear under the pointer.
  const settings = useQuery(SETTINGS_QUERY);
  // The column order, by dragging a header.
  const moveCol = async (from: string, to: string) => {
    const order = moveColumn(COLUMNS, choice.order, from, to);
    queryClient.setQueryData<Record<string, unknown>>(["me-settings"], (old) => ({ ...old, [COLUMN_ORDER_KEY]: order }));
    await api.PUT("/api/me/settings/{key}", { params: { path: { key: COLUMN_ORDER_KEY } }, body: order as never });
  };
  const relativePaths = prefs.data?.[RELATIVE_PATHS] === true;
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [sorting, setSorting] = useState(false);
  const [renaming, setRenaming] = useState(false);
  // The right-click menu: where, and the models it acts on.
  const [menu, setMenu] = useState<{ x: number; y: number; ids: number[] } | null>(null);
  // The Path section's right-click menu: where, and the folder.
  const [folderMenu, setFolderMenu] = useState<FolderMenuAt | null>(null);
  // Leaving the page closes what floats over it (drawers, dialogs, menus): they are
  // portals, so hiding the page would leave them over the next one.
  useEffect(() => {
    if (active) {
      // Text selected on the other page (Ctrl+A there) would cover this one too.
      window.getSelection()?.removeAllRanges();
      return;
    }
    setEditing(null);
    setMassEdit(false);
    setApplying(null);
    setPatternFor(null);
    setAiTagger(false);
    setConfirmRemove(false);
    setConfirmDelete(false);
    setSorting(false);
    setRenaming(false);
    setMenu(null);
    setFolderMenu(null);
    setShortcutsOpen(false);
  }, [active]);
  const queueJob = async (body: JobRequest, what: string) => {
    try {
      unwrap(await api.POST("/api/jobs", { body }));
      notifications.show({ message: `${what} queued: follow it on the Jobs page` });
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
  };
  const user = useUser();
  const editor = hasRole(user, "editor");
  const queryClient = useQueryClient();
  // The Folders tab narrows the list to its folder; the filter pane's tree and chips keep the filters alone.
  const listed = tab === "folders" ? inFolder(filter, folder, subfolders) : filter;
  const query = { filter: listed, search, searchFields: searchOptions.fields, fuzzy: searchOptions.fuzzy, sort };
  const ids = useModelIds(query);
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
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
  // The keys (`shortcuts.ts`): only while the page shows and nothing floats over it.
  const moves = settings.data?.file_sorting_enabled === true;
  const deletes = settings.data?.allow_file_delete === true;
  const some = selected.length > 0;
  const move = (by: 1 | -1, shift: boolean) => {
    const next = step(order, selection.current, by);
    if (next != null) setSelection((s) => click(s, order, next, { ctrl: false, shift }));
  };
  const keys: Record<ShortcutId, () => void> = {
    up: () => move(-1, false),
    down: () => move(1, false),
    extendUp: () => move(-1, true),
    extendDown: () => move(1, true),
    toggle: () => {
      const id = selection.current ?? step(order, null, 1);
      if (id != null) setSelection((s) => click(s, order, id, { ctrl: true, shift: false }));
    },
    selectAll: () => selectEvery(true),
    clear: () => setSelection(NONE),
    search: () => searchRef.current?.focus(),
    searchAlt: () => searchRef.current?.focus(),
    edit: () => editor && selection.current != null && setEditing(selection.current),
    massEdit: () => editor && some && setMassEdit(true),
    view: () => {
      if (selection.current == null) return;
      setShowCurrent(true);
      setViewRequest((n) => n + 1);
    },
    rename: () => editor && moves && some && setRenaming(true),
    sort: () => editor && moves && some && setSorting(true),
    rescan: () => editor && some && void queueJob({ kind: "rescan", ids: selected }, "Rescan"),
    aiTagger: () => editor && some && setAiTagger(true),
    aiCheck: () => editor && some && setAiCheck(selected),
    remove: () => editor && some && setConfirmRemove(true),
    deleteFiles: () => editor && deletes && some && setConfirmDelete(true),
    printQueue: () => editor && some && void setPrintMarks(queryClient, selected, { queue: "toggle" }),
    printed: () => editor && some && void setPrintMarks(queryClient, selected, { printed_on: localDay() }),
    rate1: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 1 }),
    rate2: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 2 }),
    rate3: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 3 }),
    rate4: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 4 }),
    rate5: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 5 }),
    rate0: () => editor && some && void setPrintMarks(queryClient, selected, { rating: 0 }),
    help: () => setShortcutsOpen(true),
  };
  const overlay = editing != null || massEdit || applying != null || aiTagger || aiCheck != null || confirmRemove || confirmDelete || sorting || renaming
    || menu != null || folderMenu != null || shortcutsOpen;
  // A key that closed a dialog or menu (Esc) still reaches the page after it closed: not for the page.
  const fromPage = (fn: () => void) => (e: KeyboardEvent) => {
    if (e.target instanceof Element && e.target.closest("[role=dialog], [role=menu], [role=listbox]")) return;
    fn();
  };
  useHotkeys(active && !overlay ? SHORTCUTS.map((s) => [s.hotkey, fromPage(keys[s.id])]) : []);
  // The right-click menu of a row or image: editors act on the selection it
  // makes, viewers on the clicked model (its archive).
  const openMenu = (id: number, e: React.MouseEvent) => {
    const r = contextClick(selection, order, id);
    setSelection(r.selection);
    setMenu({ x: e.clientX, y: e.clientY, ids: editor ? r.ids : [id] });
  };

  const clearWarnings = async (ids: number[]) => {
    try {
      const r = unwrap(await api.POST("/api/models/clear-warnings", { body: { ids } }));
      notifications.show({ message: `Cleared the warnings of ${count(r.models, "model")}.` });
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
  };

  const remove = async () => {
    setConfirmRemove(false);
    try {
      const r = unwrap(await api.POST("/api/models/delete", { body: { ids: [...selection.ids] } }));
      notifications.show({ message: `Removed ${count(r.models, "model")} from the library.` });
      setSelection(NONE);
      for (const key of ["ids", "rows", "tree"]) await queryClient.invalidateQueries({ queryKey: [key] });
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
  };

  // The toolbar's Actions menu and the right-click menu (ModelActions.tsx).
  const actions: ModelActionHandlers = {
    edit: setEditing,
    massEdit: () => setMassEdit(true),
    aiTagger: () => setAiTagger(true),
    aiCheck: (ids) => setAiCheck(ids),
    clearWarnings: (ids) => void clearWarnings(ids),
    setChecked: (ids, needsCheck) => void markChecked(queryClient, ids, needsCheck),
    print: (ids, change) => void setPrintMarks(queryClient, ids, change),
    queueJob: (body, what) => void queueJob(body, what),
    sortFiles: () => setSorting(true),
    renameFiles: () => setRenaming(true),
    deleteFiles: () => setConfirmDelete(true),
    remove: () => setConfirmRemove(true),
  };

  const tree = useQuery({
    queryKey: ["tree", filter],
    queryFn: async () => unwrap(await api.POST("/api/filter-tree", { body: { filter, show: SHOW, counts: true } })),
    placeholderData: (previous) => previous,
  });

  const filterBody = (
    <>
      <Group justify="space-between" px="xs" py={6} className={classes.toolbar} wrap="nowrap">
        <SegmentedControl
          size="xs"
          value={tab}
          onChange={(v) => setTab(v as "filters" | "folders")}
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
            onClick={() => setFilter(EMPTY)}
          >
            Clear
          </Button>
          {small && <CloseButton size="sm" onClick={() => setFiltersOpen(false)} aria-label="Close the filters" />}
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
            onChange={(e) => setFilter(setGroup(filter, "check", e.currentTarget.checked ? "has" : undefined))}
            data-testid="folders-to-check"
          />
          <FoldersTree
            tree={tree.data}
            spec={filter}
            chosen={folder}
            onChoose={(f) => {
              setFolder(f);
              if (small) setFiltersOpen(false);
            }}
            onFolderMenu={editor ? (f, e) => setFolderMenu({ x: e.clientX, y: e.clientY, folder: f }) : undefined}
          />
        </>
      ) : tree.data ? (
        <FilterPane
          tree={tree.data}
          spec={filter}
          onChange={setFilter}
          active={activeSections(filter)}
          openRequest={openRequest}
          onFolderMenu={editor ? (folder, e) => setFolderMenu({ x: e.clientX, y: e.clientY, folder }) : undefined}
        />
      ) : (
        <Center p="md">{tree.isError ? <Text c="red">{tree.error.message}</Text> : <Loader size="sm" />}</Center>
      )}
    </>
  );
  const detailBody =
    selection.ids.size > 1 && !showCurrent ? (
      <SelectionSummary ids={selected} editor={editor} actions={actions} onShowCurrent={selection.current != null ? () => setShowCurrent(true) : undefined} />
    ) : (
      <DetailPane id={selection.current} onEdit={setEditing} viewRequest={viewRequest} />
    );
  const detailsOpen = small && selection.current != null && detailsClosed !== selection.current;

  return (
    <div className={classes.layout} ref={layoutRef} data-small={small || undefined} style={{ "--detail-width": `${folded ? RAIL_WIDTH : detailWidth}px`, "--filter-width": `${filterWidth}px` } as CSSProperties}>
      {!small && (
        <Box className={classes.filters}>
          <div
            className={`${classes.splitter} ${classes.splitterRight}`}
            data-dragging={dragging === "filter" || undefined}
            onPointerDown={startDrag("filter")}
            onDoubleClick={() => reset("filter")}
            title="Drag to resize; double-click to reset"
            data-testid="filter-splitter"
          />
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
          <Group gap="xs" ml="auto" wrap="nowrap">
            {editor && selection.ids.size > 0 && (
              <>
                <Button size="compact-xs" variant="subtle" leftSection={<IconEdit size={14} />} onClick={() => setMassEdit(true)}>
                  Mass edit
                </Button>
                <Menu position="bottom-end">
                  <Menu.Target>
                    <Button size="compact-xs" variant="subtle" rightSection={<IconChevronDown size={14} />} data-testid="actions-menu">
                      Actions
                    </Button>
                  </Menu.Target>
                  <Menu.Dropdown>
                    <ModelActionItems ids={selected} where="toolbar" editor={editor} on={actions} />
                  </Menu.Dropdown>
                </Menu>
              </>
            )}
            <SegmentedControl
              size="xs"
              value={view}
              onChange={(v) => setView(v as "table" | "grid")}
              data={[
                { value: "table", label: <ViewLabel label="Table" icon={<IconTable size={14} />} /> },
                { value: "grid", label: <ViewLabel label="Images" icon={<IconPhoto size={14} />} /> },
              ]}
              data-testid="view-toggle"
            />
            <Tooltip label="Keyboard shortcuts (?)">
              <ActionIcon size="sm" variant="subtle" color="gray" onClick={() => setShortcutsOpen(true)} aria-label="Keyboard shortcuts" data-testid="shortcuts-button">
                <IconKeyboard size={16} />
              </ActionIcon>
            </Tooltip>
          </Group>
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
            onSubfolders={setSubfolders}
            onSelectAll={() => selectEvery(true)}
            onSetPattern={() => setPatternFor(folder)}
            onRescan={() => void queueJob({ kind: "rescan", ids: some ? selected : order }, "Rescan")}
            onMassEdit={() => {
              if (!some) selectEvery(true);
              setMassEdit(true);
            }}
            onChecked={() => void markChecked(queryClient, some ? selected : order)}
          />
        )}
        <Box className={classes.tableBody}>
          {ids.data?.length === 0 && !(tab === "folders" && folder != null) ? (
            <EmptyState
              kind={emptyKind(libraries.data?.length, !isEmpty(filter) || search.trim() !== "")}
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
              highlightWarnings={prefs.data?.[HIGHLIGHT_WARNINGS] === true}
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
          <div
            className={classes.splitter}
            data-dragging={dragging === "detail" || undefined}
            onPointerDown={startDrag("detail")}
            onDoubleClick={() => reset("detail")}
            title="Drag to resize; double-click to reset"
            data-testid="detail-splitter"
          />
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
      <ShortcutsModal opened={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
      <AiCheckDrawer ids={aiCheck ?? []} opened={aiCheck != null} onClose={() => setAiCheck(null)} onEdit={setEditing} />
      <EditorDrawer id={editing} onClose={() => setEditing(null)} />
      <MassEditDrawer ids={selected} opened={massEdit} onClose={() => setMassEdit(false)} />
      <MassEditDrawer ids={applying?.ids ?? []} pattern={applying?.pattern} opened={applying != null} onClose={() => setApplying(null)} />
      <AiTaggerDrawer ids={selected} opened={aiTagger} onClose={() => setAiTagger(false)} />
      <Menu opened={menu != null} onChange={(o) => !o && setMenu(null)} position="bottom-start" withinPortal>
        <Menu.Target>
          <div style={{ position: "fixed", left: menu?.x ?? 0, top: menu?.y ?? 0, width: 0, height: 0 }} />
        </Menu.Target>
        <Menu.Dropdown data-testid="row-menu">
          {menu && <ModelActionItems ids={menu.ids} where="menu" editor={editor} on={actions} />}
        </Menu.Dropdown>
      </Menu>
      {/* Only while shown: leaving the page drops a half-typed pattern crawl. */}
      {active && <FolderMenu at={folderMenu} onClose={() => setFolderMenu(null)} queueJob={queueJob} onApply={(ids, pattern) => setApplying({ ids, pattern })} />}
      {active && <FolderPatternModal folder={patternFor} onClose={() => setPatternFor(null)} queueJob={queueJob} onApply={(ids, pattern) => setApplying({ ids, pattern })} />}
      {sorting && <SortModal ids={selected} opened onClose={() => setSorting(false)} />}
      {renaming && <RenameModal ids={selected} onClose={() => setRenaming(false)} />}
      <ConfirmModal
        opened={confirmDelete}
        title="Delete archive files"
        confirm="Delete files"
        onCancel={() => setConfirmDelete(false)}
        onConfirm={() => { setConfirmDelete(false); void queueJob({ kind: "delete_files", ids: selected }, "Deleting files"); }}
      >
        Delete the archive files of {count(selection.ids.size, "model")} and remove them from the library? With a trash folder set in
        the library settings the files are moved there; otherwise they are deleted. Needs “allow file delete” in the settings.
      </ConfirmModal>
      <ConfirmModal
        opened={confirmRemove}
        title="Remove from library"
        confirm="Remove"
        onCancel={() => setConfirmRemove(false)}
        onConfirm={remove}
        testId="confirm-remove"
      >
        Remove {count(selection.ids.size, "model")} from the library? Their records, images and thumbnails are deleted;
        the archive files stay where they are.
      </ConfirmModal>
    </div>
  );
}

/** A view toggle choice: its icon, named in a tooltip and to screen readers. */
function ViewLabel({ label, icon }: { label: string; icon: ReactNode }) {
  return (
    <Tooltip label={label} openDelay={400}>
      <Center>
        {icon}
        <VisuallyHidden>{label}</VisuallyHidden>
      </Center>
    </Tooltip>
  );
}
