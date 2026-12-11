/** The clip selected in each job, kept while the review screen is closed
 * (rendering replaces it), so the user comes back to the clip they were on. */
export const lastSelected = new Map<string, string>();

/** Open `clipId` selected the next time the review screen of `jobId` shows (My Clips → Edit). */
export function selectClipOnOpen(jobId: string, clipId: string) {
  lastSelected.set(jobId, clipId);
}
