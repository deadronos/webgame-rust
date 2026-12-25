import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  server: {
    port: 5173,
    strictPort: false,
    fs: {
      allow: [".."],
    },
  },
  build: {
    target: "esnext",
    // Production Pages builds intentionally omit source maps; `vite dev` still serves them locally.
    sourcemap: false,
  },
  optimizeDeps: {
    exclude: ["./src/wasm-pkg/galaxy_sim.js"],
  },
});
