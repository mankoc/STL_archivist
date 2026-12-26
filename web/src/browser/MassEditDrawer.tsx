// The mass editor (the desktop's Mass Edit dialog) for the selected models.
import {
  Button, Checkbox, Collapse, Divider, Drawer, Group, Portal, ScrollArea, Select, SimpleGrid, Stack, Switch, Table, Text, TextInput,
  UnstyledButton,
} from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { notifications } from "@mantine/notifications";
import { IconChevronDown, IconChevronRight } from "@tabler/icons-react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, useEffect, useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { PathText } from "../PathText";
import { StickyActions } from "../shell/StickyActions";
import { CLEAR_PRESUPPORTS, emptyForm, FIND_FIELDS, MANUAL, type ManualField, type MassForm, parsedEffect, startPattern, toRequest } from "./massEdit";
import { clampWidth, keyedWidth, loadWidth, MASS_EDIT, saveWidth, separatorProps } from "./paneWidth";
import { AiPatternButton } from "./AiPatternButton";
import { markChecked, setPrintMarks } from "./marks";
import { LEAVE, massPrintChange, stars } from "./printing";
import { PatternChips } from "./PatternChips";
import { PatternTools } from "./PatternTools";
import { SuggestInput } from "./SuggestInput";
import classes from "./MassEditDrawer.module.css";
import { count } from "../plural";

/** The `/api/editor/choices` list each typed field suggests from (none for the URL). */
const MANUAL_CHOICES: Partial<Record<ManualField, string>> = { title: "titles", creator: "creators", source: "sources", release_date: "dates" };
/** Paths parsed as the pattern is typed; *Show all parsed values* parses every selected one. */
const PREVIEW_ROWS = 5;

export function MassEditDrawer({ ids, opened, onClose, pattern: given }: {
  ids: number[];
  opened: boolean;
  onClose: () => void;
  /** The path pattern to start with (*Set pattern* → *Save and apply*); else the one the models share. */
  pattern?: string;
}) {
  const queryClient = useQueryClient();
  const [form, setForm] = useState<MassForm>(emptyForm);
  const [saving, setSaving] = useState(false);
  // Mark the models checked with the edit (the "To check" mark).
  const [checked, setChecked] = useState(false);
  // The print queue and the rating ("": leave them).
  const [queue, setQueue] = useState(LEAVE);
  const [rating, setRating] = useState(LEAVE);
  const [all, setAll] = useState(false);
  // The path pattern and AI fill, folded away until wanted.
  const [fromPath, setFromPath] = useState(true);
  // The drawer's width, dragged by its left edge.
  const [width, setWidth] = useState(() => loadWidth(MASS_EDIT.key, MASS_EDIT.fallback, MASS_EDIT.min));
  const [dragging, setDragging] = useState(false);
  const startDrag = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    setDragging(true);
    let w = width;
    const move = (ev: PointerEvent) => {
      w = clampWidth(window.innerWidth - ev.clientX, window.innerWidth, MASS_EDIT.maxShare, MASS_EDIT.min);
      setWidth(w);
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      setDragging(false);
      saveWidth(w, MASS_EDIT.key);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  };
  const nudge = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const wanted = keyedWidth(e.key, e.shiftKey, width, "left");
    if (wanted === null) return;
    e.preventDefault();
    const w = clampWidth(wanted, window.innerWidth, MASS_EDIT.maxShare, MASS_EDIT.min);
    setWidth(w);
    saveWidth(w, MASS_EDIT.key);
  };
  const resetWidth = () => {
    setWidth(MASS_EDIT.fallback);
    saveWidth(MASS_EDIT.fallback, MASS_EDIT.key);
  };
  // The pattern the models' folders share, to start from (not when one is given).
  const shared = useQuery({
    queryKey: ["shared-pattern", ids],
    queryFn: async () => unwrap(await api.POST("/api/models/pattern", { body: { ids } })),
    enabled: opened && given === undefined && ids.length > 0,
  });
  const sharedPattern = shared.data?.pattern;
  useEffect(() => {
    if (opened) {
      setForm({ ...emptyForm(), pattern: startPattern(given, null) });
      setAll(false);
      setFromPath(true);
    }
  }, [opened, given]);
  // Arrives after opening: taken while the pattern box is still empty.
  useEffect(() => {
    if (opened && given === undefined && sharedPattern) setForm((f) => (f.pattern === "" ? { ...f, pattern: startPattern(undefined, sharedPattern) } : f));
  }, [opened, given, sharedPattern]);
  const [aiOverwrite, setAiOverwrite] = useState(true);
  const aiFill = async () => {
    try {
      const job = unwrap(await api.POST("/api/jobs", { body: { kind: "ai_fill", ids, overwrite: aiOverwrite } }));
      notifications.show({ title: "AI fill", message: `Queued for ${count(ids.length, "model")} (job #${job.id}); follow it on the Jobs page.` });
    } catch (err) {
      notifications.show({ color: "red", title: "AI fill", message: (err as Error).message });
    }
  };
  const [pattern] = useDebouncedValue(form.pattern.trim(), 300);
  const parsedIds = all ? ids : ids.slice(0, PREVIEW_ROWS);
  const parsed = useQuery({
    queryKey: ["parse-paths", parsedIds, pattern],
    queryFn: async () => unwrap(await api.POST("/api/models/parse-paths", { body: { ids: parsedIds, pattern } })),
    enabled: opened && pattern !== "",
    placeholderData: keepPreviousData,
  });
  const preview = pattern && parsed.data ? parsed.data.map((r) => ({ archive_path: r.archive_path, fields: r.fields as [string, string][], filled: r.filled })) : null;
  const choices = useQuery({
    queryKey: ["lookups", "choices"],
    queryFn: async () => unwrap(await api.GET("/api/editor/choices")) as Record<string, string[]>,
    enabled: opened,
  });
  const list = (k: string) => choices.data?.[k] ?? [];
  const set = <K extends keyof MassForm>(k: K, v: MassForm[K]) => setForm((f) => ({ ...f, [k]: v }));

  const save = async () => {
    setSaving(true);
    try {
      const r = unwrap(await api.POST("/api/models/mass-edit", { body: toRequest(form, ids) }));
      notifications.show({
        message: `Updated ${count(r.models, "model")}${form.pattern.trim() ? `; the pattern matched ${r.pattern_matches}` : ""}.`,
      });
      if (checked) await markChecked(queryClient, ids);
      const printing = massPrintChange(queue, rating);
      if (printing) await setPrintMarks(queryClient, ids, printing);
      await reloadAfterWrite(queryClient, ["rows", "tree", "model", "editor", "lookups"]);
      onClose();
    } catch (err) {
      notifications.show({ color: "red", title: "Not saved", message: (err as Error).message });
    } finally {
      setSaving(false);
    }
  };
  const columns = preview ? [...new Set(preview.flatMap((p) => p.fields.map(([k]) => k)))] : [];
  const matched = preview?.filter((p) => p.fields.length).length ?? 0;

  return (
    <Drawer opened={opened} onClose={onClose} position="right" size={Math.min(width, window.innerWidth)} title={<Text fw={600}>Mass edit {count(ids.length, "model")}</Text>}>
      {/* In a portal: the drawer's slide-in transform would move a fixed element inside it. */}
      <Portal>
        <div
          className={classes.splitter}
          style={{ right: Math.min(width, window.innerWidth) - 4 }}
          data-dragging={dragging || undefined}
          {...separatorProps("Mass edit width", width, MASS_EDIT.min, Math.floor(window.innerWidth * MASS_EDIT.maxShare))}
          onPointerDown={startDrag}
          onKeyDown={nudge}
          onDoubleClick={resetWidth}
          title="Drag to resize; double-click to reset"
          data-testid="mass-edit-splitter"
        />
      </Portal>
      <Stack gap="sm" data-testid="mass-editor">
        <Text size="xs" c="dimmed">
          Empty fields are left alone. Values may use {"{tokens}"} from the path pattern (below) and {"{filename}"}, {"{folder}"}.
        </Text>
        <SimpleGrid cols={2} spacing="xs">
          {MANUAL.map(([k, label]) => (
            <Group key={k} align="flex-end" wrap="nowrap" gap="xs">
              <SuggestInput
                label={label}
                value={form.manual[k]}
                options={MANUAL_CHOICES[k] ? list(MANUAL_CHOICES[k]) : []}
                disabled={form.clear[k]}
                onChange={(v) => setForm((f) => ({ ...f, manual: { ...f.manual, [k]: v } }))}
                flex={1}
                data-testid={`mass-${k}`}
              />
              <Checkbox label="Clear" mb={8} checked={form.clear[k]} onChange={(e) => setForm((f) => ({ ...f, clear: { ...f.clear, [k]: e.currentTarget.checked } }))} />
            </Group>
          ))}
          <Select
            label="Presupports"
            value={form.presupports}
            onChange={(v) => set("presupports", v ?? "")}
            data={[
              { value: "", label: "— no change —" },
              { value: CLEAR_PRESUPPORTS, label: "(clear)" },
              ...["No", "Presupported", "Lychee", "Chitubox"].map((v) => ({ value: v, label: v })),
            ]}
            allowDeselect={false}
          />
          <SuggestInput label="Sculptor" value={form.sculptor} onChange={(v) => set("sculptor", v)} options={list("sculptors")} />
          <SuggestInput label="Release" value={form.release} onChange={(v) => set("release", v)} options={list("releases")} />
          <SuggestInput label="Collection" value={form.collection} onChange={(v) => set("collection", v)} options={list("collections")} />
          <SuggestInput label="Subcollection" value={form.subcollection} onChange={(v) => set("subcollection", v)} options={list("subcollections")} />
          <SuggestInput label="Category" value={form.category} onChange={(v) => set("category", v)} options={list("categories")} />
          <SuggestInput label="Scale" description="Comma-separated, added" value={form.scale} onChange={(v) => set("scale", v)} options={list("scales")} commaList />
          <Group align="flex-end" wrap="nowrap" gap="xs">
            <SuggestInput
              label="Tags"
              description={form.clearTags ? (form.tags.trim() ? "Comma-separated, replace the models' tags" : "The models' tags are removed") : "Comma-separated, added"}
              value={form.tags}
              onChange={(v) => set("tags", v)}
              options={list("tags")}
              commaList
              flex={1}
              data-testid="mass-tags"
            />
            <Checkbox label="Clear" mb={8} checked={form.clearTags} onChange={(e) => set("clearTags", e.currentTarget.checked)} data-testid="mass-clear-tags" />
          </Group>
        </SimpleGrid>
        <Divider label="Printing" labelPosition="left" />
        <SimpleGrid cols={2} spacing="xs">
          <Select
            label="Print queue"
            data={[{ value: LEAVE, label: "Leave as it is" }, { value: "add", label: "Add" }, { value: "remove", label: "Remove" }]}
            value={queue}
            onChange={(v) => setQueue(v ?? LEAVE)}
            allowDeselect={false}
            data-testid="mass-print-queue"
          />
          <Select
            label="Rating"
            data={[{ value: LEAVE, label: "Leave as it is" }, ...[5, 4, 3, 2, 1].map((n) => ({ value: String(n), label: stars(n) })), { value: "0", label: "Clear" }]}
            value={rating}
            onChange={(v) => setRating(v ?? LEAVE)}
            allowDeselect={false}
            data-testid="mass-rating"
          />
        </SimpleGrid>
        <Divider label="Find & replace" labelPosition="left" />
        <SimpleGrid cols={2} spacing="xs">
          <TextInput label="Find" value={form.find} onChange={(e) => set("find", e.currentTarget.value)} />
          <TextInput label="Replace with" value={form.replace} onChange={(e) => set("replace", e.currentTarget.value)} />
        </SimpleGrid>
        <Group gap="md">
          {FIND_FIELDS.map((f) => (
            <Checkbox
              key={f}
              label={f}
              checked={form.findFields.includes(f)}
              onChange={(e) => set("findFields", e.currentTarget.checked ? [...form.findFields, f] : form.findFields.filter((x) => x !== f))}
            />
          ))}
          <Checkbox label="Case-sensitive" checked={form.findCase} onChange={(e) => set("findCase", e.currentTarget.checked)} />
          <Checkbox label="Regular expression" checked={form.findRegex} onChange={(e) => set("findRegex", e.currentTarget.checked)} />
        </Group>
        <Switch label="Trim leading and trailing whitespace" checked={form.trim} onChange={(e) => set("trim", e.currentTarget.checked)} />
        <Switch label="Parsed and typed values replace existing ones (otherwise they fill empty fields)" checked={form.overwrite} onChange={(e) => set("overwrite", e.currentTarget.checked)} />
        <Divider />
        <UnstyledButton onClick={() => setFromPath((o) => !o)} data-testid="mass-from-path">
          <Group gap={6} wrap="nowrap">
            {fromPath ? <IconChevronDown size={16} /> : <IconChevronRight size={16} />}
            <Text size="sm" fw={500}>Read values from the paths, or ask the AI</Text>
          </Group>
        </UnstyledButton>
        <Collapse in={fromPath}>
          <Stack gap="sm">
            <Group align="flex-end" gap="xs" wrap="nowrap">
              <TextInput
                label="Path pattern"
                description={
                  given !== undefined
                    ? "The folder's new pattern: check what it reads and replaces below, then apply"
                    : sharedPattern && form.pattern === sharedPattern
                      ? "The pattern of the models' folder; values parsed from each archive path"
                      : "Values parsed from each archive path, for example {sculptor}/{release} - {title}"
                }
                value={form.pattern}
                onChange={(e) => set("pattern", e.currentTarget.value)}
                flex={1}
                data-testid="mass-pattern"
              />
              <PatternTools pattern={form.pattern} onChange={(p) => set("pattern", p)} mode="parse" />
            </Group>
            <PatternChips pattern={form.pattern} onChange={(p) => set("pattern", p)} mode="parse" />
            <AiPatternButton ids={ids} onPattern={(p) => set("pattern", p)} />
            {parsed.isError && pattern && (
              <Text size="xs" c="red">
                {parsed.error.message}
              </Text>
            )}
            {preview && (
              <>
                <Group justify="space-between">
                  <Text size="xs" c="dimmed">
                    {all || ids.length <= PREVIEW_ROWS
                      ? `${matched} of ${count(preview.length, "path")} match.`
                      : `The first ${preview.length} of ${ids.length} paths: ${matched} match.`}
                  </Text>
                  {preview.some((p) => p.filled.length > 0) && (
                    <Text size="xs" c="dimmed">
                      {form.overwrite ? (
                        <><span className={classes.replace}>Highlighted</span>: replaces a value the model has.</>
                      ) : (
                        <><span className={classes.kept}>Struck out</span>: the model has a value, left as it is.</>
                      )}
                    </Text>
                  )}
                  {!all && ids.length > PREVIEW_ROWS && (
                    <Button size="compact-xs" variant="default" onClick={() => setAll(true)} data-testid="mass-parse-all">
                      Show all parsed values
                    </Button>
                  )}
                </Group>
                <ScrollArea.Autosize mah={220}>
                  <Table fz="xs" withTableBorder>
                    <Table.Thead>
                      <Table.Tr>
                        <Table.Th>Archive</Table.Th>
                        {columns.map((c) => (
                          <Table.Th key={c}>{c}</Table.Th>
                        ))}
                      </Table.Tr>
                    </Table.Thead>
                    <Table.Tbody>
                      {preview.map((p) => (
                        <Table.Tr key={p.archive_path} c={p.fields.length ? undefined : "dimmed"}>
                          <Table.Td><PathText size="xs" path={p.archive_path} /></Table.Td>
                          {columns.map((c) => {
                            const value = p.fields.find(([k]) => k === c)?.[1] ?? "";
                            const effect = value ? parsedEffect(p.filled, c, form.overwrite) : "fill";
                            return (
                              <Table.Td key={c} className={classes[effect]} data-effect={effect}
                                title={effect === "replace" ? "Replaces the model's current value" : effect === "kept" ? "Not used: the model has a value" : undefined}>
                                {value}
                              </Table.Td>
                            );
                          })}
                        </Table.Tr>
                      ))}
                    </Table.Tbody>
                  </Table>
                </ScrollArea.Autosize>
              </>
            )}
            <Divider label="AI fill" labelPosition="left" />
            <Text size="xs" c="dimmed">
              Ask the AI model about each selected model (images, path, file names) for every field it can infer, and save the
              answers in one job; new tags are added. Follow it on the Jobs page.
            </Text>
            <Group gap="sm">
              <Checkbox label="Replace filled fields" checked={aiOverwrite} onChange={(e) => setAiOverwrite(e.currentTarget.checked)} />
              <Button size="xs" variant="light" onClick={aiFill} disabled={!ids.length} data-testid="mass-ai-fill">
                AI fill {count(ids.length, "model")}
              </Button>
            </Group>
          </Stack>
        </Collapse>
        <StickyActions>
          <Checkbox label="Mark checked" checked={checked} onChange={(e) => setChecked(e.currentTarget.checked)} mr="auto" data-testid="mass-checked" />
          <Button variant="default" onClick={onClose}>
            Cancel
          </Button>
          <Button onClick={save} loading={saving} data-testid="mass-save">
            Apply to {count(ids.length, "model")}
          </Button>
        </StickyActions>
      </Stack>
    </Drawer>
  );
}
