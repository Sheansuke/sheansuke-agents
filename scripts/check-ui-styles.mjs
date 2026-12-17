import { globSync } from "node:fs";
import { fileURLToPath } from "node:url";

// Existing global stylesheets. Remove entries as each feature migrates.
const legacy = new Set([
  "modules/app-updates/ui/updates.css",
  "modules/dashboard/ui/dashboard.css",
  "modules/file-explorer/ui/explorer.css",
  "modules/terminal/ui/terminal.css",
  "modules/virtual-department/ui/AddAgentSlot.css",
]);

const cwd = fileURLToPath(new URL("../", import.meta.url));
const violations = globSync("modules/**/*.css", { cwd })
  .map(path => path.replaceAll("\\", "/"))
  .filter(path => !path.endsWith(".module.css") && !legacy.has(path));

if (violations.length) {
  console.error("Use component-local .module.css files for new feature styles.");
  console.error("See .agents/skills/ui-design-standards/SKILL.md");
  console.error(violations.join("\n"));
  process.exitCode = 1;
}
