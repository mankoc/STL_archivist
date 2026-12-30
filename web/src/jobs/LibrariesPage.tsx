// Libraries: the libraries and their folders (LibrariesCard), the crawl dialog
// their folders open, and the log of the last job started here while it runs and
// until it is hidden (the Jobs page has every job).
import { Box, Button, Checkbox, Group, Modal, Stack, TextInput } from "@mantine/core";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { hasRole, useUser } from "../auth/user";
import { JobLog } from "./JobsPage";
import { PathText } from "../PathText";
import { LibrariesCard } from "./LibrariesCard";
import { AiPatternButton } from "../browser/AiPatternButton";
import { PatternChips } from "../browser/PatternChips";
import { PatternSample } from "../browser/PatternSample";
import { useStartJob } from "./useStartJob";

export function LibrariesPage() {
  const user = useUser();
  const editor = hasRole(user, "editor");
  const queryClient = useQueryClient();
  const { start, last, current, forget } = useStartJob();
  const [crawl, setCrawl] = useState<{ folder: string; pattern: string; force: boolean } | null>(null);

  return (
    <Box style={{ height: "100%", overflow: "auto" }}>
      <Stack gap="md" p="md" maw={1200}>
        <LibrariesCard editor={editor} onCrawl={(folder, pattern) => setCrawl({ folder, pattern, force: false })} start={start} />
        {last != null && <JobLog id={last} job={current} onClose={forget} />}

        <Modal opened={crawl != null} onClose={() => setCrawl(null)} title="Crawl folder">
          {crawl && (
            <Stack>
              <PathText size="sm" path={crawl.folder} />
              <TextInput
                label="Path pattern"
                description="For example {sculptor}/{release}/{title}; empty to take values from the archives only"
                value={crawl.pattern}
                onChange={(e) => setCrawl({ ...crawl, pattern: e.currentTarget.value })}
              />
              <PatternChips pattern={crawl.pattern} onChange={(pattern) => setCrawl((c) => c && { ...c, pattern })} mode="parse" />
              <AiPatternButton folder={crawl.folder} onPattern={(pattern) => setCrawl((c) => c && { ...c, pattern })} />
              <PatternSample folder={crawl.folder} pattern={crawl.pattern} />
              <Checkbox label="Re-extract archives whose content did not change" checked={crawl.force} onChange={(e) => setCrawl({ ...crawl, force: e.currentTarget.checked })} />
              <Group justify="flex-end">
                <Button variant="default" onClick={() => setCrawl(null)}>
                  Cancel
                </Button>
                <Button
                  data-testid="start-crawl"
                  onClick={async () => {
                    const c = crawl;
                    setCrawl(null);
                    await start({ kind: "crawl", folder: c.folder, pattern: c.pattern, force_rescan: c.force });
                    await queryClient.invalidateQueries({ queryKey: ["libraries"] });
                  }}
                >
                  Start
                </Button>
              </Group>
            </Stack>
          )}
        </Modal>
      </Stack>
    </Box>
  );
}
