// The filter pane: one collapsible section per facet, as in the desktop app.
// A value cycles include (+) → exclude (−) → off; an open section chooses
// "any", "has a value" or "has none" above its values. A section with an
// active filter has its title in the accent colour. A row with children
// (a folder, a year, a collection) opens on a click and filters on a
// double-click or a click on its mark. Long lists are grouped by first letter.
// Counts are scoped by the other sections while a filter is active.
import { ActionIcon, Box, Group, SegmentedControl, Text, TextInput, UnstyledButton } from "@mantine/core";
import { IconChevronDown, IconChevronRight } from "@tabler/icons-react";
import { type MouseEvent, type ReactNode, useEffect, useRef, useState } from "react";

import { setGroup } from "./chips";
import {
  countOf,
  cycleGroup,
  cycleValue,
  type FilterSpec,
  type FilterTree,
  type FilterValue,
  groupByLetter,
  groupCount,
  groupMarkOf,
  markOf,
  markOfGroup,
  sumCounts,
  VALUE_GROUPS,
} from "./filters";
import { FolderTree } from "./FolderTree";
import { stars } from "./printing";
import { ValueRow } from "./ValueRow";
import { TOP, type Trail } from "../treeTrails";
import { warningCodes, warningLabel } from "./warnings";
import classes from "./FilterPane.module.css";

interface Props {
  tree: FilterTree;
  spec: FilterSpec;
  onChange: (spec: FilterSpec) => void;
  /** A folder of the Path section was right-clicked (none: the browser's own menu). */
  onFolderMenu?: (folder: string, e: MouseEvent) => void;
}

/** Open a section and bring it into view (a filter chip was clicked); `n` changes each time. */
export interface OpenRequest {
  section: string;
  n: number;
}

/** Sections with more values than this get their own search box, and their list letter groups. */
const SEARCH_FROM = 15;

function Section(props: {
  title: string;
  group?: string;
  /** The section's name for chips and requests (its group, else this). */
  name?: string;
  active: Set<string>;
  openRequest?: OpenRequest | null;
  spec: FilterSpec;
  tree: FilterTree;
  onChange: (s: FilterSpec) => void;
  count?: number;
  children: (search: string) => ReactNode;
  searchable?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const name = props.group ?? props.name ?? props.title;
  const request = props.openRequest;
  useEffect(() => {
    if (request?.section !== name) return;
    setOpen(true);
    ref.current?.scrollIntoView({ block: "nearest" });
  }, [request, name]);
  const mark = props.group ? groupMarkOf(props.spec, props.group) : undefined;
  const count = props.group ? groupCount(props.tree, props.group) : props.count;
  const active = props.active.has(name);
  return (
    <Box className={classes.section} ref={ref} data-section={name}>
      <Group gap={4} wrap="nowrap" className={classes.sectionHeader}>
        <ActionIcon variant="subtle" size="sm" onClick={() => setOpen(!open)} aria-label={open ? `Collapse ${props.title}` : `Expand ${props.title}`}>
          {open ? <IconChevronDown size={16} /> : <IconChevronRight size={16} />}
        </ActionIcon>
        <UnstyledButton onClick={() => setOpen(!open)} flex={1}>
          <Text size="sm" fw={active ? 700 : 500} c={active ? "var(--mantine-primary-color-light-color)" : undefined}>
            {props.title}
            {count !== undefined && (
              <Text span size="xs" c="dimmed">
                {" "}
                ({count})
              </Text>
            )}
          </Text>
        </UnstyledButton>
      </Group>
      {open && (
        <Box pb={4}>
          {props.group && VALUE_GROUPS.has(props.group) && (
            <SegmentedControl
              size="xs"
              fullWidth
              mx={8}
              mb={6}
              value={mark ?? "any"}
              onChange={(v) => props.onChange(setGroup(props.spec, props.group!, v === "any" ? undefined : (v as "has" | "no")))}
              data={[
                { value: "any", label: "Any" },
                { value: "has", label: "Has a value" },
                { value: "no", label: "None" },
              ]}
              aria-label={`${props.title}: any, has a value, or none`}
              data-testid="section-has-value"
            />
          )}
          {props.searchable && (
            <TextInput
              size="xs"
              mx={8}
              mb={4}
              placeholder="Filter values"
              value={search}
              onChange={(e) => setSearch(e.currentTarget.value)}
            />
          )}
          {props.children(search.toLowerCase())}
        </Box>
      )}
    </Box>
  );
}

function matches(label: string, search: string) {
  return !search || label.toLowerCase().includes(search);
}

/** A long list under a row per first letter; a short one as it is. A letter holding
 * a filtered value starts open, so that no filter hides in a closed group. */
function Letters<T>(props: {
  items: T[];
  name: (item: T) => string;
  count: (item: T) => number | undefined;
  marked: (item: T) => boolean;
  searching: boolean;
  render: (item: T, trail: Trail) => ReactNode;
}) {
  const { items, name, count, marked, searching, render } = props;
  const [open, setOpen] = useState<Record<string, boolean>>({});
  if (items.length <= SEARCH_FROM) return <>{items.map((item) => render(item, TOP))}</>;
  return (
    <>
      {groupByLetter(items, name).map((group) => {
        const shown = searching || (open[group.letter] ?? group.items.some(marked));
        return (
          <Box key={group.letter}>
            <ValueRow
              label={group.letter}
              count={sumCounts(group.items.map(count))}
              mark={undefined}
              expand={{ open: shown, onToggle: () => setOpen({ ...open, [group.letter]: !shown }) }}
            />
            {shown && group.items.map((item, i) => render(item, [i < group.items.length - 1]))}
          </Box>
        );
      })}
    </>
  );
}

export function FilterPane({ tree, spec, onChange, onFolderMenu, active, openRequest }: Props & { active: Set<string>; openRequest?: OpenRequest | null }) {
  const value = (facet: string, v: FilterValue, label: string, kind: string, countKey: string, trail = TOP) => (
    <ValueRow
      key={`${facet}:${JSON.stringify(v)}`}
      label={label}
      count={countOf(tree, kind, countKey)}
      mark={markOf(spec, facet, v)}
      onClick={() => onChange(cycleValue(spec, facet, v))}
      trail={trail}
    />
  );
  const texts = (facet: string, list: string[], search: string) =>
    list.filter((t) => matches(t, search)).map((t) => value(facet, t, t, facet, t));
  const named = (facet: string, list: FilterTree["sculptors"], search: string) =>
    list.filter((n) => matches(n.name, search)).map((n) => value(facet, n.id, n.name, facet, String(n.id)));
  const lettered = (facet: string, list: string[], search: string) => (
    <Letters
      items={list.filter((t) => matches(t, search))}
      name={(t) => t}
      count={(t) => countOf(tree, facet, t)}
      marked={(t) => markOf(spec, facet, t) !== undefined}
      searching={!!search}
      render={(t, trail) => value(facet, t, t, facet, t, trail)}
    />
  );
  const letteredNames = (facet: string, list: FilterTree["sculptors"], search: string) => (
    <Letters
      items={list.filter((n) => matches(n.name, search))}
      name={(n) => n.name}
      count={(n) => countOf(tree, facet, String(n.id))}
      marked={(n) => markOf(spec, facet, n.id) !== undefined}
      searching={!!search}
      render={(n, trail) => value(facet, n.id, n.name, facet, String(n.id), trail)}
    />
  );
  const common = { spec, tree, onChange, active, openRequest };

  return (
    <div className={classes.pane}>
      <div>
        {tree.libraries.length > 1 && (
          <Section title="Library" group="library" {...common} searchable={tree.libraries.length > SEARCH_FROM}>
            {(s) => named("library", tree.libraries, s)}
          </Section>
        )}
        <Section title="Creators" group="creator" {...common} searchable={tree.creators.length > SEARCH_FROM}>
          {(s) => lettered("creator", tree.creators, s)}
        </Section>
        <Section title="Tags" group="tag" {...common} searchable={tree.tags.length > SEARCH_FROM}>
          {(s) => lettered("tag", tree.tags, s)}
        </Section>
        <Section title="Type" group="source" {...common}>
          {(s) => texts("source", tree.sources, s)}
        </Section>
        <Section title="Date" group="date" {...common}>
          {() => <Dates tree={tree} spec={spec} onChange={onChange} />}
        </Section>
        <Section title="Sculptor" group="sculptor" {...common} searchable={tree.sculptors.length > SEARCH_FROM}>
          {(s) => letteredNames("sculptor", tree.sculptors, s)}
        </Section>
        <Section title="Collection" group="collection" {...common} searchable={tree.collections.length > SEARCH_FROM}>
          {(s) => <Collections tree={tree} spec={spec} onChange={onChange} search={s} />}
        </Section>
        <Section title="Category" group="category" {...common}>
          {(s) => named("category", tree.categories, s)}
        </Section>
        <Section title="Release" group="release" {...common} searchable={tree.releases.length > SEARCH_FROM}>
          {(s) => letteredNames("release", tree.releases, s)}
        </Section>
        <Section title="Scale" group="scale" {...common}>
          {(s) => named("scale", tree.scales, s)}
        </Section>
        <Section title="Presupports" group="presupports" {...common}>
          {(s) => texts("presupports", tree.presupports, s)}
        </Section>
        <Section title="Rating" group="rating" {...common}>
          {() => [5, 4, 3, 2, 1].map((n) => value("rating", n, stars(n), "rating", String(n)))}
        </Section>
        <Section title="Printing" name="printing" {...common} count={groupCount(tree, "print")}>
          {() =>
            [
              { group: "print", label: "In the print queue" },
              { group: "printed", label: "Printed" },
            ].map((m) => (
              <ValueRow
                key={m.group}
                label={m.label}
                count={groupCount(tree, m.group)}
                mark={markOfGroup(spec, m.group)}
                onClick={() => onChange(cycleGroup(spec, m.group))}
              />
            ))
          }
        </Section>
        <Section title="Warnings" group="warning" {...common}>
          {(s) =>
            warningCodes(Object.keys(tree.counts.warning ?? {}))
              .filter((c) => matches(warningLabel(c), s))
              .map((c) => value("warning", c, warningLabel(c), "warning", c))}
        </Section>
        <Section title="File Type" name="filetype" {...common}>
          {(s) => texts("filetype", tree.filetypes, s)}
        </Section>
        <Section title="Path" group="path" {...common} searchable={tree.folders.reduce((n, l) => n + l.names.length, 0) > SEARCH_FROM}>
          {(s) => <FolderTree tree={tree} spec={spec} onChange={onChange} onFolderMenu={onFolderMenu} search={s} />}
        </Section>
      </div>
    </div>
  );
}

function Dates({ tree, spec, onChange }: Omit<Props, never>) {
  const [open, setOpen] = useState<Record<number, boolean>>({});
  const years = new Map<number, (number | null | undefined)[]>();
  for (const d of tree.dates) {
    const months = years.get(d.year) ?? [];
    if (d.month != null) months.push(d.month);
    years.set(d.year, months);
  }
  const pad = (m: number) => String(m).padStart(2, "0");
  return (
    <>
      {[...years.entries()].map(([year, months]) => (
        <Box key={year}>
          <ValueRow
            label={String(year)}
            count={countOf(tree, "date_year", String(year))}
            mark={markOf(spec, "date", { year })}
            onClick={() => onChange(cycleValue(spec, "date", { year }))}
            expand={months.length ? { open: !!open[year], onToggle: () => setOpen({ ...open, [year]: !open[year] }) } : undefined}
          />
          {open[year] &&
            (months as number[]).map((m, i) => (
              <ValueRow
                key={m}
                label={`${year}-${pad(m)}`}
                count={countOf(tree, "date_month", `${year}-${pad(m)}`)}
                mark={markOf(spec, "date", { year, month: m })}
                onClick={() => onChange(cycleValue(spec, "date", { year, month: m }))}
                trail={[i < months.length - 1]}
              />
            ))}
        </Box>
      ))}
    </>
  );
}

function Collections({ tree, spec, onChange, search }: Props & { search: string }) {
  const [open, setOpen] = useState<Record<number, boolean>>({});
  const subs = new Map(tree.subcollections.map((c) => [c.id, c.subcollections]));
  type Collection = FilterTree["collections"][number];
  const row = (c: Collection, trail: Trail) => {
    const children = subs.get(c.id) ?? [];
    return (
      <Box key={c.id}>
        <ValueRow
          label={c.name}
          count={countOf(tree, "collection", String(c.id))}
          mark={markOf(spec, "collection", c.id)}
          onClick={() => onChange(cycleValue(spec, "collection", c.id))}
          trail={trail}
          expand={children.length ? { open: !!open[c.id] || !!search, onToggle: () => setOpen({ ...open, [c.id]: !open[c.id] }) } : undefined}
        />
        {(open[c.id] || !!search) &&
          children
            .filter((s) => matches(s.name, search) || matches(c.name, search))
            .map((s, i, shown) => (
              <ValueRow
                key={s.id}
                label={s.name}
                count={countOf(tree, "subcollection", String(s.id))}
                mark={markOf(spec, "subcollection", s.id)}
                onClick={() => onChange(cycleValue(spec, "subcollection", s.id))}
                trail={[...trail, i < shown.length - 1]}
              />
            ))}
      </Box>
    );
  };
  return (
    <Letters
      items={tree.collections.filter((c) => matches(c.name, search) || (subs.get(c.id) ?? []).some((s) => matches(s.name, search)))}
      name={(c) => c.name}
      count={(c) => countOf(tree, "collection", String(c.id))}
      marked={(c) => markOf(spec, "collection", c.id) !== undefined || (subs.get(c.id) ?? []).some((s) => markOf(spec, "subcollection", s.id) !== undefined)}
      searching={!!search}
      render={row}
    />
  );
}
