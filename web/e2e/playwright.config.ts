import { defineConfig, devices } from '@playwright/test'

/*
 * A real browser against the real binary, over a database the command line seeded.
 * `pnpm run e2e` builds the dashboard, then the binary with the `e2e` feature (which is
 * the only way the confirm token can be handed in from outside), then runs this.
 */
/** Long enough on an item for C to count: the page asks for half a second (SETTLE_MS). */
export const READ = 650
export const TOKEN = 'e2e0123456789abcdef0123456789abcdef'

export default defineConfig({
  testDir: '.',
  // Each worker has a browser and a desk. More than eight gain little: the longest file runs in one line.
  workers: process.env.CI ? 2 : 8,
  fullyParallel: false,
  globalSetup: './seed.mjs',
  retries: 0,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [['list']],
  use: { testIdAttribute: 'data-test', trace: 'retain-on-failure' },
  projects: [
    { name: 'desk', use: { ...devices['Desktop Chrome'] } },
    // Safari's engine, for the sign-in link, for what a press confirms, and for a desk that stops: each browser keeps the address
    // and its history its own way, and ends a request its own way.
    { name: 'safari', testMatch: /(address|changed|drafts|edits|heard|link|many|narrow|reading|replace|stopped|withdrawal)\.spec\.ts/, use: { ...devices['Desktop Safari'] } },
  ],
})
