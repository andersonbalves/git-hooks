// Line diffs for previews: the classic longest-common-subsequence diff, capped
// so huge inputs cannot exhaust memory.

/** The marker unified diffs use. */
export type DiffMarker = ' ' | '+' | '-';

export interface DiffLine {
  marker: DiffMarker;
  text: string;
}

const MAX_CELLS = 4_000_000;

function split(text: string): string[] {
  return text === '' ? [] : text.replace(/\n$/, '').split('\n');
}

/** Diffs two texts; within a changed run, removals come before additions. */
export function diffLines(before: string, after: string): DiffLine[] {
  const a = split(before);
  const b = split(after);
  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  if (a.length * b.length <= MAX_CELLS) {
    // `table[i][j]`: longest common subsequence of `a[i..]` and `b[j..]`.
    const table = Array.from({length: a.length + 1}, () => new Uint32Array(b.length + 1));
    for (let x = a.length - 1; x >= 0; x--) {
      for (let y = b.length - 1; y >= 0; y--) {
        table[x][y] = a[x] === b[y] ? table[x + 1][y + 1] + 1 : Math.max(table[x + 1][y], table[x][y + 1]);
      }
    }
    while (i < a.length && j < b.length) {
      if (a[i] === b[j]) {
        out.push({marker: ' ', text: a[i++]});
        j++;
      } else if (table[i + 1][j] >= table[i][j + 1]) {
        out.push({marker: '-', text: a[i++]});
      } else {
        out.push({marker: '+', text: b[j++]});
      }
    }
  }
  for (const text of a.slice(i)) out.push({marker: '-', text});
  for (const text of b.slice(j)) out.push({marker: '+', text});
  return out;
}
