// CutStream's own updates (tauri-plugin-updater): new versions come from the
// latest GitHub release's latest.json, signed with the key in tauri.conf.json.
// One shared state, so the banner (UpdateBanner) and Settings → Tools agree.

import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, Update } from "@tauri-apps/plugin-updater";
import { api } from "./api";
import { t } from "../i18n";

export interface UpdateState {
  /** A newer version, once found. */
  update: Update | null;
  checking: boolean;
  /** Downloading and installing it. */
  installing: boolean;
  /** Download progress, 0–100; null when the size isn't known. */
  percent: number | null;
  /** The user closed the banner for this version. */
  dismissed: boolean;
}

let state: UpdateState = { update: null, checking: false, installing: false, percent: null, dismissed: false };
const listeners = new Set<(s: UpdateState) => void>();

function set(patch: Partial<UpdateState>) {
  state = { ...state, ...patch };
  for (const l of listeners) l(state);
}

export function useUpdate(): UpdateState {
  const [s, setS] = useState(state);
  useEffect(() => {
    listeners.add(setS);
    return () => {
      listeners.delete(setS);
    };
  }, []);
  return s;
}

/** Look for a newer version; resolves to it, or null when up to date. */
export async function checkForUpdate(): Promise<Update | null> {
  if (state.installing || state.checking) return state.update;
  set({ checking: true });
  try {
    const prev = state.update;
    const update = await check();
    if (prev && prev !== update) prev.close().catch(() => {});
    set({ update, dismissed: false });
    return update;
  } finally {
    set({ checking: false });
  }
}

export function dismissUpdate() {
  set({ dismissed: true });
}

let installBusy = false;

/** Download, install and restart. Asks first while a job is working, since
 * restarting stops it (it can be resumed with Retry). */
export async function installUpdate(): Promise<void> {
  const update = state.update;
  if (!update || state.installing || installBusy) return;
  installBusy = true;
  try {
    const jobs = await api.listJobs().catch(() => []);
    const busy = jobs.filter((j) => ["downloading", "transcribing", "picking", "rendering"].includes(j.status));
    if (busy.length > 0) {
      const text = t().update;
      const ok = await ask(text.busyText(busy.length), {
        title: text.busyTitle,
        kind: "warning",
        okLabel: text.install,
        cancelLabel: t().common.notNow,
      });
      if (!ok) return;
    }
    set({ installing: true, percent: null });
    let total = 0;
    let done = 0;
    await update.downloadAndInstall((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      if (e.event === "Progress") {
        done += e.data.chunkLength;
        if (total > 0) set({ percent: Math.min(100, (done / total) * 100) });
      }
    });
    // On Windows the installer has closed CutStream by now; on a Mac this
    // opens the new version.
    await relaunch();
  } catch (e) {
    set({ installing: false, percent: null });
    throw e;
  } finally {
    installBusy = false;
  }
}
