import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The server renders the page; this builds only the script it points at.
// `manifest: true` writes dist/.vite/manifest.json, which the server's
// `Entry::load` reads to find the hashed filename.
export default defineConfig({
  plugins: [react()],
  build: {
    manifest: true,
    rollupOptions: { input: "src/main.tsx" },
  },
  test: { environment: "jsdom" },
});
