// Editing YAML text one block at a time. `config/mirrors.yaml` is hand-maintained, so
// parse-and-re-emit would lose its comments; this editor locates mapping keys
// by indentation and replaces only their lines. Callers always parse the
// result back (see `app/edit.ts`), so a mis-edit never reaches disk.

/** A line that opens a mapping key. */
interface KeyLine {
  index: number;
  indent: number;
  key: string;
  /** Text after the colon, trimmed. Empty for a block or null value. */
  value: string;
}

/** `valueEnd` leaves out the blank and comment lines that trail the block. */
interface Block {
  start: number;
  end: number;
  valueEnd: number;
}

type Found =
  | {line: KeyLine; block: Block; childIndent?: number}
  /** Where a missing key goes; `bare` is a parent whose `{}` must go first. */
  | {line?: undefined; insertAt: number; indent: number; bare?: KeyLine};

export class Editor {
  #lines: string[];
  readonly #trailingNewline: boolean;

  constructor(text: string) {
    const normalized = text.replaceAll('\r\n', '\n');
    this.#trailingNewline = normalized.endsWith('\n');
    this.#lines = normalized.replace(/\n+$/, '').split('\n');
  }

  finish(): string {
    const text = this.#lines.join('\n');
    return this.#trailingNewline && text !== '' ? `${text}\n` : text;
  }

  /** Whether every key of `path` exists. */
  has(path: string[]): boolean {
    try {
      return this.#find(path).line !== undefined;
    } catch {
      return false;
    }
  }

  /** Sets `path` to a single-line value, creating the key if needed. */
  setScalar(path: string[], scalar: string): void {
    const found = this.#find(path);
    if (found.line) {
      const {line, block} = found;
      this.#replace(block, [`${pad(line.indent)}${line.key}: ${scalar}`]);
    } else {
      this.#insert(found, [`${pad(found.indent)}${path.at(-1)}: ${scalar}`]);
    }
  }

  /** Sets `path` to a mapping with the given children (relative lines). */
  setMapping(path: string[], children: string[]): void {
    const found = this.#find(path);
    if (found.line) {
      const {line, block, childIndent} = found;
      this.#replace(block, mapping(line.key, line.indent, childIndent ?? line.indent + 2, children));
    } else {
      this.#insert(found, mapping(path.at(-1) ?? '', found.indent, found.indent + 2, children));
    }
  }

  /**
   * Removes `path` and everything under it. Trailing comments stay: they
   * introduce what comes next. A comment above that only repeats the key goes.
   */
  remove(path: string[]): void {
    const found = this.#find(path);
    if (!found.line) throw notFound(path);
    const {start, valueEnd} = found.block;
    const above = /^\s*#(.*)$/.exec(this.#lines[start - 1] ?? '');
    const from = above?.[1].trim() === path.at(-1) ? start - 1 : start;
    this.#lines.splice(from, valueEnd - from);
  }

  #find(path: string[]): Found {
    if (path.length === 0) throw new Error('cannot look up an empty path');
    let parent: KeyLine | undefined;
    let block: Block = {start: 0, end: this.#lines.length, valueEnd: this.#docEnd()};
    let indent = 0;
    for (const [depth, key] of path.entries()) {
      const line = this.#keyIn(parent ? parent.index + 1 : 0, block.end, indent, key);
      if (!line) {
        if (depth + 1 < path.length) throw notFound(path.slice(0, depth + 1));
        return parent ? this.#placementUnder(parent, block, key) : {insertAt: block.valueEnd, indent: 0};
      }
      block = this.#blockOf(line);
      indent = this.#childIndent(block) ?? line.indent + 2;
      parent = line;
    }
    return {line: parent as KeyLine, block, childIndent: this.#childIndent(block)};
  }

  #keyIn(from: number, to: number, indent: number, key: string): KeyLine | undefined {
    for (let index = from; index < to; index++) {
      const line = keyLine(this.#lines[index], index);
      if (line?.indent === indent && line.key === key) return line;
    }
    return undefined;
  }

  /** Where a missing key goes inside the mapping opened by `parent`. */
  #placementUnder(parent: KeyLine, block: Block, key: string): Found {
    const childIndent = this.#childIndent(block);
    if (childIndent !== undefined) return {insertAt: block.valueEnd, indent: childIndent};
    if (['', '{}', 'null', '~'].includes(parent.value)) {
      return {insertAt: parent.index + 1, indent: parent.indent + 2, bare: parent};
    }
    throw new Error(
      `\`${parent.key}\` holds \`${parent.value}\` rather than a mapping, so \`${key}\` cannot go under it`,
    );
  }

  /** The block of the key at `line`. */
  #blockOf(line: KeyLine): Block {
    let end = line.index + 1;
    for (; end < this.#lines.length; end++) {
      const candidate = this.#lines[end];
      if (isIgnorable(candidate)) continue;
      const indent = indentOf(candidate);
      // List items under a bare key may share the key's own column.
      const alignedItem = indent === line.indent && line.value === '' && /^-(?: |$)/.test(candidate.slice(indent));
      if (indent <= line.indent && !alignedItem) break;
    }
    let valueEnd = end;
    while (valueEnd > line.index + 1 && isIgnorable(this.#lines[valueEnd - 1])) valueEnd--;
    return {start: line.index, end, valueEnd};
  }

  /** Indentation of the children, when the first thing in the block is a key. */
  #childIndent(block: Block): number | undefined {
    for (let index = block.start + 1; index < block.end; index++) {
      if (!isIgnorable(this.#lines[index])) return keyLine(this.#lines[index], index)?.indent;
    }
    return undefined;
  }

  /** Index just past the last line that is neither blank nor a comment. */
  #docEnd(): number {
    return this.#lines.findLastIndex(line => !isIgnorable(line)) + 1;
  }

  #replace(block: Block, lines: string[]): void {
    this.#lines.splice(block.start, block.valueEnd - block.start, ...lines);
  }

  #insert({insertAt, bare}: {insertAt: number; bare?: KeyLine}, lines: string[]): void {
    if (bare) this.#lines[bare.index] = `${pad(bare.indent)}${bare.key}:`;
    this.#lines.splice(insertAt, 0, ...lines);
  }
}

function mapping(key: string, indent: number, childIndent: number, children: string[]): string[] {
  if (children.length === 0) return [`${pad(indent)}${key}: {}`];
  return [`${pad(indent)}${key}:`, ...children.map(child => (child === '' ? '' : pad(childIndent) + child))];
}

function pad(indent: number): string {
  return ' '.repeat(indent);
}

export function indentOf(line: string): number {
  return line.length - line.replace(/^ +/, '').length;
}

function isIgnorable(line: string): boolean {
  return /^\s*(?:#|$)/.test(line);
}

function notFound(path: string[]): Error {
  return new Error(`\`${path.join('.')}\` was not found`);
}

/** Recognizes `key:`, `key: value`, `"key":` and `'key':`; list items are not keys. */
function keyLine(line: string, index: number): KeyLine | undefined {
  if (isIgnorable(line)) return undefined;
  const indent = indentOf(line);
  const content = line.slice(indent);
  const match = /^(["'])(.*?)\1:(.*)$/.exec(content) ?? (/^["']/.test(content) ? null : /^()(.*?):((?: .*)?)$/.exec(content));
  if (!match) return undefined;
  const key = match[1] ? match[2] : match[2].trimEnd();
  if (key === '' || /^[-?#[\]{},&*!|>%@`]/.test(key)) return undefined;
  return {index, indent, key, value: match[3].trim()};
}
