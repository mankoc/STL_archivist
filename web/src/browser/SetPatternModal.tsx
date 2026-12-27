// *Set pattern…*: the path pattern kept for folders of a library folder, without crawling
// them, or before a crawl. One folder shows what the pattern reads and which names it does
// not fit. Opened from the filter pane's folder menu and the Libraries page (FolderPatterns).
import { Button, Checkbox, Group, Modal, Stack, Text, TextInput, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { usePrefs } from "../settings/useUserSetting";
import { AiPatternButton } from "./AiPatternButton";
import { NameCheck } from "./NameCheck";
import { PatternSample } from "./PatternSample";
import { PatternChips } from "./PatternChips";
import { PatternTools } from "./PatternTools";
import { SAVED_PATTERNS, savedPatterns, usedPatterns } from "./patterns";

export interface PatternPlace {
  /** The library folder (`/api/libraries/folders/{id}`), and its root. */
  id: number;
  root: string;
  /** Relative to the root; `""` is the root itself. */
  folders: string[];
  /** Their own pattern, when they share one. */
  pattern: string;
  /** What they use without one: the library folder's. */
  fallback: string;
}

export function SetPatternModal({ place, onClose, onCrawl, onApply }: {
  place: PatternPlace;
  onClose: () => void;
  /** Offers *Save and crawl* for the folder (its full path). */
  onCrawl?: (folder: string) => void;
  /** Offers *Save and apply…*: Mass edit on the archives that use the saved pattern, which
   * replaces the values crawls read with the old one. */
  onApply?: (ids: number[], pattern: string) => void;
}) {
  const queryClient = useQueryClient();
  const [pattern, setPattern] = useState(place.pattern);
  // Until the pattern is edited here, it follows the stored one: a dialog opened again
  // just after a save, before the libraries have reloaded, fills in once they have.
  const [edited, setEdited] = useState(false);
  const [stored, setStored] = useState(place.pattern);
  if (place.pattern !== stored) {
    setStored(place.pattern);
    if (!edited) setPattern(place.pattern);
  }
  const edit = (p: string) => {
    setEdited(true);
    setPattern(p);
  };
  const [below, setBelow] = useState(false);
  const [saving, setSaving] = useState(false);
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const prefs = usePrefs();
  const one = place.folders.length === 1 ? place.folders[0] : undefined;
  const root = place.root.replace(/[\\/]+$/, "");
  const folder = one === undefined ? undefined : one === "" ? place.root : `${root}/${one}`;
  const isRoot = one === "";
  const typed = pattern.trim();

  const save = async (then: "close" | "crawl" | "apply") => {
    setSaving(true);
    try {
      const body = { folder_patterns: { folders: place.folders, pattern: typed, below } };
      unwrap(await api.PATCH("/api/libraries/folders/{id}", { params: { path: { id: place.id } }, body }));
      void reloadAfterWrite(queryClient, ["libraries", "folder-patterns", "shared-pattern"]);
      if (then === "apply" && onApply) {
        const scope = { folders: place.folders, below };
        const { ids } = unwrap(await api.POST("/api/libraries/folders/{id}/models", { params: { path: { id: place.id } }, body: scope }));
        onClose();
        if (ids.length) onApply(ids, typed);
        else notifications.show({ message: "Pattern saved; no archives use it yet." });
        return;
      }
      onClose();
      if (then === "crawl" && folder !== undefined) onCrawl?.(folder);
      else notifications.show({ message: typed ? "Pattern saved." : "Pattern forgotten." });
    } catch (err) {
      notifications.show({ color: "red", title: "Set pattern", message: (err as Error).message });
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal opened onClose={onClose} title="Set pattern" size="lg">
      <Stack data-testid="set-pattern">
        <Text size="sm" style={{ overflowWrap: "anywhere" }}>{folder ?? `${place.folders.length} folders of ${place.root}`}</Text>
        <TextInput
          label="Path pattern"
          description={
            isRoot
              ? "For this folder, and those below it without a pattern of their own. Crawls read fields from it; its last part names the files."
              : "For the archives directly in the folder. Crawls read fields from it, from the library folder's root; its last part names the files. Empty: the library's pattern."
          }
          placeholder={isRoot ? undefined : place.fallback}
          value={pattern}
          onChange={(e) => edit(e.currentTarget.value)}
          data-autofocus
          data-testid="set-pattern-input"
        />
        <PatternChips pattern={pattern} onChange={edit} mode="parse" />
        <Group gap="xs">
          <PatternTools
            pattern={pattern}
            onChange={edit}
            mode="parse"
            more={[
              { label: "Saved in Sort files", patterns: savedPatterns(prefs?.[SAVED_PATTERNS]) },
              { label: "Used by folders", patterns: usedPatterns(libraries.data ?? []) },
            ]}
          />
          {folder !== undefined && <AiPatternButton folder={folder} onPattern={edit} />}
        </Group>
        <Checkbox
          label={isRoot ? "Also for the folders below it: they forget the patterns of their own" : "Also set on the folders below"}
          checked={below}
          onChange={(e) => setBelow(e.currentTarget.checked)}
          data-testid="set-pattern-below"
        />
        {folder !== undefined && (
          <>
            <NameCheck folder={folder} pattern={pattern} below={below} />
            <PatternSample folder={folder} pattern={typed || (isRoot ? "" : place.fallback)} />
          </>
        )}
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          {onCrawl && folder !== undefined && (
            <Button variant="light" loading={saving} onClick={() => void save("crawl")}>Save and crawl</Button>
          )}
          {onApply && (
            <Tooltip label="Save, then Mass edit the archives that use it: the values it reads replace those read before, after you check them" multiline w={300} openDelay={400}>
              <Button variant="light" loading={saving} disabled={!typed} onClick={() => void save("apply")} data-testid="set-pattern-apply">
                Save and apply…
              </Button>
            </Tooltip>
          )}
          <Button loading={saving} onClick={() => void save("close")} data-testid="set-pattern-save">Save</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
