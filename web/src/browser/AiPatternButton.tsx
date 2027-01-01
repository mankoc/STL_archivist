// "Infer with AI" beside a path pattern: an `ai_pattern` job reads the archive
// paths below a folder (crawls) or of some models (mass edit) and proposes a
// pattern, which replaces the field.
import { Button, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useState } from "react";

import { canManage, useUser } from "../auth/user";
import { showError } from "../notify";
import { jobResultQuery, JOBS_QUERY, postJob } from "../jobs/queries";

export function AiPatternButton({ folder, ids, onPattern }: { folder?: string; ids?: number[]; onPattern: (pattern: string) => void }) {
  const [jobId, setJobId] = useState<number | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const jobs = useQuery({ ...JOBS_QUERY, enabled: jobId != null });
  const job = (jobs.data ?? []).find((j) => j.id === jobId);
  const detail = useQuery({
    ...jobResultQuery(jobId),
    enabled: job?.state === "done",
  });
  useEffect(() => {
    if (job?.state === "failed" || job?.state === "cancelled") {
      notifications.show({ color: "red", title: "Infer pattern", message: job.message ?? job.state });
      setJobId(null);
    }
  }, [job?.state, job?.message]);
  // Once per result: a new `onPattern` from the parent does not apply it again.
  const applyPattern = useEffectEvent((pattern: string) => onPattern(pattern));
  useEffect(() => {
    const r = detail.data?.result;
    if (r?.type !== "ai_pattern") return;
    applyPattern(r.pattern);
    setNote(`Reads ${r.fits} of ${r.sampled} sampled archive paths. Check the sample below.`);
    setJobId(null);
  }, [detail.data]);
  const manage = canManage(useUser());
  const ask = async () => {
    setNote(null);
    try {
      setJobId((await postJob(ids ? { kind: "ai_pattern", ids } : { kind: "ai_pattern", folder: folder ?? "" })).id);
    } catch (err) {
      showError(err, "Infer pattern");
    }
  };
  if (!manage) return null;
  return (
    <>
      <Button size="xs" variant="light" onClick={ask} loading={jobId != null} style={{ alignSelf: "flex-start" }} data-testid="ai-pattern"
        title="Ask the AI model for a pattern from the archive paths and the library's known names">
        Infer with AI
      </Button>
      {note && <Text size="xs" c="dimmed">{note}</Text>}
    </>
  );
}
