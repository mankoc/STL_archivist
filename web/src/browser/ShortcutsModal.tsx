// The Library page's keys (`?`), from `shortcuts.ts`.
import { Kbd, Modal, SimpleGrid, Text } from "@mantine/core";

import { shortcutRows } from "./shortcuts";

export function ShortcutsModal({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  return (
    <Modal opened={opened} onClose={onClose} title="Keyboard shortcuts" size="lg" data-testid="shortcuts">
      <Text size="sm" c="dimmed" mb="sm">
        On the Library page, for the selected models, while no field has the focus.
      </Text>
      <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="lg" verticalSpacing={6}>
        {shortcutRows().map((r) => (
          <Text key={r.label} size="sm" style={{ display: "flex", justifyContent: "space-between", gap: 12 }}>
            <span>{r.label}</span>
            <span>
              {r.keys.split(" or ").map((k, i) => (
                <span key={k}>
                  {i > 0 && " or "}
                  <Kbd size="xs">{k}</Kbd>
                </span>
              ))}
            </span>
          </Text>
        ))}
      </SimpleGrid>
    </Modal>
  );
}
