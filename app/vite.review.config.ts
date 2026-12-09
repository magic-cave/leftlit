// Serves the UI in a plain browser with fixed Host data standing in for Tauri, for reviewing screens.
// The fixture is inlined into the page by this config only, so the product bundle never carries it.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const FIXTURE_PATH = fileURLToPath(new URL('./review/tauri-fixture.js', import.meta.url));
const REVIEW_PORT = 1431;
const DEFAULT_REVIEW_HOST = '127.0.0.1';

export default defineConfig({
  clearScreen: false,
  plugins: [
    react(),
    {
      name: 'leftlit-review-fixture',
      transformIndexHtml: () => [{ tag: 'script', children: readFileSync(FIXTURE_PATH, 'utf8'), injectTo: 'head-prepend' }],
    },
  ],
  server: {
    host: process.env.REVIEW_HOST ?? DEFAULT_REVIEW_HOST,
    port: REVIEW_PORT,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
  },
});
