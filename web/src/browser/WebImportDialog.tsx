// "From web page…" in the model editor: read a model's page (its address, or its source
// pasted when the site refuses the server), choose the fields and pictures to take.
// Fields fill the editor's form, for review before saving; pictures are added at once.
import { Alert, Box, Button, Checkbox, Group, Image, Loader, Modal, ScrollArea, SimpleGrid, Stack, Text, Textarea, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import type { EditorForm } from "./aiFields";
import { applyWebChoices, type WebChoice, webChoices, type WebPage } from "./webImport";

/** A picture on the web, through the server (the page shows only its own server's pictures). */
function WebPicture({ url }: { url: string }) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let live = true;
    let made: string | null = null;
    api
      .POST("/api/web-page/preview", { body: { url }, parseAs: "blob" })
      .then((r) => {
        if (!live) return;
        if (r.data instanceof Blob) {
          made = URL.createObjectURL(r.data);
          setSrc(made);
        } else setFailed(true);
      })
      .catch(() => live && setFailed(true));
    return () => {
      live = false;
      if (made) URL.revokeObjectURL(made);
    };
  }, [url]);
  if (failed) return <Text size="xs" c="dimmed">Not readable</Text>;
  if (!src) return <Loader size="xs" />;
  return <Image src={src} h={110} fit="contain" alt="" />;
}

export function WebImportDialog({
  opened, onClose, modelId, form, onApply,
}: { opened: boolean; onClose: () => void; modelId: number; form: EditorForm; onApply: (f: EditorForm) => void }) {
  const queryClient = useQueryClient();
  const [url, setUrl] = useState("");
  const [html, setHtml] = useState("");
  const [showSource, setShowSource] = useState(false);
  const [page, setPage] = useState<WebPage | null>(null);
  const [choices, setChoices] = useState<WebChoice[]>([]);
  const [pictures, setPictures] = useState<Set<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!opened) return;
    setUrl(form.url);
    setHtml("");
    setShowSource(false);
    setPage(null);
    setError(null);
    // Only when the dialog opens: the form's later changes are this dialog's own.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opened]);

  const read = async () => {
    setBusy(true);
    setError(null);
    try {
      const p = unwrap(await api.POST("/api/web-page", { body: { url: url.trim(), html: html.trim() ? html : null } }));
      setPage(p);
      setChoices(webChoices(form, p));
      setPictures(new Set(p.images));
    } catch (err) {
      setError((err as Error).message);
      setShowSource(true);
    } finally {
      setBusy(false);
    }
  };

  const apply = async () => {
    if (!page) return;
    setBusy(true);
    try {
      onApply(applyWebChoices(form, page, choices));
      const urls = page.images.filter((u) => pictures.has(u));
      if (urls.length) {
        const r = unwrap(await api.POST("/api/models/{id}/images/web", { params: { path: { id: modelId } }, body: { urls } }));
        notifications.show({
          title: "From web page",
          color: r.failed.length ? "yellow" : undefined,
          message: `${r.added.length} picture(s) added${r.failed.length ? `, ${r.failed.length} could not be read` : ""}. Review the fields and save.`,
        });
        await reloadAfterWrite(queryClient, ["rows", "model"]);
      } else {
        notifications.show({ title: "From web page", message: "Review the fields and save." });
      }
      onClose();
    } catch (err) {
      notifications.show({ color: "red", title: "From web page", message: (err as Error).message });
    } finally {
      setBusy(false);
    }
  };

  const toggle = (u: string) =>
    setPictures((s) => {
      const n = new Set(s);
      if (n.has(u)) n.delete(u);
      else n.add(u);
      return n;
    });

  return (
    <Modal opened={opened} onClose={onClose} title="From web page" size="xl" data-testid="web-import">
      <Stack gap="sm">
        <Group align="end" wrap="nowrap">
          <TextInput
            label="Model page address"
            placeholder="https://…"
            value={url}
            onChange={(e) => setUrl(e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && url.trim() && read()}
            style={{ flex: 1 }}
            data-autofocus
          />
          <Button onClick={read} loading={busy && !page} disabled={!url.trim()}>
            Read
          </Button>
        </Group>
        {error && <Alert color="red">{error}</Alert>}
        {showSource ? (
          <Textarea
            label="Page source"
            description="When the site refuses the server: open the page in your browser, view its source (Ctrl+U), copy all of it and paste it here, then Read."
            autosize
            minRows={2}
            maxRows={6}
            value={html}
            onChange={(e) => setHtml(e.currentTarget.value)}
          />
        ) : (
          <Text size="xs" c="dimmed">
            The server reads the page. A site that refuses it?{" "}
            <Text span inherit c="blue" style={{ cursor: "pointer" }} onClick={() => setShowSource(true)}>
              Paste the page's source instead.
            </Text>
          </Text>
        )}
        {page && (
          <>
            {choices.length === 0 ? (
              <Text size="sm" c="dimmed">The page says nothing the model does not already have.</Text>
            ) : (
              <Stack gap={6}>
                <Text size="sm" fw={600}>Fields</Text>
                {choices.map((c, i) => (
                  <Checkbox
                    key={c.key}
                    checked={c.chosen}
                    onChange={(e) => {
                      const chosen = e.currentTarget.checked;
                      setChoices((cs) => cs.map((x, j) => (j === i ? { ...x, chosen } : x)));
                    }}
                    label={
                      <Box>
                        <Text size="sm">
                          {c.label}
                          {c.key === "tags" ? " (added)" : ""}: <b>{c.found.length > 200 ? `${c.found.slice(0, 200)}…` : c.found}</b>
                        </Text>
                        {c.current && c.key !== "tags" && (
                          <Text size="xs" c="dimmed" lineClamp={1}>now: {c.current}</Text>
                        )}
                      </Box>
                    }
                  />
                ))}
              </Stack>
            )}
            {page.images.length > 0 && (
              <Stack gap={6}>
                <Group justify="space-between">
                  <Text size="sm" fw={600}>Pictures ({pictures.size} of {page.images.length})</Text>
                  <Group gap="xs">
                    <Button size="compact-xs" variant="subtle" onClick={() => setPictures(new Set(page.images.slice(0, 30)))}>All</Button>
                    <Button size="compact-xs" variant="subtle" onClick={() => setPictures(new Set())}>None</Button>
                  </Group>
                </Group>
                <ScrollArea.Autosize mah={320}>
                  <SimpleGrid cols={{ base: 3, sm: 5 }} spacing="xs">
                    {page.images.map((u) => (
                      <Stack key={u} gap={2} align="center" style={{ cursor: "pointer" }} onClick={() => toggle(u)} title={u}>
                        <WebPicture url={u} />
                        <Checkbox size="xs" checked={pictures.has(u)} readOnly aria-label={u} />
                      </Stack>
                    ))}
                  </SimpleGrid>
                </ScrollArea.Autosize>
              </Stack>
            )}
          </>
        )}
        <Group justify="end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          <Button onClick={apply} loading={busy && page != null} disabled={!page || pictures.size > 30}>
            {pictures.size > 30 ? "At most 30 pictures" : "Apply"}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
