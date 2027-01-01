// Editing one cell of the model table: the text box with its suggestions, and saving it.
import { type QueryClient, useQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { api, unwrap } from "../api/client";
import { withRow } from "./cells";
import { CELL_CHOICES } from "./suggest";
import { SuggestInput } from "./SuggestInput";
import classes from "./ModelTable.module.css";
import type { Row } from "./ModelTable";

/** Save one cell (`PATCH /api/models/cells`), and put the row as it is then into the table: the
 * views are loaded again a moment later (`api/events.ts`), and tags and names may be saved in
 * another form than typed. */
export async function saveCell(queryClient: QueryClient, id: number, field: string, value: string) {
  unwrap(await api.PATCH("/api/models/cells", { body: { edits: [{ id, field, value }] } }));
  // It is saved also when this fails.
  const fresh = await api.POST("/api/models/rows", { body: { ids: [id] } }).catch(() => undefined);
  for (const row of fresh?.data?.rows ?? []) {
    // Its warning importance depends on each view's filter: kept as it was.
    queryClient.setQueriesData<Row[]>({ queryKey: ["rows"] }, (old) => old && withRow(old, { ...row, warning_importance: old.find((r) => r.id === id)?.warning_importance }));
  }
}

/** The values a cell of `field` suggests (`suggest.ts`), and whether it is a list. */
export function useCellChoices(field: string | undefined, enabled: boolean): { options: string[]; list: boolean } {
  const choices = useQuery({
    queryKey: ["lookups", "choices"],
    queryFn: async () => unwrap(await api.GET("/api/editor/choices")) as Record<string, string[]>,
    enabled,
  });
  const c = field ? CELL_CHOICES[field] : undefined;
  if (!c) return { options: [], list: false };
  if ("values" in c) return { options: c.values, list: false };
  return { options: choices.data?.[c.key] ?? [], list: c.list ?? false };
}

/** The cell's text box. `onDone`: once, with the new text to save, or null when nothing changed or Esc was pressed. */
export function CellEditor(props: { initial: string; options: string[]; list: boolean; onDone: (value: string | null) => void }) {
  const [value, setValue] = useState(props.initial);
  const done = useRef(false);
  const finish = (v: string | null) => {
    if (done.current) return;
    done.current = true;
    props.onDone(v !== null && v !== props.initial ? v : null);
  };
  return (
    <SuggestInput
      classNames={{ input: classes.editor }}
      variant="unstyled"
      size="xs"
      value={value}
      options={props.options}
      commaList={props.list}
      autoFocus
      onChange={setValue}
      // A single value is saved when picked; a list's item is added, and Enter saves.
      onPick={props.list ? undefined : finish}
      onKey={(key, v) => finish(key === "Enter" ? v : null)}
      onBlur={() => finish(value)}
      onClick={(e) => e.stopPropagation()}
      data-testid="cell-editor"
    />
  );
}
