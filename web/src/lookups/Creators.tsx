// The Creators tab: rename, merge or clear a creator, and their profile (full name, shops).
import { ActionIcon, Button, Card, Group, Modal, ScrollArea, Select, Stack, Table, TextInput, Tooltip } from "@mantine/core";
import { IconId, IconTrash } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { hasRole, useUser } from "../auth/user";
import { SimilarModal } from "./SimilarModal";
import { showError } from "../notify";
import { useRefreshLookups } from "./kinds";

/** The creators with their model counts. They are texts of the models, not a list of their own: clearing one empties the field. */
export function Creators() {
  const editor = hasRole(useUser(), "editor");
  const refresh = useRefreshLookups();
  const authors = useQuery({ queryKey: ["lookups", "authors"], queryFn: async () => unwrap(await api.GET("/api/authors")) });
  const [search, setSearch] = useState("");
  const [action, setAction] = useState<{ kind: "rename" | "merge"; name: string } | null>(null);
  const [to, setTo] = useState("");
  const [profileFor, setProfileFor] = useState<string | null>(null);
  const [similar, setSimilar] = useState(false);
  const list = (authors.data ?? []).filter((a) => a.name.toLowerCase().includes(search.toLowerCase()));
  const change = async (body: Schemas["AuthorChange"]) => {
    try {
      unwrap(await api.POST("/api/authors", { body }));
    } catch (err) {
      showError(err);
    }
    await refresh();
  };
  return (
    <Stack maw={760}>
      <Group>
        <TextInput placeholder="Search" value={search} onChange={(e) => setSearch(e.currentTarget.value)} w={260} />
        {editor && (
          <Button variant="default" onClick={() => setSimilar(true)}>
            Merge similar…
          </Button>
        )}
      </Group>
      <Card withBorder p={0}>
        <ScrollArea h="60vh">
          <Table fz="sm" highlightOnHover stickyHeader verticalSpacing={4}>
            <Table.Thead>
              <Table.Tr>
                <Table.Th>Creator</Table.Th>
                <Table.Th w={90}>Models</Table.Th>
                <Table.Th w={150} />
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {list.map((a) => (
                <Table.Tr key={a.name}>
                  <Table.Td>{a.name}</Table.Td>
                  <Table.Td>{a.models}</Table.Td>
                  <Table.Td>
                    <Group gap={4} wrap="nowrap">
                      <Tooltip label="Profile">
                        <ActionIcon variant="subtle" aria-label={`Profile of ${a.name}`} onClick={() => setProfileFor(a.name)}>
                          <IconId size={16} />
                        </ActionIcon>
                      </Tooltip>
                      {editor && (
                        <>
                          <Button size="compact-xs" variant="subtle" onClick={() => { setAction({ kind: "rename", name: a.name }); setTo(a.name); }}>
                            Rename
                          </Button>
                          <Button size="compact-xs" variant="subtle" onClick={() => { setAction({ kind: "merge", name: a.name }); setTo(""); }}>
                            Merge
                          </Button>
                          <ActionIcon variant="subtle" color="red" aria-label={`Clear ${a.name}`} onClick={() => change({ action: "delete", name: a.name })}>
                            <IconTrash size={16} />
                          </ActionIcon>
                        </>
                      )}
                    </Group>
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        </ScrollArea>
      </Card>
      <Modal opened={action != null} onClose={() => setAction(null)} title={action?.kind === "merge" ? `Merge ${action.name} into…` : `Rename ${action?.name ?? ""}`}>
        <Stack>
          {action?.kind === "merge" ? (
            <Select data={(authors.data ?? []).map((a) => a.name).filter((n) => n !== action.name)} value={to} onChange={(v) => setTo(v ?? "")} searchable />
          ) : (
            <TextInput value={to} onChange={(e) => setTo(e.currentTarget.value)} />
          )}
          <Button
            disabled={!to.trim()}
            onClick={() => {
              const a = action!;
              setAction(null);
              return change({ action: a.kind, name: a.name, to });
            }}
          >
            {action?.kind === "merge" ? "Merge" : "Rename"}
          </Button>
        </Stack>
      </Modal>
      <SimilarModal kind="creator" label="creators" opened={similar} onClose={() => setSimilar(false)} onMerged={refresh} />
      <ProfileModal name={profileFor} onClose={() => setProfileFor(null)} editable={editor} />
    </Stack>
  );
}

/** The profile's fields and their labels. */
const PROFILE_FIELDS: [keyof Schemas["Profile"], string][] = [
  ["full_name", "Full name"],
  ["patreon_url", "Patreon"],
  ["artstation_url", "ArtStation"],
  ["gumroad_url", "Gumroad"],
  ["myminifactory_url", "MyMiniFactory"],
];

const NO_PROFILE: Schemas["Profile"] = { full_name: null, patreon_url: null, artstation_url: null, gumroad_url: null, myminifactory_url: null };

function ProfileModal({ name, onClose, editable }: { name: string | null; onClose: () => void; editable: boolean }) {
  const [form, setForm] = useState<Schemas["Profile"]>(NO_PROFILE);
  const profile = useQuery({
    queryKey: ["lookups", "profile", name],
    queryFn: async () => {
      const r = await api.GET("/api/authors/profile", { params: { query: { name: name! } } });
      const p = r.response.status === 404 ? NO_PROFILE : unwrap(r);
      setForm(p);
      return p;
    },
    enabled: name != null,
  });
  return (
    <Modal opened={name != null} onClose={onClose} title={`Profile: ${name ?? ""}`}>
      {profile.data && (
        <Stack>
          {PROFILE_FIELDS.map(([k, label]) => (
            <TextInput key={k} label={label} value={form[k] ?? ""} disabled={!editable} onChange={(e) => setForm({ ...form, [k]: e.currentTarget.value })} />
          ))}
          {editable && (
            <Button
              onClick={async () => {
                try {
                  unwrap(await api.PUT("/api/authors/profile", { params: { query: { name: name! } }, body: form }));
                  onClose();
                } catch (err) {
                  showError(err);
                }
              }}
            >
              Save
            </Button>
          )}
        </Stack>
      )}
    </Modal>
  );
}
