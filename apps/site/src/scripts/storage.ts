export const KEYS = {
  releaseNotesView: "ac:release-notes-view",
} as const;

export function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {}
}
