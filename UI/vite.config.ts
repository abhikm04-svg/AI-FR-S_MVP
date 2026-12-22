/// <reference types="vitest/config" />
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    rollupOptions: {
      // The charting library is most of the bundle; its own chunk keeps the app's
      // code small and lets the browser cache the library across releases.
      output: { manualChunks: (id) => (id.includes("node_modules/recharts") || id.includes("node_modules/d3-") ? "charts" : undefined) },
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/setupTests.ts"],
    include: ["src/**/*.test.{ts,tsx}"], // e2e/ has its own config
    // The gate: nothing skipped, nothing narrowed, everything covered.
    allowOnly: false,
    reporters: ["default", "./src/test/noSkipReporter.ts"],
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/**/*.test.{ts,tsx}", "src/testFixtures.ts", "src/setupTests.ts", "src/**/*.d.ts"],
      reporter: ["text-summary", "text"],
      thresholds: { 100: true },
    },
  },
});
