import { dismissUpdate, installUpdate, useUpdate } from "../lib/updates";
import { toast } from "../lib/toast";

/** "CutStream 1.0.3 is available", above every page until installed or closed. */
export default function UpdateBanner() {
  const { update, installing, percent, dismissed } = useUpdate();
  if (!update || (dismissed && !installing)) return null;

  return (
    <div className="banner info banner-action update-banner">
      <span>
        {installing
          ? percent != null && percent < 100
            ? `Downloading CutStream ${update.version}… ${Math.round(percent)}%`
            : `Installing CutStream ${update.version}…`
          : `CutStream ${update.version} is available.`}
      </span>
      {!installing && (
        <span className="row">
          <button onClick={dismissUpdate}>Later</button>
          <button className="primary" onClick={() => installUpdate().catch((e) => toast.error(`Couldn't install the update: ${e}`))}>
            Install and restart
          </button>
        </span>
      )}
    </div>
  );
}
