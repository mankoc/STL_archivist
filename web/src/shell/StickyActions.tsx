// Save, Cancel and the like, kept in sight at the bottom of a long form.
import { Group } from "@mantine/core";
import type { CSSProperties, ReactNode } from "react";

import classes from "./StickyActions.module.css";

/** `inline`: the parent's side padding, which the bar covers (a drawer's body);
 * `bottom`: where it sticks (above the page's status bar). */
export function StickyActions({ children, inline = "var(--mantine-spacing-md)", bottom = "0px", testId }: {
  children: ReactNode;
  inline?: string;
  bottom?: string;
  testId?: string;
}) {
  const style = { "--sticky-inline": inline, "--sticky-bottom": bottom } as CSSProperties;
  return (
    <Group justify="flex-end" gap="sm" className={classes.bar} style={style} data-testid={testId}>
      {children}
    </Group>
  );
}
