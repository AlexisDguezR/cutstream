import { ask } from "@tauri-apps/plugin-dialog";
import { api, JobStatus } from "./api";

/** Steps that load the computer heavily (downloading barely does). */
const HEAVY: Partial<Record<JobStatus, string>> = {
  transcribing: "is transcribing",
  picking: "is picking clips",
  rendering: "is rendering clips",
};

/**
 * If another job is in a heavy step, ask before starting `what` (heavy
 * work too). Resolves true to go ahead. CutStream also waits for free memory
 * on its own (tasks::heavy); this tells the user why things may slow down.
 */
export async function confirmIfBusy(what: string, exceptJobId?: string): Promise<boolean> {
  let jobs;
  try {
    jobs = await api.listJobs();
  } catch {
    return true;
  }
  const busy = jobs.filter((j) => j.id !== exceptJobId && HEAVY[j.status]);
  if (busy.length === 0) return true;
  const name = (t: string | null) => {
    const title = t ?? "Another job";
    return title.length > 48 ? `${title.slice(0, 47)}…` : title;
  };
  const doing =
    busy.length === 1
      ? `“${name(busy[0].title)}” ${HEAVY[busy[0].status]}.`
      : `${busy.length} other jobs are busy (${busy.map((j) => name(j.title)).join(", ")}).`;
  return ask(
    `${doing}\n\nStarting ${what} now can slow your computer down. CutStream waits for enough free memory before the heavy part, so it may take a while to begin.`,
    { title: "Another job is running", kind: "warning", okLabel: "Start anyway", cancelLabel: "Not now" },
  );
}
