// Settings → Tags & names: the lookup editors (Tag, Category, Collection,
// Subcollection, Scale and Author editors in the desktop app): `LookupEditor` for each kind, and
// `Creators`. Reading needs a session, changes the editor role.
import { Tabs } from "@mantine/core";

import { Creators } from "./Creators";
import { KINDS } from "./kinds";
import { LookupEditor } from "./LookupEditor";

export function LookupsPage() {
  return (
    <Tabs defaultValue="tag" variant="pills" keepMounted={false}>
      <Tabs.List mb="md">
        {KINDS.map((k) => (
          <Tabs.Tab key={k.kind} value={k.kind}>
            {k.label}
          </Tabs.Tab>
        ))}
        <Tabs.Tab value="authors">Creators</Tabs.Tab>
      </Tabs.List>
      {KINDS.map((k) => (
        <Tabs.Panel key={k.kind} value={k.kind}>
          <LookupEditor kind={k.kind} />
        </Tabs.Panel>
      ))}
      <Tabs.Panel value="authors">
        <Creators />
      </Tabs.Panel>
    </Tabs>
  );
}
