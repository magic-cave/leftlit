import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// Constraint: Tauri's devUrl in src-tauri/tauri.conf.json points at this port.
const DEV_PORT = 1420;

export default defineConfig({
  clearScreen: false,
  plugins: [react()],
  server: { port: DEV_PORT, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
});
