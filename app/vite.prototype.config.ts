// PROTOTYPE: serves the UI in a plain browser with the fixed Host data inlined, for the layout redesign.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const FIXTURE_PATH = fileURLToPath(new URL('../design/feel/fixture/tauri-fixture.js', import.meta.url));
const PROTOTYPE_PORT = 1431;

export default defineConfig({
  clearScreen: false,
  plugins: [
    react(),
    {
      name: 'leftlit-fixture',
      transformIndexHtml: () => [{ tag: 'script', children: readFileSync(FIXTURE_PATH, 'utf8'), injectTo: 'head-prepend' }],
    },
  ],
  server: { host: process.env.PROTOTYPE_HOST ?? '127.0.0.1', port: PROTOTYPE_PORT, strictPort: true },
});
