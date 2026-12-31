import type {Change} from '../infra/write.ts';

export interface DiffLine {
  /** `@` marks a gap. */
  marker: '+' | '-' | ' ' | '@';
  text: string;
}

const CONTEXT = 2;

/** What changes in one file, with a little context. */
export function diffOf({before = '', after = ''}: Change): DiffLine[] {
  const split = (text: string) => (text === '' ? [] : text.replace(/\r?\n$/, '').split(/\r?\n/));
  const [a, b] = [split(before), split(after)];
  // Longest common subsequence; configurations are short.
  const common = Array.from({length: a.length + 1}, () => new Uint32Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) common[i][j] = a[i] === b[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
  }
  const lines: DiffLine[] = [];
  for (let i = 0, j = 0; i < a.length || j < b.length; ) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      lines.push({marker: ' ', text: a[i++]});
      j++;
    } else if (i < a.length && (j === b.length || common[i + 1][j] >= common[i][j + 1])) lines.push({marker: '-', text: a[i++]});
    else lines.push({marker: '+', text: b[j++]});
  }
  const near = lines.map((_, i) => lines.slice(Math.max(0, i - CONTEXT), i + CONTEXT + 1).some(line => line.marker !== ' '));
  return lines.flatMap((line, i): DiffLine[] => (near[i] ? [line] : i > 0 && near[i - 1] && near.includes(true, i) ? [{marker: '@', text: '...'}] : []));
}
