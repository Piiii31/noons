// Check packaging inputs without running any provider or fetching release assets.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const root = new URL("./src-tauri/", import.meta.url);
const read = name => readFileSync(new URL(name, root), "utf8");
const records = JSON.parse(read("agent-policy.json"));
const notices = read("THIRD_PARTY_NOTICES.md");
const licenses = read("tools/LICENSES.md");
const allowed = ["THIRD_PARTY_NOTICES.md", "agent-policy.json", "tools/*"];
// The AI programs stay out of the installer: people install those themselves.
const bundled = ["freefall", "node", "obscura", "playwright-mcp"];
assert.deepEqual(records.map(r => r.id).sort(), ["agy", "claude", "codex", "freefall", "gemini", "graphify", "hermes", "node", "obscura", "playwright-mcp"]);
for (const row of records) {
  const inside = bundled.includes(row.id);
  assert.equal(row.distribution, inside ? "bundled" : "external-only", row.id);
  assert.ok(!inside || licenses.includes(row.reference), row.id + " is bundled without its license");
  assert.ok((!inside && row.licenseReviewDate === null) || /^\d{4}-\d{2}-\d{2}$/.test(row.licenseReviewDate), row.id);
  for (const field of ["name", "permissions", "protocol", "authentication", "evidence"]) {
    assert.ok(row[field]?.trim(), row.id + " lacks " + field);
  }
  assert.ok(notices.includes(row.name) && (!row.reference || notices.includes(row.reference)), row.id);
}
// What bundle-tools.mjs puts into tools/.
const files = JSON.parse(read("../../crates/flow-app/reach/files.json"));
assert.deepEqual(Object.keys(files).sort(), ["Freefall", "Node.js", "Obscura"]);
const { packages } = JSON.parse(read("../../crates/flow-app/reach/package-lock.json"));
assert.deepEqual(Object.keys(packages).filter(Boolean).sort(), ["node_modules/@playwright/mcp", "node_modules/playwright", "node_modules/playwright-core"]);
for (const file of readdirSync(root).filter(name => /^tauri(\.[a-z]+)?\.conf\.json$/.test(name))) {
  const bundle = JSON.parse(read(file)).bundle ?? {};
  assert.ok(!bundle.externalBin?.length, file + " adds a sidecar requiring distribution review");
  if (file === "tauri.conf.json" || bundle.resources !== undefined) {
    assert.deepEqual(bundle.resources, allowed, file + " changes the reviewed resource list");
  }
}
console.log("External program notices and packaging policy agree.");
