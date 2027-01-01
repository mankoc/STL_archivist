// Export the selection or every model the table lists, as CSV or JSON, with the table's
// visible columns (exporting.ts).
import { Button, Group, Modal, Radio, Stack, Text } from "@mantine/core";
import { useState } from "react";

import { count } from "../plural";
import { downloadExport, type ExportRequest } from "./exporting";
import { showError } from "../notify";

export function ExportModal({ selected, total, query, fields, warnings, onClose }: {
  /** The models chosen (a selection, or a right-click's), when there are any. */
  selected: number[] | null;
  /** How many models the table lists. */
  total: number;
  /** The table's query: what "every model listed" means. */
  query: NonNullable<ExportRequest["query"]>;
  fields: string[];
  /** The filtered warnings, for the Warning importance column. */
  warnings: string[];
  onClose: () => void;
}) {
  const [format, setFormat] = useState<"csv" | "json">("csv");
  const [scope, setScope] = useState<"selected" | "all">(selected?.length ? "selected" : "all");
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      const target = scope === "selected" && selected?.length ? { ids: selected } : { query };
      await downloadExport({ ...target, format, columns: fields, warnings });
      onClose();
    } catch (err) {
      showError(err, "Export");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal opened onClose={onClose} title="Export models" size="sm">
      <Stack>
        <Radio.Group label="Models" value={scope} onChange={(v) => setScope(v as "selected" | "all")}>
          <Stack gap={6} mt={6}>
            <Radio value="selected" label={`The ${count(selected?.length ?? 0, "selected model")}`} disabled={!selected?.length} />
            <Radio value="all" label={`Every model listed (${total.toLocaleString()})`} />
          </Stack>
        </Radio.Group>
        <Radio.Group label="Format" value={format} onChange={(v) => setFormat(v as "csv" | "json")}>
          <Group gap="md" mt={6}>
            <Radio value="csv" label="CSV (spreadsheets)" />
            <Radio value="json" label="JSON" />
          </Group>
        </Radio.Group>
        <Text size="xs" c="dimmed">
          With the table's visible columns ({fields.length - 1}) and each model's id.
        </Text>
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>
            Cancel
          </Button>
          <Button onClick={() => void run()} loading={busy} data-testid="export-models">
            Export
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
