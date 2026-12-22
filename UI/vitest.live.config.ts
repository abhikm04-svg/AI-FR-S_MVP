/// <reference types="vitest/config" />
/** The live test (`npm run live`): real UI, real API, real outside services. */
import { defineConfig } from "vite";

export default defineConfig({
  test: {
    environment: "node",
    include: ["e2e/live/**/*.test.ts"],
    globalSetup: ["./e2e/live/globalSetup.ts"],
    fileParallelism: false,
    testTimeout: 15 * 60_000, // two real analyses, each a few minutes at worst
    hookTimeout: 120_000,
    allowOnly: false,
    reporters: ["verbose", "./src/test/noSkipReporter.ts"],
  },
});
