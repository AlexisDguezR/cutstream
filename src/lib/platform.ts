/** True when running on Windows (the desktop file manager is Explorer, not Finder). */
export const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

/** "Show in Finder" on a Mac, "Show in Explorer" on Windows. */
export const revealLabel = isWindows ? "Show in Explorer" : "Show in Finder";

/** Short name of the file manager, for compact links. */
export const fileManagerName = isWindows ? "Explorer" : "Finder";
