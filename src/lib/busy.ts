import { ask } from "@tauri-apps/plugin-dialog";
import { api, JobStatus } from "./api";
import { t } from "../i18n";

/** Steps that load the computer heavily (downloading barely does). */
const HEAVY: JobStatus[] = ["transcribing", "picking", "rendering"];

/**
 * If another job is in a heavy step, ask before starting `what` (heavy
 * work too). Resolves true to go ahead. CutStream also waits for free memory
 * on its own (tasks::heavy); this tells the user why things may slow down.
 */
export async function confirmIfBusy(what: "newJob" | "rendering" | "localAi", exceptJobId?: string): Promise<boolean> {
  let jobs;
  try {
    jobs = await api.listJobs();
  } catch {
    return true;
  }
  const busy = jobs.filter((j) => j.id !== exceptJobId && HEAVY.includes(j.status));
  if (busy.length === 0) return true;
  const text = t().busy;
  const name = (title: string | null) => {
    const s = title ?? text.another;
    return s.length > 48 ? `${s.slice(0, 47)}…` : s;
  };
  const doing =
    busy.length === 1
      ? `“${name(busy[0].title)}” ${text.doing[busy[0].status]}.`
      : text.many(busy.length, busy.map((j) => name(j.title)).join(", "));
  return ask(text.text(doing, text.what[what]), {
    title: text.title,
    kind: "warning",
    okLabel: text.startAnyway,
    cancelLabel: t().common.notNow,
  });
}
