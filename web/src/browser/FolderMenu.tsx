// The filter pane's Path section right-click menu (editors): crawl or rescan a
// folder, or set the path pattern kept for it.
import { Menu } from "@mantine/core";
import { IconRefresh, IconTemplate } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import type { JobRequest } from "../jobs/jobs";
import { folderPlace } from "./patterns";
import { type PatternPlace, SetPatternModal } from "./SetPatternModal";

export type FolderMenuAt = { x: number; y: number; folder: string };

export function FolderMenu({ at, onClose, queueJob, onApply }: {
  at: FolderMenuAt | null;
  onClose: () => void;
  queueJob: (body: JobRequest, what: string) => Promise<void>;
  /** *Set pattern* → *Save and apply…*: Mass edit these archives with this pattern. */
  onApply?: (ids: number[], pattern: string) => void;
}) {
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  // None for a folder outside every library folder (above their roots, say).
  const here = at ? folderPlace(at.folder, libraries.data ?? []) : null;
  /** *Set pattern…* is open for this folder. */
  const [patternFor, setPatternFor] = useState<string | null>(null);
  return (
    <>
      <Menu opened={at != null} onChange={(o) => !o && onClose()} position="bottom-start" withinPortal>
        <Menu.Target>
          <div style={{ position: "fixed", left: at?.x ?? 0, top: at?.y ?? 0, width: 0, height: 0 }} />
        </Menu.Target>
        <Menu.Dropdown data-testid="folder-menu">
          <Menu.Label maw={320} style={{ overflowWrap: "anywhere" }}>{at?.folder}</Menu.Label>
          <Menu.Item
            leftSection={<IconRefresh size={14} />}
            onClick={() => at && queueJob({ kind: "crawl", folder: at.folder, in_library: true }, "Crawl")}
          >
            Crawl this folder (new and changed archives)
          </Menu.Item>
          <Menu.Item
            leftSection={<IconRefresh size={14} />}
            onClick={() => at && queueJob({ kind: "crawl", folder: at.folder, in_library: true, force_rescan: true }, "Rescan")}
          >
            Rescan this folder (read every archive again)
          </Menu.Item>
          <Menu.Item
            leftSection={<IconTemplate size={14} />}
            disabled={!here}
            onClick={() => at && setPatternFor(at.folder)}
            data-testid="set-pattern-item"
          >
            Set pattern…
          </Menu.Item>
        </Menu.Dropdown>
      </Menu>
      <FolderPatternModal folder={patternFor} onClose={() => setPatternFor(null)} queueJob={queueJob} onApply={onApply} />
    </>
  );
}

/** *Set pattern…* for `folder` (absolute, as the Path section spells it); nothing while it is null
 * or outside every library folder. */
export function FolderPatternModal({ folder, onClose, queueJob, onApply }: {
  folder: string | null;
  onClose: () => void;
  queueJob: (body: JobRequest, what: string) => Promise<void>;
  onApply?: (ids: number[], pattern: string) => void;
}) {
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const here = folder != null ? folderPlace(folder, libraries.data ?? []) : null;
  if (!here) return null;
  const place: PatternPlace = { id: here.id, root: here.root, folders: [here.rel], pattern: here.own, fallback: here.library };
  return (
    <SetPatternModal
      key={folder}
      place={place}
      onClose={onClose}
      onCrawl={(f) => void queueJob({ kind: "crawl", folder: f, in_library: true }, "Crawl")}
      onApply={onApply}
    />
  );
}
