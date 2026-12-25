import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

const repoRoot = fileURLToPath(new URL("..", import.meta.url));
const wasmPackageDir = path.join(repoRoot, "src", "wasm-pkg");
const requiredFiles = ["galaxy_sim.js", "galaxy_sim_bg.wasm"];
const missing = requiredFiles
  .map((file) => path.join(wasmPackageDir, file))
  .filter((file) => !existsSync(file));

if (missing.length > 0) {
  console.error(
    [
      "Missing generated Rust/WASM package:",
      ...missing.map((file) => `  - ${path.relative(repoRoot, file)}`),
      "",
      "Run `npm run wasm:build` first (or `npm run wasm:dev` for an unoptimized build).",
      "`src/wasm-pkg/` is generated and ignored by git; it is not committed.",
    ].join("\n"),
  );
  process.exit(1);
}
