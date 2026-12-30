// The AI tagger's hosted providers in the library settings: the model is part of that form, the API
// key is saved at once and never shown again.
import { Autocomplete, Button, Group, PasswordInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { fetchFreeVisionModels, modelSlug } from "./openrouter";
import { showError } from "../notify";

// The OpenRouter model (part of the library settings form) and its API key
// (saved at once, never shown again).
export function OpenRouterSettings({ model, editable, onModel }: { model: string; editable: boolean; onModel: (m: string) => void }) {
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
      showError(err);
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
export function OpenAiSettings({ model, editable, onModel }: { model: string; editable: boolean; onModel: (m: string) => void }) {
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
      showError(err);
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
