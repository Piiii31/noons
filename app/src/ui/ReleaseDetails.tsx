import type { ReleaseAsset } from "../flow/types";

export function ReleaseDetails({release}: {release: ReleaseAsset}) {
  return <section className="selectable" aria-label="GitHub release">
    <strong>Portable Windows release · {release.tag}</strong>
    <p className="mono break-all">{release.asset} · {(release.bytes / 1048576).toFixed(2)} MB</p>
    <p className="hint">Noon verifies the download before saving it. This program runs local code when the step uses it.</p>
    <details><summary>SHA-256</summary><code className="break-all">{release.sha256}</code></details>
  </section>;
}
