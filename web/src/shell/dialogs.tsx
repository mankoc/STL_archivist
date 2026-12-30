// The shell's dialogs: changing the password, and About.
import { Anchor, Button, Image, Modal, PasswordInput, Stack, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";
import { useQuery } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";

import { api, unwrap } from "../api/client";
import splash from "../help/splash.jpg";
import { errorText } from "../notify";

/** Change one's own password. */
export function PasswordModal({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const queryClient = useQueryClient();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    try {
      unwrap(await api.PUT("/api/auth/password", { body: { current, new: next } }));
      notifications.show({
        message: "Password changed. You stay signed in here; your other sign-ins and compute workers were signed out (start a worker again under Settings → Workers).",
        autoClose: 10000,
      });
      setCurrent("");
      setNext("");
      setError(null);
      onClose();
      await queryClient.invalidateQueries({ queryKey: ["worker-tokens"] });
    } catch (err) {
      setError(errorText(err));
    }
  };
  return (
    <Modal opened={opened} onClose={onClose} title="Change password">
      <Stack component="form" onSubmit={submit}>
        <PasswordInput label="Current password" value={current} onChange={(e) => setCurrent(e.currentTarget.value)} required />
        <PasswordInput label="New password" description="At least 8 characters" value={next} onChange={(e) => setNext(e.currentTarget.value)} required />
        {error && (
          <Text c="red" size="sm">
            {error}
          </Text>
        )}
        <Button type="submit">Change</Button>
      </Stack>
    </Modal>
  );
}

/** About the program: its version, author and licence. */
export function AboutModal({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const info = useQuery({ queryKey: ["system-info"], queryFn: async () => unwrap(await api.GET("/api/system/info")), enabled: opened });
  return (
    <Modal opened={opened} onClose={onClose} title="About StlArchivist" size="lg">
      <Stack gap="xs">
        <Image src={splash} alt="The archivist with a model in his hand" radius="md" />
        <Text size="sm">
          StlArchivist catalogues collections of 3D-printable model archives (.zip, .7z, .rar): metadata, thumbnails,
          tags, duplicates and AI tagging, in a server that this web client and the desktop app share.
        </Text>
        <Text size="sm">Version: {info.data?.version ?? "…"}{info.data?.build ? ` ${info.data.build}` : ""} (this server)</Text>
        <Text size="sm">
          Created by MrIxolite ·{" "}
          <Anchor href="https://github.com/mankoc/STL_archivist" target="_blank" rel="noreferrer">
            github.com/mankoc/STL_archivist
          </Anchor>
        </Text>
        <Text size="sm">Models in this library: {info.data?.models.toLocaleString() ?? "…"}</Text>
        <Text size="xs" c="dimmed">Copyright © 2026 MrIxolite. Licensed CC BY-NC-SA 4.0.</Text>
      </Stack>
    </Modal>
  );
}
