import { defineConfig, type Plugin } from 'vitest/config';
import react from '@vitejs/plugin-react';
import { buildOfflineServiceWorker } from './scripts/build-sw.mjs';

function pwaOfflineSwPlugin(): Plugin {
  let rootDir = '.';
  let outDir = 'dist';
  let command: 'build' | 'serve' = 'build';
  return {
    name: 'tienlen-pwa-offline-sw',
    configResolved(config) {
      rootDir = config.root;
      outDir = config.build.outDir;
      command = config.command;
    },
    closeBundle() {
      if (command !== 'build') return;
      buildOfflineServiceWorker(rootDir, outDir);
    },
  };
}

export default defineConfig({
  base: './',
  plugins: [react(), pwaOfflineSwPlugin()],
  worker: {
    format: 'es',
  },
  build: {
    target: ['es2020', 'safari15'],
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/__tests__/setup.ts'],
    css: true,
  },
});
