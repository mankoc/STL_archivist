// Signing in, and creating the first administrator on a new server.
import { Alert, Button, Center, Code, Paper, PasswordInput, Stack, Text, TextInput, Title } from "@mantine/core";
import { useQueryClient } from "@tanstack/react-query";
import { type FormEvent, type ReactNode, useState } from "react";

import { api, ApiError, unwrap } from "../api/client";

function Form(props: { title: string; intro?: ReactNode; passwordHint?: string; submit: string; onSubmit: (name: string, password: string) => Promise<void> }) {
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await props.onSubmit(name, password);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Center h="100vh" p="md">
      <Paper withBorder p="lg" w={360} component="form" onSubmit={submit}>
        <Stack>
          <Title order={3}>{props.title}</Title>
          {props.intro && (
            <Text size="sm" c="dimmed">
              {props.intro}
            </Text>
          )}
          <TextInput label="Name" value={name} onChange={(e) => setName(e.currentTarget.value)} required autoFocus />
          <PasswordInput label="Password" value={password} onChange={(e) => setPassword(e.currentTarget.value)} description={props.passwordHint} required />
          {error && (
            <Alert color="red" variant="light">
              {error}
            </Alert>
          )}
          <Button type="submit" loading={busy}>
            {props.submit}
          </Button>
        </Stack>
      </Paper>
    </Center>
  );
}

/** Sign in. */
export function LoginScreen() {
  const queryClient = useQueryClient();
  return (
    <Form
      title="StlArchivist"
      submit="Sign in"
      onSubmit={async (name, password) => {
        unwrap(await api.POST("/api/auth/login", { body: { name, password } }));
        await queryClient.invalidateQueries({ queryKey: ["auth"] });
      }}
    />
  );
}

/** The first start: create the administrator. */
export function SetupScreen() {
  const queryClient = useQueryClient();
  return (
    <Form
      title="Welcome to StlArchivist"
      intro={
        <>
          Create the administrator account. This works only on the server's own machine, at localhost or 127.0.0.1;
          elsewhere, run{" "}
          <Code>stl-server create-admin</Code> there.
        </>
      }
      passwordHint="At least 8 characters"
      submit="Create administrator"
      onSubmit={async (name, password) => {
        try {
          unwrap(await api.POST("/api/auth/setup", { body: { name, password } }));
        } catch (e) {
          if (e instanceof ApiError && e.status === 403) {
            throw new Error("Setup is only possible on the server's own machine, at http://localhost or http://127.0.0.1 (or with stl-server create-admin).");
          }
          throw e;
        }
        await queryClient.invalidateQueries({ queryKey: ["auth"] });
      }}
    />
  );
}
