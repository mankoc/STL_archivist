// The row of buttons under a path pattern field: separators and tokens; a click adds one
// at the end of the pattern (`appendPiece`).
import { Button, Group, Tooltip } from "@mantine/core";

import { appendPiece, patternPieces } from "./patterns";

export function PatternChips({ pattern, onChange, mode, size = "compact-xs" }: {
  pattern: string;
  onChange: (p: string) => void;
  mode: "sort" | "parse";
  size?: "compact-xs" | "compact-sm";
}) {
  return (
    <Group gap={4} data-testid="pattern-chips">
      {patternPieces(mode).map((p) => (
        <Tooltip key={p.piece} label={`${p.hint}: ${p.piece.trim()}`} openDelay={400}>
          <Button
            size={size}
            variant="light"
            color="gray"
            ff={p.label.length === 1 ? "monospace" : undefined}
            // Keep the field's focus (and caret) while clicking.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => onChange(appendPiece(pattern, p.piece))}
            data-piece={p.piece}
          >
            {p.label}
          </Button>
        </Tooltip>
      ))}
    </Group>
  );
}
