// Sort files: move the selected archives into a folder tree built from a path
// pattern, after a preview (the desktop's Sort / Organise Files dialog).
import { Alert, Badge, Button, Code, Group, Modal, Select, Stack, Table, Text, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { useShortPath } from "../paths";
import { FolderPicker } from "../jobs/FolderPicker";
import { folderPlace, type MissingChoice, type MissingMode, missingChoice, missingValue, namedByFolders, sortPattern, usedPatterns } from "./patterns";
import { PatternChips } from "./PatternChips";
import { PatternTools } from "./PatternTools";
import classes from "./SortModal.module.css";
import { count } from "../plural";

const PATTERN_KEY = "stl.sort.pattern";
const TARGET_KEY = "stl.sort.target";
const MISSING_KEY = "stl.sort.missing";
const MISSING_MODES: { value: MissingMode; label: string }[] = [
  { value: "unknown", label: "Write “unknown”" },
  { value: "empty", label: "Leave empty" },
  { value: "text", label: "Replace with text" },
];
/** The size the dialog was resized to, remembered in this browser. */
const SIZE_KEY = "stl.sort.size";
const STATUS_COLOR: Record<string, string> = { OK: "green", COLLISION: "yellow", MISS: "red", SKIP: "gray", ERROR: "red", FILE: "blue" };

function stored(key: string, fallback: string): string {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function storedMissing(): MissingChoice {
  try {
    return missingChoice(JSON.parse(localStorage.getItem(MISSING_KEY) ?? "null"));
  } catch {
    return missingChoice(null);
  }
}

function storedSize(): { width?: string; height?: string } {
  try {
    const v = JSON.parse(localStorage.getItem(SIZE_KEY) ?? "{}");
    return typeof v?.width === "string" && typeof v?.height === "string" ? { width: v.width, height: v.height } : {};
  } catch {
    return {};
  }
}

/** Remembers the dialog's size once its corner has been dragged (or a size restored). */
function rememberSize(stack: HTMLDivElement | null) {
  const content = stack?.closest<HTMLElement>(".mantine-Modal-content");
  if (!content || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => {
    const { width, height } = content.style;
    if (!width) return;
    try {
      localStorage.setItem(SIZE_KEY, JSON.stringify({ width, height }));
    } catch {
      /* per-viewer convenience only */
    }
  });
  observer.observe(content);
  return () => observer.disconnect();
}

export function SortModal({ ids, opened, onClose }: { ids: number[]; opened: boolean; onClose: () => void }) {
  const short = useShortPath();
  const [target, setTarget] = useState(() => stored(TARGET_KEY, ""));
  const [targetTyped, setTargetTyped] = useState(false);
  const [pattern, setPattern] = useState(() => stored(PATTERN_KEY, "{collection}/{creator}/{title}"));
  // Typed or picked here: choosing another target no longer replaces it.
  const [patternChosen, setPatternChosen] = useState(false);
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const [missing, setMissing] = useState(storedMissing);
  const [picker, setPicker] = useState(false);
  const [rows, setRows] = useState<Schemas["SortRow"][] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const moving = (rows ?? []).filter((r) => r.status === "OK" || r.status === "COLLISION" || r.status === "FILE").length;
  const named = namedByFolders(rows ?? []);
  const changePattern = (p: string) => {
    setPattern(p);
    setPatternChosen(true);
    setRows(null);
  };
  /** Start from the pattern used at a target just chosen. */
  const suggestPattern = (folder: string) => {
    const suggested = sortPattern(folderPlace(folder, libraries.data ?? []));
    if (!patternChosen && suggested && suggested !== pattern) {
      setPattern(suggested);
      setRows(null);
    }
  };
  const changeMissing = (m: MissingChoice) => {
    setMissing(m);
    setRows(null);
  };

  const preview = async () => {
    setError(null);
    try {
      setRows(unwrap(await api.POST("/api/sort/preview", { body: { ids, target_dir: target, pattern, missing: missingValue(missing) } })));
      try {
        localStorage.setItem(TARGET_KEY, target);
        localStorage.setItem(PATTERN_KEY, pattern);
        localStorage.setItem(MISSING_KEY, JSON.stringify(missing));
      } catch {
        /* per-viewer convenience only */
      }
    } catch (err) {
      setRows(null);
      setError((err as Error).message);
    }
  };
  const move = async () => {
    try {
      unwrap(await api.POST("/api/jobs", { body: { kind: "sort_files", ids, target_dir: target, pattern, missing: missingValue(missing) } }));
      notifications.show({ message: "Moving the archives: follow it on the Jobs page" });
      onClose();
    } catch (err) {
      setError((err as Error).message);
    }
  };

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={`Sort ${count(ids.length, "archive")}`}
      size="xl"
      classNames={{ content: classes.content, body: classes.body }}
      styles={{ content: opened ? storedSize() : undefined }}
    >
      <Stack ref={rememberSize} className={classes.stack}>
        <Group align="flex-end">
          <TextInput label="Target folder" value={target} onChange={(e) => { setTarget(e.currentTarget.value); setTargetTyped(true); setRows(null); }} onBlur={() => { if (targetTyped) suggestPattern(target.trim()); setTargetTyped(false); }} style={{ flex: 1 }} data-testid="sort-target" />
          <Button variant="default" onClick={() => setPicker(true)}>Browse…</Button>
        </Group>
        <Group align="flex-end" gap="xs" wrap="nowrap">
          <TextInput
            label="Path pattern"
            description="Folders, then the file name, for example {creator}/{type}/{date} - {title}. A folder with a pattern of its own names its files by it; the others keep this one."
            value={pattern}
            onChange={(e) => changePattern(e.currentTarget.value)}
            style={{ flex: 1 }}
            data-testid="sort-pattern"
          />
          <PatternTools pattern={pattern} onChange={changePattern} mode="sort" more={[{ label: "Used by folders", patterns: usedPatterns(libraries.data ?? []) }]} />
        </Group>
        <PatternChips pattern={pattern} onChange={changePattern} mode="sort" />
        <Group align="flex-end" gap="xs">
          <Select
            label="Missing fields"
            description="An empty folder level is left out; an empty file name keeps the archive’s name"
            data={MISSING_MODES}
            value={missing.mode}
            onChange={(v) => v && changeMissing({ ...missing, mode: v as MissingMode })}
            allowDeselect={false}
            style={{ flex: 1 }}
            data-testid="sort-missing"
          />
          {missing.mode === "text" && (
            <TextInput
              aria-label="Text for missing fields"
              placeholder="Text"
              value={missing.text}
              onChange={(e) => changeMissing({ ...missing, text: e.currentTarget.value })}
              style={{ flex: 1 }}
              data-testid="sort-missing-text"
            />
          )}
        </Group>
        {error && <Alert color="red">{error}</Alert>}
        <Group>
          <Button variant="light" onClick={preview} disabled={!target || !pattern} data-testid="sort-preview">Preview</Button>
          <Button onClick={move} disabled={!moving} data-testid="sort-move">{moving ? `Move ${count(moving, "file")}` : "Move files"}</Button>
        </Group>
        {named.length > 0 && (
          <Alert color="blue" data-testid="sort-named">
            {named.map((n) => (
              <Text key={n.pattern} size="sm">
                {n.files} file{n.files === 1 ? " is" : "s are"} named by the pattern of the folder {n.files === 1 ? "it goes" : "they go"} to, not the one above: <Code>{n.pattern}</Code>
              </Text>
            ))}
          </Alert>
        )}
        {rows && (
          <div className={classes.rows}>
            <Table fz="xs" striped data-testid="sort-rows">
              <Table.Tbody>
                {rows.map((r) => (
                  <Table.Tr key={`${r.id} ${r.from}`}>
                    <Table.Td w={100}><Badge size="xs" color={STATUS_COLOR[r.status] ?? "gray"}>{r.status}</Badge></Table.Td>
                    <Table.Td style={{ wordBreak: "break-word" }} title={r.from}>{short(r.from)}</Table.Td>
                    <Table.Td style={{ wordBreak: "break-word" }} title={r.to ?? undefined}>
                      {short(r.to)}
                      {r.pattern && <Text size="xs" c="blue">named by its folder’s pattern</Text>}
                    </Table.Td>
                  </Table.Tr>
                ))}
              </Table.Tbody>
            </Table>
          </div>
        )}
        <Text size="xs" c="dimmed">
          When every archive of a folder goes to one folder, the folder’s other files (pictures, links, info.json) go with
          them (FILE). Every file is moved, or none: if one move fails the others go back. Needs “file sorting” in the library
          settings.
        </Text>
      </Stack>
      <FolderPicker canCreate opened={picker} onClose={() => setPicker(false)} onPick={(p) => { setTarget(p); setPicker(false); setRows(null); suggestPattern(p); }} />
    </Modal>
  );
}
