// The details' Images tab: the model's images. Editors drag them into order (the first, or one
// chosen with right-click > Set as cover, is the cover), remove them and drop new ones.
// Administrators can mark the file an image was made from, to remove it from the archive.
import { ActionIcon, Box, Group, Image, Menu, SimpleGrid, Stack, Text, UnstyledButton } from "@mantine/core";
import { useState } from "react";
import { Dropzone, IMAGE_MIME_TYPE } from "@mantine/dropzone";
import { notifications } from "@mantine/notifications";
import { IconPhotoPlus, IconPhotoStar, IconTrash } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";

import { api, postForm, type Schemas, unwrap } from "../api/client";
import { moveImage, orderedImages } from "./detail";
import { MarkFileItem } from "./MarkFileItem";
import { PointerMenu } from "./PointerMenu";
import classes from "./DetailPane.module.css";
import { showError } from "../notify";

/** Upload images to a model (multipart; the server makes the thumbnails, at the view capture size for `view`). */
export async function uploadImages(id: number, files: File[], view = false): Promise<Schemas["AddedImages"]> {
  const form = new FormData();
  for (const f of files) form.append("file", f, f.name);
  return postForm(`/api/models/${id}/images${view ? "?view=true" : ""}`, form);
}

/** `onOpen`: an image is clicked. `onChanged`: images were added, removed or reordered. `marked`: the archive's files ticked for removal; `onMark` ticks or unticks one (null: not allowed). */
export function DetailImages({ id, images, editor, marked, onMark, onOpen, onChanged }: {
  id: number;
  images: Schemas["ModelDetail"]["images"];
  editor: boolean;
  marked: ReadonlySet<string>;
  onMark: ((file: string) => void) | null;
  onOpen: (imageId: number) => void;
  onChanged: () => Promise<void>;
}) {
  const queryClient = useQueryClient();
  // The image being dragged to a new place, and an image's right-click menu.
  const [dragged, setDragged] = useState<number | null>(null);
  const [imageMenu, setImageMenu] = useState<{ x: number; y: number; id: number } | null>(null);
  const menuFile = images.find((i) => i.id === imageMenu?.id)?.archive_file ?? null;
  const isMarked = (file: string | null | undefined) => onMark != null && file != null && marked.has(file);
  const imageIds = images.map((i) => i.id);
  // Save a new order of the images (the first is the cover).
  // Shown at once, so that a second drag starts from the new order (not the one before the save).
  const orderImages = async (ids: number[]) => {
    queryClient.setQueryData<Schemas["ModelDetail"]>(["model", id], (old) => old && { ...old, images: orderedImages(old.images, ids) });
    try {
      unwrap(await api.PUT("/api/models/{id}/images/order", { params: { path: { id } }, body: { ids } }));
    } catch (err) {
      showError(err);
    }
    await onChanged();
  };
  return (
    <Stack gap="sm">
      {images.some((i) => i.thumbnail) ? (
        <SimpleGrid cols={2} spacing="xs">
          {images.map((img) =>
            img.thumbnail ? (
              <Box
                key={img.id}
                className={classes.thumb}
                data-dragged={dragged === img.id || undefined}
                data-marked={isMarked(img.archive_file) || undefined}
                draggable={editor}
                onDragStart={editor ? () => setDragged(img.id) : undefined}
                onDragEnd={() => setDragged(null)}
                onDragOver={(e) => dragged != null && e.preventDefault()}
                onDrop={(e) => {
                  if (dragged == null) return;
                  e.preventDefault();
                  const ids = moveImage(imageIds, dragged, img.id);
                  setDragged(null);
                  if (ids !== imageIds) void orderImages(ids);
                }}
                onContextMenu={
                  editor
                    ? (e) => {
                        e.preventDefault();
                        setImageMenu({ x: e.clientX, y: e.clientY, id: img.id });
                      }
                    : undefined
                }
              >
                <UnstyledButton onClick={() => onOpen(img.id)} display="block" style={{ cursor: "zoom-in" }} data-testid="detail-image">
                  <Image src={img.thumbnail} radius="md" alt="" loading="lazy" />
                </UnstyledButton>
                {editor && (
                  <ActionIcon
                    className={classes.remove}
                    color="red"
                    variant="filled"
                    size="sm"
                    aria-label="Remove image"
                    onClick={async () => {
                      try {
                        unwrap(await api.DELETE("/api/images/{id}", { params: { path: { id: img.id } } }));
                        await onChanged();
                      } catch (err) {
                        showError(err);
                      }
                    }}
                  >
                    <IconTrash size={14} />
                  </ActionIcon>
                )}
              </Box>
            ) : null,
          )}
        </SimpleGrid>
      ) : (
        <Text size="sm" c="dimmed">
          No images.
        </Text>
      )}
      {editor && (
        <Dropzone
          accept={[...IMAGE_MIME_TYPE, "image/tiff"]}
          onDrop={async (files) => {
            try {
              const r = await uploadImages(id, files);
              if (r.failed.length) notifications.show({ color: "yellow", message: `Not images: ${r.failed.join(", ")}` });
              await onChanged();
            } catch (err) {
              showError(err);
            }
          }}
          p="sm"
          data-testid="image-drop"
        >
          <Group gap="xs" justify="center" style={{ pointerEvents: "none" }}>
            <IconPhotoPlus size={18} />
            <Text size="sm" c="dimmed">
              Drop images here, or click to add
            </Text>
          </Group>
        </Dropzone>
      )}
      <PointerMenu at={imageMenu} onClose={() => setImageMenu(null)} testId="image-menu">
        <Menu.Item
          leftSection={<IconPhotoStar size={14} />}
          disabled={imageMenu?.id === imageIds[0]}
          onClick={() => imageMenu && void orderImages(moveImage(imageIds, imageMenu.id, imageIds[0]))}
        >
          Set as cover
        </Menu.Item>
        {onMark && <MarkFileItem file={menuFile} marked={isMarked(menuFile)} onMark={onMark} />}
      </PointerMenu>
    </Stack>
  );
}
