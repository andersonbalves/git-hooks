// Panes drawn cell by cell: every row is as wide as its pane, so an overlay
// covers what is below it, and long lines are cut where the border starts.
import {Box, Text} from 'ink';
import {createContext, useContext, useRef} from 'react';
import stringWidth from 'string-width';
import type {Color, Role, Theme} from '../theme.ts';

export interface Span {
  text: string;
  role?: Role;
  dim?: boolean;
}

export type Line = Span[];

export interface Area {
  left: number;
  top: number;
  width: number;
  height: number;
}

export const ThemeContext = createContext<Theme | undefined>(undefined);

export const span = (role: Role, text: string): Span => ({text, role});
export const dimmed = (text: string): Span => ({text, role: 'muted', dim: true});

/** The name Ink knows a theme color by. */
function inkColor(color: Color): string | undefined {
  if (color === undefined || color === 'reset') return undefined;
  const other: Record<string, string> = {gray: 'white', 'dark-gray': 'gray', white: 'whiteBright'};
  return other[color] ?? color.replace(/^light-(.*)/, '$1Bright');
}

const graphemes = new Intl.Segmenter();

/** The spans that fit in `width` cells. */
function clip(line: Line, width: number): {spans: Line; used: number} {
  const spans: Line = [];
  let used = 0;
  for (const span of line) {
    let text = '';
    for (const {segment} of graphemes.segment(span.text)) {
      const cells = stringWidth(segment);
      if (used + cells > width) return {spans: [...spans, {...span, text}], used};
      text += segment;
      used += cells;
    }
    spans.push({...span, text});
  }
  return {spans, used};
}

/** Breaks a line at spaces so that no row is wider than `width`. */
export function wrap(line: Line, width: number): Line[] {
  const rows: Line[] = [[]];
  let used = 0;
  for (const {text, ...style} of line) {
    for (const word of text.match(/\s+|\S+/g) ?? []) {
      let rest = word;
      if (used > 0 && used + stringWidth(rest) > width) {
        rows.push([]);
        used = 0;
        if (rest.trim() === '') continue;
      }
      for (; stringWidth(rest) > width; rest = rest.slice(width)) {
        rows[rows.length - 1].push({...style, text: rest.slice(0, width)});
        rows.push([]);
      }
      rows[rows.length - 1].push({...style, text: rest});
      used += stringWidth(rest);
    }
  }
  return rows;
}

/** One row of exactly `width` cells. */
export function Row({line, width, bg, selected}: {line: Line; width: number; bg?: Role; selected?: boolean}) {
  const theme = useContext(ThemeContext);
  const {spans, used} = clip(line, width);
  const background = theme?.colors[selected ? 'accent' : (bg ?? 'bg')];
  return (
    // Without colors the selected row still has to stand out.
    <Text wrap="truncate" backgroundColor={inkColor(background)} inverse={selected && background === undefined}>
      {[...spans, {text: ' '.repeat(width - used)} as Span].map(({text, role, dim}, index) => (
        <Text key={index} color={inkColor(role && theme?.colors[role])} dimColor={dim}>
          {text}
        </Text>
      ))}
    </Text>
  );
}

/** Right border of a pane, as a scrollbar over `length` rows. */
function scrollbar(height: number, length: number, position: number): string[] {
  const track = height - 2;
  if (length === 0 || track < 1) return [];
  const reach = length - 1 + height;
  const start = Math.min(Math.round((position * track) / reach), track - 1);
  const end = Math.round(((position + height) * track) / reach);
  const cells = Array.from({length: track}, (_, index) => (index >= start && index < Math.max(end, start + 1) ? '█' : '║'));
  return ['▲', ...cells, '▼'];
}

interface PaneProps {
  area: Area;
  title: string;
  lines: Line[];
  /** Drawn on top, with the focused border. */
  overlay?: boolean;
  /** Index of the highlighted line. */
  selected?: number;
  scroll?: {length: number; position: number};
}

/** A bordered pane; lines beyond its height are not drawn. */
export function Pane({area, title, lines, overlay, selected, scroll}: PaneProps) {
  const {width, height, ...position} = area;
  const inner = width - 2;
  const border: Role = overlay ? 'border_focus' : 'border';
  const heading = clip([span(overlay ? 'title' : 'header', title)], inner);
  const bar = scroll ? scrollbar(height, scroll.length, scroll.position) : [];
  const right = (row: number, fallback: string) =>
    bar[row] === undefined ? span(border, fallback) : span('scrollbar_thumb', bar[row]);
  return (
    <Box position="absolute" flexDirection="column" {...position}>
      <Row
        width={width}
        line={[span(border, '┌'), ...heading.spans, span(border, '─'.repeat(inner - heading.used)), right(0, '┐')]}
      />
      {Array.from({length: height - 2}, (_, index) => (
        <Box key={index}>
          <Row width={1} line={[span(border, '│')]} />
          <Row width={inner} line={lines[index] ?? []} selected={index === selected} />
          <Row width={1} line={[right(index + 1, '│')]} />
        </Box>
      ))}
      <Row
        width={width}
        line={[span(border, `└${'─'.repeat(inner)}`), right(height - 1, '┘')]}
      />
    </Box>
  );
}

interface ListPaneProps {
  area: Area;
  title: string;
  /** Kept in place above and below the lines that scroll. */
  header?: Line[];
  lines: Line[];
  footer?: Line[];
  /** The line kept on screen. */
  cursor: number;
  highlight?: boolean;
  overlay?: boolean;
  bar?: boolean;
}

/** A pane that scrolls just enough to keep its cursor on screen. */
export function ListPane({area, title, header = [], lines, footer = [], cursor, highlight = true, overlay, bar}: ListPaneProps) {
  const last = useRef(0);
  const height = Math.max(1, area.height - 2 - header.length - footer.length);
  const offset = Math.min(
    Math.max(Math.min(last.current, cursor), cursor + 1 - height),
    Math.max(0, lines.length - height),
  );
  last.current = offset;
  return (
    <Pane
      area={area}
      title={title}
      overlay={overlay}
      lines={[...header, ...lines.slice(offset, offset + height), ...footer]}
      selected={highlight && lines.length > 0 ? header.length + cursor - offset : undefined}
      scroll={bar ? {length: lines.length, position: offset} : undefined}
    />
  );
}
