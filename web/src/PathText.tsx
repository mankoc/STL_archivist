// A path as its library's name and the folder inside it; the full path on hover.
import { Text, type TextProps } from "@mantine/core";

import { useShortPath } from "./paths";

export function PathText({ path, ...props }: { path: string | null | undefined } & TextProps) {
  const short = useShortPath();
  return (
    <Text title={path ?? undefined} style={{ overflowWrap: "anywhere" }} {...props}>
      {short(path)}
    </Text>
  );
}
