import { t } from "../i18n";

/** True when running on Windows (the desktop file manager is Explorer, not Finder). */
export const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

/** "Show in Finder" on a Mac, "Show in Explorer" on Windows, in the UI's language. */
export const revealLabel = () => (isWindows ? t().files.showInExplorer : t().files.showInFinder);

/** Short name of the file manager, for compact links. */
export const fileManagerName = () => (isWindows ? t().files.explorer : t().files.finder);
