// ManajFlat — vite.config.js
// Version 1.0.0 — Saturday 14 November 2026

import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  // Tauri expects a fixed port during development
  server: {
    port: 1420,
    strictPort: true,
  },
  // Prevent vite from obscuring Rust errors
  clearScreen: false,
});
