/// <reference types="vitest/config" />
/** Browser tests (`npm run e2e`): real UI, real API, fake outside services. */
import { defineConfig } from "vite";

export default defineConfig({
  test: {
    environment: "node",
    include: ["e2e/*.test.ts"], // e2e/live/ has its own config
    globalSetup: ["./e2e/globalSetup.ts"],
    fileParallelism: false,
    testTimeout: 120_000,
    hookTimeout: 120_000,
    allowOnly: false,
    reporters: ["verbose", "./src/test/noSkipReporter.ts"],
  },
});
