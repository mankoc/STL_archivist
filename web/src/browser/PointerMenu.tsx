// A right-click menu: a Mantine menu that opens at the pointer instead of below a button.
import { Menu } from "@mantine/core";
import type { ReactNode } from "react";

/** The menu of `children`, open at `at` (page coordinates) and closed while it is null. */
export function PointerMenu({ at, onClose, testId, children }: { at: { x: number; y: number } | null; onClose: () => void; testId: string; children: ReactNode }) {
  return (
    <Menu opened={at != null} onChange={(o) => !o && onClose()} position="bottom-start" withinPortal>
      <Menu.Target>
        <div style={{ position: "fixed", left: at?.x ?? 0, top: at?.y ?? 0, width: 0, height: 0 }} />
      </Menu.Target>
      <Menu.Dropdown data-testid={testId}>{children}</Menu.Dropdown>
    </Menu>
  );
}
