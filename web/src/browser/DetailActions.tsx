// The details' row of actions on the archive: view, download, open with this computer's programs, copy the path.
import { ActionIcon, Button, CopyButton, Group, Menu, Tooltip } from "@mantine/core";
import { IconCheck, IconChevronDown, IconCopy, IconCube, IconDownload, IconExternalLink, IconFileZip, IconFolderOpen } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";

import { useUser } from "../auth/user";
import { inDesktopShell, meshpeekState, openFolder, openInMeshPeek, openInPacker, packerState } from "../desktop";
import { showError } from "../notify";

/** `local`: the archive's path on this computer, when it has one. `missing`: the archive is gone. */
export function DetailActions({ id, path, local, missing, onView }: { id: number; path: string; local: string | null; missing: boolean; onView: () => void }) {
  const { can_download } = useUser();
  const meshpeek = useQuery({ queryKey: ["meshpeek"], queryFn: meshpeekState, enabled: inDesktopShell() });
  const packer = useQuery({ queryKey: ["packer"], queryFn: packerState, enabled: inDesktopShell() });
  const opens = [
    local && meshpeek.data?.program ? { label: "In MeshPeek", icon: IconExternalLink, run: () => openInMeshPeek(local) } : null,
    local && packer.data?.program ? { label: "In the archive program", icon: IconFileZip, run: () => openInPacker(local) } : null,
    local && inDesktopShell() ? { label: "Its folder", icon: IconFolderOpen, run: () => openFolder(local) } : null,
  ].filter((o) => o != null);
  return (
    <Group gap={6} data-testid="detail-actions">
      <Button size="xs" variant="light" leftSection={<IconCube size={14} />} disabled={missing} onClick={onView} data-testid="view-model">
        View model
      </Button>
      {can_download && (
        <Button component="a" href={`/api/models/${id}/archive`} download size="xs" variant="light" leftSection={<IconDownload size={14} />}>
          Download
        </Button>
      )}
      {opens.length > 0 && (
        <Menu position="bottom-start" shadow="md">
          <Menu.Target>
            <Button size="xs" variant="light" leftSection={<IconExternalLink size={14} />} rightSection={<IconChevronDown size={12} />}>
              Open
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            {opens.map((o) => (
              <Menu.Item key={o.label} leftSection={<o.icon size={14} />} onClick={() => o.run().catch(showError)}>
                {o.label}
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
      )}
      <CopyButton value={local ?? path}>
        {({ copied, copy }) => (
          <Tooltip label={copied ? "Copied" : "Copy path"}>
            <ActionIcon size={30} variant="light" onClick={copy} aria-label="Copy path">
              {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
            </ActionIcon>
          </Tooltip>
        )}
      </CopyButton>
    </Group>
  );
}
