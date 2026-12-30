/** The command was used wrongly, or its confirmation refused: exit code 2. */
export class UsageError extends Error {}

export const messageOf = (error: unknown): string => (error instanceof Error ? error.message : String(error));
