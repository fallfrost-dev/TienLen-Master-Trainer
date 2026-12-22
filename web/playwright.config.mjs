import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  testMatch: '**/*.pw.mjs',
  use: { ...devices['iPhone 13'], baseURL: process.env.PAGES_URL || 'http://127.0.0.1:4279/' },
  projects: ['chromium', 'webkit'].map(browserName => ({ name: browserName, use: { browserName } })),
  webServer: process.env.PAGES_URL ? undefined : {
    command: 'npm run preview -- --host 127.0.0.1 --port 4279 --strictPort',
    url: 'http://127.0.0.1:4279/',
  },
});
