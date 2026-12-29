// Clipboard without a dependency: the OSC 52 escape sequence, which modern
// terminals honor. Callers also log the text, so nothing is silently lost.

/** The escape sequence that puts `text` on the system clipboard. */
export function clipboardSequence(text: string): string {
  return `\x1b]52;c;${Buffer.from(text).toString('base64')}\x07`;
}

export function copyToClipboard(text: string): void {
  process.stdout.write(clipboardSequence(text));
}
