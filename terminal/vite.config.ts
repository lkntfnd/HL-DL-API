import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

declare const process: { env: Record<string, string | undefined> };

const api = process.env['HLDL_DEV_API'] ?? 'http://127.0.0.1:8080';
const proxy = {
  '/api': { target: api, changeOrigin: true },
  '/health': { target: api, changeOrigin: true },
};
const CSP = [
  "default-src 'self'",
  "style-src 'self'",
  "style-src-attr 'unsafe-inline'",
  "img-src 'self' data:",
  "connect-src 'self'",
  "font-src 'self'",
].join('; ');

export default defineConfig({
  plugins: [svelte()],
  server: { proxy },
  preview: { proxy, headers: { 'Content-Security-Policy': CSP } },
  build: {
    outDir: 'dist',
    assetsDir: 'assets',
    target: 'es2022',
  },
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
    css: { include: [/themes\.css/] },
  },
});
