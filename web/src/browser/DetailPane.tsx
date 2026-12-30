// The selected model: a header (cover, title, status), one row of actions on its
// archive, and three tabs: its images (editors drag them into order; the first, or
// one chosen with right-click > Set as cover, is the cover), its details, and the files in the archive.
// The edge above the tabs moves up and down. Each part is a component of its own (Detail*.tsx).
import { Alert, Anchor, Badge, Button, Center, Group, Image, Loader, Stack, Tabs, Text, Title, UnstyledButton } from "@mantine/core";
import { useEffect, useState } from "react";
import { IconAlertTriangle, IconCheck, IconEdit, IconListCheck } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { hasRole, useUser } from "../auth/user";
import { archiveFilesQuery, FileList } from "./ArchiveInfo";
import { MarkFileItem, useRemovable } from "./MarkFileItem";
import { markChecked } from "./marks";
import { type Fields, loadTab, saveTab, type Tab } from "./detail";
import { ImageViewer, type ViewerImage } from "./ImageViewer";
import { baseName } from "../format";
import { ModelViewer } from "../viewer/ModelViewer";
import { DetailActions } from "./DetailActions";
import { DetailFacts } from "./DetailFacts";
import { DetailImages, uploadImages } from "./DetailImages";
import { DetailPrinting } from "./DetailPrinting";
import { DetailSplit } from "./DetailSplit";
import { presupportedStl } from "./notPresupported";
import { PointerMenu } from "./PointerMenu";
import { toggleFiles } from "./removeFiles";
import { WARNING_LABELS, warningLines } from "./warnings";
import classes from "./DetailPane.module.css";

const NONE: ReadonlySet<string> = new Set();

/** `viewRequest`: raised to open the model viewer (the V key). */
export function DetailPane({ id, onEdit, viewRequest = 0 }: { id: number | null; onEdit: (id: number) => void; viewRequest?: number }) {
  const user = useUser();
  const editor = hasRole(user, "editor");
  // The image open in the full-size viewer (an index into the shown images).
  const [viewing, setViewing] = useState<number | null>(null);
  // The model viewer, open on a file (null: the archive's first).
  const [modelView, setModelView] = useState<{ file: string | null } | null>(null);
  const [tab, setTabState] = useState<Tab>(loadTab);
  const setTab = (t: Tab) => {
    setTabState(t);
    saveTab(t);
    setShowFile(null);
  };
  // The files of model `id`'s archive ticked for removal, in the Files tab or by their thumbnails.
  const [ticks, setTicks] = useState<{ id: number | null; names: ReadonlySet<string> }>({ id: null, names: NONE });
  const ticked = ticks.id === id ? ticks.names : NONE;
  // The file the Files tab scrolls to: one just marked.
  const [showFile, setShowFile] = useState<string | null>(null);
  const [coverMenu, setCoverMenu] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => {
    setViewing(null);
    setModelView(null);
    setShowFile(null);
    setCoverMenu(null);
  }, [id]);
  useEffect(() => {
    if (viewRequest > 0) setModelView({ file: null });
  }, [viewRequest]);
  const queryClient = useQueryClient();
  const refresh = async () => {
    await reloadAfterWrite(queryClient, ["model", "rows", "editor"]);
  };
  const detail = useQuery({
    queryKey: ["model", id],
    queryFn: async () => unwrap(await api.GET("/api/models/{id}", { params: { path: { id: id! } } })),
    enabled: id != null,
  });
  const removable = useRemovable(detail.data?.fields.is_missing === 1);
  const warnings = warningLines(detail.data?.fields.warning as string | null | undefined);
  // The files behind the presupport warning, for the button that ticks them.
  const files = useQuery({ ...archiveFilesQuery(id ?? 0), enabled: id != null && removable && warnings.includes(WARNING_LABELS.presupported) });
  if (id == null) {
    return (
      <Center h="100%" p="md">
        <Text c="dimmed" size="sm">
          Select a model to see its details.
        </Text>
      </Center>
    );
  }
  if (detail.isPending) {
    return (
      <Center h="100%">
        <Loader size="sm" />
      </Center>
    );
  }
  if (detail.isError) {
    return (
      <Center h="100%" p="md">
        <Text c="red" size="sm">
          {detail.error.message}
        </Text>
      </Center>
    );
  }
  const d = detail.data;
  const viewable: ViewerImage[] = d.images.flatMap((i) => (i.thumbnail ? [{ id: i.id, thumbnail: i.thumbnail }] : []));
  const f = d.fields as Fields;
  const path = (f.archive_path as string | null) ?? "";
  const title = (f.title as string) || baseName(path);
  const missing = f.is_missing === 1;
  const presupported = removable && warnings.includes(WARNING_LABELS.presupported) ? presupportedStl(files.data ?? []) : [];
  const fileCount = typeof f.file_count === "number" ? f.file_count : 0;
  const cover = viewable[0];
  const local = d.client_path ?? null;
  const coverFile = d.images.find((i) => i.id === cover?.id)?.archive_file ?? null;
  // Tick the file a thumbnail was made from and show it in the Files tab; or take the tick away.
  const markFile = (file: string) => {
    setTicks({ id, names: toggleFiles(ticked, [file]) });
    if (ticked.has(file)) return;
    setTab("files");
    setShowFile(file);
  };
  // Tick the presupported .stl files, beside those ticked already, and show them in the Files tab.
  const tickPresupported = () => {
    setTicks({ id, names: new Set([...ticked, ...presupported]) });
    setTab("files");
    setShowFile(presupported[0]);
  };
  const openImage = (imageId: number) => setViewing(viewable.findIndex((v) => v.id === imageId));
  const top = (
    <Stack gap="sm" p="sm">
      {cover && (
        <UnstyledButton
          onClick={() => openImage(cover.id)}
          onContextMenu={
            removable
              ? (e) => {
                  e.preventDefault();
                  setCoverMenu({ x: e.clientX, y: e.clientY });
                }
              : undefined
          }
          className={classes.cover}
          aria-label="View the cover image"
          data-testid="detail-cover"
        >
          <Image src={cover.thumbnail} radius="md" alt="" />
        </UnstyledButton>
      )}
      <Group justify="space-between" wrap="nowrap" align="flex-start">
        <Title order={4}>{title}</Title>
        {editor && (
          <Button size="xs" variant="light" leftSection={<IconEdit size={14} />} onClick={() => onEdit(id)} style={{ flexShrink: 0 }}>
            Edit
          </Button>
        )}
      </Group>
      {missing && (
        <Badge color="red" variant="light" tt="none">
          Archive missing
        </Badge>
      )}
      {f.needs_check === 1 && (
        <Alert color="blue" variant="light" p="xs" icon={<IconListCheck size={16} />} data-testid="detail-to-check">
          <Group justify="space-between" wrap="nowrap" gap="xs">
            <Text size="xs" style={{ flex: 1, minWidth: 0 }}>
              To check: added by a crawl, not marked checked yet.
            </Text>
            {editor && (
              <Button size="compact-xs" variant="light" leftSection={<IconCheck size={12} />} style={{ flexShrink: 0 }} onClick={() => void markChecked(queryClient, [id])} data-testid="detail-checked">
                Checked
              </Button>
            )}
          </Group>
        </Alert>
      )}
      <DetailActions id={id} path={path} local={local} missing={missing} onView={() => setModelView({ file: null })} />
      <DetailPrinting id={id} fields={f} editor={editor} />
      {warnings.length > 0 && (
        <Alert color="orange" variant="light" p="xs" icon={<IconAlertTriangle size={16} />} data-testid="detail-warnings">
          <Stack gap={2}>
            {warnings.map((w) => (
              <Text key={w} size="xs">
                {w}
              </Text>
            ))}
            {tab !== "files" && (
              <Anchor component="button" size="xs" ta="left" onClick={() => setTab("files")}>
                Show the files concerned
              </Anchor>
            )}
            {presupported.length > 0 && (
              <Button size="compact-xs" variant="light" color="orange" mt={4} leftSection={<IconListCheck size={12} />} style={{ alignSelf: "flex-start" }} onClick={tickPresupported} data-testid="tick-presupported">
                Select {presupported.length === 1 ? "the presupported STL file" : `the ${presupported.length} presupported STL files`}
              </Button>
            )}
          </Stack>
        </Alert>
      )}
    </Stack>
  );
  return (
    <DetailSplit top={top}>
      <Tabs value={tab} onChange={(t) => t && setTab(t as Tab)} keepMounted={false} className={classes.tabs}>
        <Tabs.List>
          <Tabs.Tab value="images">Images{viewable.length ? ` ${viewable.length}` : ""}</Tabs.Tab>
          <Tabs.Tab value="details">Details</Tabs.Tab>
          <Tabs.Tab value="files" leftSection={warnings.length ? <IconAlertTriangle size={14} color="var(--mantine-color-orange-text)" /> : undefined}>
            Files{fileCount ? ` ${fileCount}` : ""}
          </Tabs.Tab>
        </Tabs.List>
        <Tabs.Panel value="images" p="sm" className={classes.panel}>
          <DetailImages key={id} id={id} images={d.images} editor={editor} marked={ticked} onMark={removable ? markFile : null} onOpen={openImage} onChanged={refresh} />
        </Tabs.Panel>
        <Tabs.Panel value="details" p="sm" className={classes.panel}>
          <DetailFacts fields={f} path={path} />
        </Tabs.Panel>
        <Tabs.Panel value="files" p="sm" className={classes.panel}>
          <FileList id={id} archive={baseName(path)} missing={missing} warned={warnings.length > 0} ticked={ticked} onTick={(names) => setTicks({ id, names })} show={showFile} onView={(file) => setModelView({ file })} />
        </Tabs.Panel>
      </Tabs>
      <PointerMenu at={coverMenu} onClose={() => setCoverMenu(null)} testId="cover-menu">
        <MarkFileItem file={coverFile} marked={coverFile != null && ticked.has(coverFile)} onMark={markFile} />
      </PointerMenu>
      <ImageViewer images={viewable} index={viewing} onIndex={setViewing} onClose={() => setViewing(null)} />
      {modelView && (
        <ModelViewer
          id={id}
          title={title}
          file={modelView.file}
          clientPath={local}
          onAddImage={
            editor
              ? async (image) => {
                  const r = await uploadImages(id, [image], true);
                  if (r.failed.length) throw new Error("The server could not read the view as an image.");
                  await refresh();
                }
              : null
          }
          onClose={() => setModelView(null)}
        />
      )}
    </DetailSplit>
  );
}
