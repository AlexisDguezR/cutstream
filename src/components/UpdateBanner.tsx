import { dismissUpdate, installUpdate, useUpdate } from "../lib/updates";
import { toast } from "../lib/toast";
import { useT } from "../i18n";

/** "CutStream 1.0.3 is available", above every page until installed or closed. */
export default function UpdateBanner() {
  const { update, installing, percent, dismissed } = useUpdate();
  const text = useT().update;
  if (!update || (dismissed && !installing)) return null;

  return (
    <div className="banner info banner-action update-banner">
      <span>
        {installing
          ? percent != null && percent < 100
            ? text.downloading(update.version, Math.round(percent))
            : text.installing(update.version)
          : text.available(update.version)}
      </span>
      {!installing && (
        <span className="row">
          <button onClick={dismissUpdate}>{text.later}</button>
          <button className="primary" onClick={() => installUpdate().catch((e) => toast.error(text.failed(String(e))))}>
            {text.install}
          </button>
        </span>
      )}
    </div>
  );
}
