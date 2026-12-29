// Settings → Library: the library's settings (administrators change them),
// with the AI tagger's provider forms.
import { Autocomplete, Button, Card, Checkbox, Group, NumberInput, PasswordInput, SegmentedControl, SimpleGrid, Stack, Text, Textarea, TextInput, Title } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { NameCheck } from "../browser/NameCheck";
import { changedElsewhere, changedFields, formBody, type LibrarySettings, saveSettings, SETTINGS_QUERY, unsaved } from "./librarySettings";
import { STATUS_BAR_HEIGHT } from "../shell/StatusBar";
import { StickyActions } from "../shell/StickyActions";
import { fetchFreeVisionModels, modelSlug } from "./openrouter";

function fail(err: unknown) {
  notifications.show({ color: "red", message: (err as Error).message });
}

/** The settings that are on or off: the tab's checkboxes. */
type Switch = { [K in keyof LibrarySettings]-?: LibrarySettings[K] extends boolean ? K : never }[keyof LibrarySettings];

export function LibrarySettingsForm({ editable }: { editable: boolean }) {
  const queryClient = useQueryClient();
  const settings = useQuery(SETTINGS_QUERY);
  const [form, setForm] = useState<LibrarySettings | null>(null);
  const [patterns, setPatterns] = useState("");
  // Changes refused because the settings were changed elsewhere: shown again on top of those.
  const keep = useRef<Partial<LibrarySettings> | null>(null);
  useEffect(() => {
    if (settings.data) {
      const next = { ...settings.data, ...(keep.current ?? {}) };
      keep.current = null;
      setForm(next);
      setPatterns(next.presupport_patterns.join("\n"));
    }
  }, [settings.data]);
  if (!form) return null;
  const changed = unsaved(settings.data, form, patterns);
  const reset = () => {
    if (!settings.data) return;
    setForm(settings.data);
    setPatterns(settings.data.presupport_patterns.join("\n"));
  };
  const set = <K extends keyof LibrarySettings>(k: K, v: LibrarySettings[K]) => setForm({ ...form, [k]: v });
  const check = (k: Switch, label: string) => (
    <Checkbox label={label} checked={Boolean(form[k])} disabled={!editable} onChange={(e) => set(k, e.currentTarget.checked)} />
  );
  const save = async () => {
    if (!settings.data) return;
    // Only what changed: another administrator's changes to other settings stay.
    const body = changedFields(settings.data, formBody(form, patterns));
    keep.current = null;
    try {
      const saved = await saveSettings(body, true);
      queryClient.setQueryData(["settings"], saved);
      notifications.show({ message: "Library settings saved." });
    } catch (err) {
      if (!changedElsewhere(err)) return fail(err);
      keep.current = body;
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      notifications.show({
        color: "orange",
        message: "The library settings were changed elsewhere meanwhile. They are shown again, with your changes on top: check them and save again.",
      });
    }
  };
  return (
    <Stack maw={760}>
      {!editable && (
        <Text size="sm" c="dimmed">
          Only administrators can change these settings.
        </Text>
      )}
      <Card withBorder>
        <Title order={5} mb="sm">
          Crawler
        </Title>
        <SimpleGrid cols={{ base: 1, sm: 3 }}>
          <NumberInput label="Thumbnails per archive" min={0} max={1000} value={form.max_thumbnails} disabled={!editable} onChange={(v) => set("max_thumbnails", Number(v) || 0)} />
          <NumberInput label="Thumbnail size (px)" min={1} max={10000} value={form.max_thumb_size} disabled={!editable} onChange={(v) => set("max_thumb_size", Number(v) || 1)} />
          <NumberInput
            label="Model viewer captures (px)"
            min={1}
            max={10000}
            value={form.view_thumb_size}
            disabled={!editable}
            onChange={(v) => set("view_thumb_size", Number(v) || 1)}
          />
          <NumberInput label="Parallel workers" min={1} max={64} value={form.max_workers} disabled={!editable} onChange={(v) => set("max_workers", Number(v) || 1)} />
          <NumberInput
            label="Check monitored folders every (minutes)"
            min={1}
            max={1440}
            value={form.monitor_interval_minutes}
            disabled={!editable}
            onChange={(v) => set("monitor_interval_minutes", Number(v) || 1)}
          />
        </SimpleGrid>
        <Stack gap="xs" mt="sm">
          {check("recurse_subdirs", "Crawl subfolders")}
          {check("detect_changes_by_size", "Detect changed archives by size only (ignore modification times)")}
          {check("pdf_thumbnails", "Make thumbnails of PDFs (their first page, among the thumbnails per archive)")}
          {check("slicer_previews", "Take the picture of a 3MF or sliced file (G-code) for an archive without images")}
          {check("render_previews", "Draw a picture of the largest model file (STL, OBJ, 3MF…) for an archive still without images")}
          {check("ai_embeddings_enabled", "AI image embeddings")}
          {check("ai_embeddings_during_crawl", "Compute embeddings during crawls")}
        </Stack>
      </Card>
      <Card withBorder>
        <Title order={5} mb="sm">
          Warnings
        </Title>
        <Stack gap="xs">
          {check("warn_presupported_stl", "Models with presupported STL files")}
          {check("warn_no_images", "Archives without images")}
          {check("warn_nested_archive", "Nested archives")}
          {check("warn_no_printable", "Archives without printable files")}
          {check("warn_file_names", "Archives whose name does not match their folder's path pattern")}
          {editable && (
            <div style={{ paddingLeft: 32 }}>
              <NameCheck />
            </div>
          )}
          <Group align="flex-end">
            {check("warn_low_compression", "Low compression rate, above")}
            <NumberInput
              size="xs"
              w={100}
              min={0}
              max={1}
              step={0.01}
              decimalScale={2}
              value={form.low_compression_threshold}
              disabled={!editable || !form.warn_low_compression}
              onChange={(v) => set("low_compression_threshold", Number(v))}
            />
          </Group>
          <Textarea
            label="Presupported file name patterns"
            description="One regular expression per line, matched case-insensitively against STL file names"
            autosize
            minRows={3}
            styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)" } }}
            value={patterns}
            disabled={!editable}
            onChange={(e) => setPatterns(e.currentTarget.value)}
          />
        </Stack>
      </Card>
      <Card withBorder>
        <Title order={5} mb="sm">
          Archive files
        </Title>
        <Stack gap="xs">
          {check("file_sorting_enabled", "Allow Sort files and Rename to match pattern (moves and renames archives)")}
          {check("allow_file_delete", "Allow Delete files")}
          {check("use_trash_folder", "Move deleted archives to the trash folder instead of deleting them")}
          <TextInput
            label="Trash folder"
            description="A folder on the server; without one, deleted archives are gone for good"
            value={form.trash_folder_path}
            disabled={!editable}
            onChange={(e) => set("trash_folder_path", e.currentTarget.value)}
          />
        </Stack>
      </Card>
      <Card withBorder>
        <Title order={5} mb="sm">
          AI tagger
        </Title>
        <Stack gap="xs">
          <SegmentedControl
            w="fit-content"
            value={form.ai_provider}
            disabled={!editable}
            onChange={(v) => set("ai_provider", v)}
            data={[
              { value: "local", label: "Local model (Settings → Components)" },
              { value: "openrouter", label: "OpenRouter" },
              { value: "openai", label: "OpenAI-compatible endpoint" },
            ]}
          />
          {form.ai_provider === "openrouter" && (
            <OpenRouterSettings model={form.openrouter_model} editable={editable} onModel={(m) => set("openrouter_model", m)} />
          )}
          {form.ai_provider === "openai" && (
            <OpenAiSettings model={form.openai_model} editable={editable} onModel={(m) => set("openai_model", m.trim())} />
          )}
          <SimpleGrid cols={{ base: 1, sm: 2 }}>
            <NumberInput
              label="Temperature"
              description="Lower keeps suggestions literal and grounded in the images; higher is more creative"
              inputWrapperOrder={["label", "input", "description"]}
              min={0}
              max={2}
              step={0.05}
              decimalScale={2}
              value={form.ai_temperature}
              disabled={!editable}
              onChange={(v) => set("ai_temperature", Number(v) || 0)}
            />
            <NumberInput
              label="Models asked about at once"
              description={
                form.ai_provider === "local"
                  ? "For jobs on many models. More is faster on a graphics card with room for it: about 1 GB for each"
                  : "For jobs on many models. More is faster, but reaches a limit of requests per minute sooner, which ends the job"
              }
              inputWrapperOrder={["label", "input", "description"]}
              min={1}
              max={8}
              value={form.ai_at_once}
              disabled={!editable}
              onChange={(v) => set("ai_at_once", Number(v) || 1)}
              data-testid="ai-at-once"
            />
          </SimpleGrid>
        </Stack>
      </Card>
      {editable && changed && (
        <StickyActions bottom={`${STATUS_BAR_HEIGHT}px`} testId="settings-save-bar">
          <Text size="sm" c="dimmed" mr="auto">
            Unsaved changes
          </Text>
          <Button variant="default" onClick={reset}>
            Undo changes
          </Button>
          <Button onClick={save} data-testid="save-settings">
            Save
          </Button>
        </StickyActions>
      )}
    </Stack>
  );
}

// The OpenRouter model (part of the library settings form) and its API key
// (saved at once, never shown again).
function OpenRouterSettings({ model, editable, onModel }: { model: string; editable: boolean; onModel: (m: string) => void }) {
  const queryClient = useQueryClient();
  const models = useQuery({ queryKey: ["openrouter-models"], queryFn: fetchFreeVisionModels, staleTime: 3_600_000, retry: false });
  const keyState = useQuery({ queryKey: ["openrouter-key"], queryFn: async () => unwrap(await api.GET("/api/ai/openrouter")) });
  const [key, setKey] = useState("");
  const saveKey = async (value: string) => {
    try {
      queryClient.setQueryData(["openrouter-key"], unwrap(await api.PUT("/api/ai/openrouter", { body: { key: value } })));
      queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      setKey("");
      notifications.show({ message: value ? "OpenRouter API key saved." : "OpenRouter API key removed." });
    } catch (err) {
      fail(err);
    }
  };
  return (
    <>
      <Autocomplete
        label="Model"
        description={
          (models.isError ? "OpenRouter's model list could not be read. " : "Suggestions: OpenRouter's free models that read images. ") +
          "Or paste any model slug from openrouter.ai (it must read images; paid models are charged to the key)."
        }
        placeholder="vendor/model:free"
        w={420}
        data={models.data ?? []}
        value={model}
        disabled={!editable}
        onChange={(v) => onModel(modelSlug(v))}
      />
      <Group align="flex-end">
        <PasswordInput
          label="API key"
          description={keyState.data?.key_set ? "A key is set; enter a new one to replace it" : "No key is set (openrouter.ai, Keys)"}
          w={420}
          value={key}
          disabled={!editable}
          onChange={(e) => setKey(e.currentTarget.value)}
          data-testid="openrouter-key"
        />
        {editable && (
          <Button variant="default" disabled={!key.trim()} onClick={() => saveKey(key.trim())}>
            Save key
          </Button>
        )}
        {editable && keyState.data?.key_set && (
          <Button variant="subtle" color="red" onClick={() => saveKey("")}>
            Remove key
          </Button>
        )}
      </Group>
    </>
  );
}

// The model asked at the OpenAI-compatible endpoint (part of the library
// settings form), and the endpoint's address and key (saved at once, in
// server.db; the key is never shown again).
function OpenAiSettings({ model, editable, onModel }: { model: string; editable: boolean; onModel: (m: string) => void }) {
  const queryClient = useQueryClient();
  const endpoint = useQuery({ queryKey: ["openai-endpoint"], queryFn: async () => unwrap(await api.GET("/api/ai/openai")) });
  const [url, setUrl] = useState<string | null>(null);
  const [key, setKey] = useState("");
  const shownUrl = url ?? endpoint.data?.url ?? "";
  const saveEndpoint = async (body: Schemas["OpenAiEndpoint"], message: string) => {
    try {
      const saved = unwrap(await api.PUT("/api/ai/openai", { body }));
      // The server forgets the key when the address moves to another server.
      const forgotten = body.key === undefined && endpoint.data?.key_set && !saved.key_set;
      queryClient.setQueryData(["openai-endpoint"], saved);
      queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      setUrl(null);
      setKey("");
      notifications.show(
        forgotten ? { color: "orange", message: "Endpoint saved. It is another server, so enter its API key: the old key was removed." } : { message },
      );
    } catch (err) {
      fail(err);
    }
  };
  return (
    <>
      <Autocomplete
        label="Model"
        description="The model's name at the endpoint; it must read images"
        placeholder="gemini-flash-lite-latest"
        w={420}
        data={OPENAI_MODELS}
        value={model}
        disabled={!editable}
        onChange={onModel}
      />
      <Autocomplete
        label="Endpoint"
        description="Base address of an OpenAI-compatible API (requests go to …/chat/completions). Empty: Google's, for Gemini"
        w={420}
        data={OPENAI_ENDPOINTS}
        value={shownUrl}
        disabled={!editable}
        onChange={setUrl}
        data-testid="openai-url"
      />
      <Group align="flex-end">
        <PasswordInput
          label="API key"
          description={endpoint.data?.key_set ? "A key is set; enter a new one to replace it" : "No key is set (for Gemini: aistudio.google.com, Get API key)"}
          w={420}
          value={key}
          disabled={!editable}
          onChange={(e) => setKey(e.currentTarget.value)}
          data-testid="openai-key"
        />
        {editable && (
          <Button
            variant="default"
            disabled={!key.trim() && url === null}
            onClick={() => saveEndpoint(key.trim() ? { url: shownUrl, key: key.trim() } : { url: shownUrl }, "Endpoint saved.")}
          >
            Save endpoint
          </Button>
        )}
        {editable && endpoint.data?.key_set && (
          <Button variant="subtle" color="red" onClick={() => saveEndpoint({ url: shownUrl, key: "" }, "API key removed.")}>
            Remove key
          </Button>
        )}
      </Group>
    </>
  );
}

const OPENAI_MODELS = ["gemini-flash-lite-latest", "gemini-flash-latest", "gpt-4.1-mini", "gpt-4o-mini"];
const OPENAI_ENDPOINTS = ["https://generativelanguage.googleapis.com/v1beta/openai", "https://api.openai.com/v1"];
