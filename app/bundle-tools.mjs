// Puts what Noon reads the web and works in apps with into src-tauri/tools, so that the installer
// brings it. Tauri runs this before it makes an installer.
import { execSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const reach = new URL("../crates/flow-app/reach/", import.meta.url);
const tools = new URL("./src-tauri/tools/", import.meta.url);
const files = JSON.parse(readFileSync(new URL("files.json", reach), "utf8"));
const system = { win32: "windows", darwin: "macos" }[process.platform] ?? process.platform;
// The installer for a Mac is for both chips.
const chips = system === "macos" ? ["x86_64", "aarch64"] : [{ x64: "x86_64", arm64: "aarch64" }[process.arch]];

const brings = new Set(["LICENSES.md"]);
const wanted = Object.values(files).flatMap(each => chips.map(chip => each[`${system}-${chip}`]).filter(Boolean));
await Promise.all(wanted.map(async ([url, bytes, sha]) => {
  const name = basename(url);
  const file = new URL(name, tools);
  const right = data => data.length === bytes && createHash("sha256").update(data).digest("hex") === sha;
  brings.add(name);
  if (existsSync(file) && right(readFileSync(file))) return;
  const answer = await fetch(url);
  const data = Buffer.from(await answer.arrayBuffer());
  if (!answer.ok || !right(data)) throw new Error(`${url} did not give the file Noon knows (${answer.status}).`);
  writeFileSync(file, data);
}));

// What drives Edge or Chrome, as npm puts it together from the lock file.
const temp = mkdtempSync(join(tmpdir(), "noon-tools-"));
for (const name of ["package.json", "package-lock.json"]) copyFileSync(new URL(name, reach), join(temp, name));
const here = { cwd: temp, stdio: "inherit" };
execSync("npm ci --ignore-scripts --no-audit --no-fund", here);
const { version } = JSON.parse(readFileSync(join(temp, "node_modules/@playwright/mcp/package.json"), "utf8"));
const driver = `playwright-${version}.tar.gz`;
execSync(`tar -czf ${driver} node_modules`, here);
copyFileSync(join(temp, driver), new URL(driver, tools));
rmSync(temp, { recursive: true, maxRetries: 5 });
brings.add(driver);

for (const name of readdirSync(tools)) if (!brings.has(name)) rmSync(new URL(name, tools));
console.log(`The installer brings: ${[...brings].sort().join(", ")}`);
