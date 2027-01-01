/**
 * @docs ARCHITECTURE:Core
 *
 * ### AI Context Alignment
 * - **Subsystem**: System Core / vite.config
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Deterministic internal state integrity and strict interface contract compliance.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import path from 'path'
import { fileURLToPath } from 'url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))

// https://vite.dev/config/
export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
  ],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
    dedupe: ['react', 'react-dom'],
  },
  server: {
    host: '127.0.0.1', // Loopback only. For LAN device testing: npx vite --host 0.0.0.0
    port: 5173,
    watch: {
      ignored: [
        '**/coverage/**',
        '**/dist/**',
        '**/logs/**',
        '**/data/**',
        '**/reports/**',
        '**/scratch/**',
        '**/.tmp/**',
        '**/.git/**',
        '**/server-rs/target/**',
        '**/src-tauri/target/**'
      ]
    },
    // ─── Security Headers ────────────────────────────────────────────────────
    // Injects production-grade security headers on every dev-server response.
    // These are also applied via the configureServer plugin below.
    // TODO: tighten CSP for production (remove 'unsafe-eval', 'unsafe-inline')
    //       when HMR / Vite style injection is no longer needed.
    headers: {
      'Content-Security-Policy': [
        "default-src 'self'",
        // Vite HMR requires unsafe-eval; ws: for the WebSocket HMR channel
        "script-src 'self' 'unsafe-eval' 'unsafe-inline'",
        // Vite injects <style> tags at runtime in dev mode
        "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com",
        // Google Fonts + data URIs for icons
        "font-src 'self' https://fonts.gstatic.com data:",
        // API, WebSocket to same host; wss: for production TLS upgrade
        "connect-src 'self' http://localhost:8000 http://127.0.0.1:8000 https://raw.githubusercontent.com ws://localhost:* ws://127.0.0.1:* wss://localhost:* wss://127.0.0.1:*",
        // Media capture (getUserMedia for voice)
        "media-src 'self' blob:",
        // Web Workers spawned from blob URLs (e.g. chart / markdown / physics workers)
        "worker-src 'self' blob:",
        // Inline SVGs and canvas used by the visualizer
        "img-src 'self' data: blob:",
        // Disallow all framing
        "frame-src 'none'",
        "frame-ancestors 'none'",
        // No plugins (Flash etc.)
        "object-src 'none'",
        "base-uri 'self'",
        "form-action 'self'",
      ].join('; '),
      'X-Frame-Options': 'DENY',
      'X-Content-Type-Options': 'nosniff',
      'Referrer-Policy': 'strict-origin-when-cross-origin',
      'Permissions-Policy': 'camera=(), microphone=(self), geolocation=()',
    },
  },
  build: {
    chunkSizeWarningLimit: 600,
    rollupOptions: {
      output: {
        manualChunks(id: string) {
          const normalized = id.replace(/\\/g, '/');
          if (!normalized.includes('/node_modules/')) return undefined;

          if (
            normalized.includes('/node_modules/react/') ||
            normalized.includes('/node_modules/react-dom/') ||
            normalized.includes('/node_modules/scheduler/')
          ) {
            return 'vendor-react';
          }
          if (
            normalized.includes('/node_modules/react-router/') ||
            normalized.includes('/node_modules/react-router-dom/')
          ) {
            return 'vendor-router';
          }
          if (normalized.includes('/node_modules/@msgpack/msgpack/')) return 'vendor-utils';
          if (normalized.includes('/node_modules/lucide-react/')) return 'vendor-ui';
          if (normalized.includes('/node_modules/zustand/')) return 'vendor-state';
          // Let Vite 8 / Rolldown naturally code-split lazy-only libraries (reactflow, react-markdown,
          // react-force-graph-2d, jszip, framer-motion) so core React runtime never hoists into lazy chunks.
          return undefined;
        },
      },
    },
  },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: './tests/setup.ts',
    // ─── Parallel Execution ────────────────────────────────────────────────
    // forks pool gives better process isolation than threads for JSDOM-heavy
    // suites; prevents shared-memory context leaks across test files.
    pool: 'forks',
    // Cap workers to avoid CPU starvation on local and CI machines.
    // Raise to os.cpus().length - 1 on high-core build agents.
    maxWorkers: 4,
    // Reuses workers across files when fast mode or CLI --no-isolate is requested,
    // eliminating ~11s process startup latency per test file on Windows.
    isolate: process.env.VITEST_FAST === '1' || process.env.FAST_TEST === '1' ? false : undefined,
    alias: {
      'react-dom/test-utils': 'react-dom/test-utils',
    },
    exclude: ['**/node_modules/**', '**/.git/**', '**/dist/**', '**/.tmp/**', '**/target/**', '**/3rdparty/**', 'docs/.vitepress/**', '**/setup.ts', 'tests/e2e/**', '**/external/**'],
    deps: {
      optimizer: {
        client: {
          include: ['react-dom', 'react-dom/client']
        }
      }
    },
    coverage: {
      provider: 'v8',
      reporter: ['text', 'json', 'html'],
      include: ['src/**/*.ts', 'src/**/*.tsx'],
      exclude: ['src/main.tsx', 'src/vite-env.d.ts', 'tests/**'],
      // GAP-TEST-04: Minimum coverage thresholds to prevent regressions.
      // Set at 70% as a starting floor — raise incrementally.
      thresholds: {
        lines: 70,
        functions: 70,
        branches: 70,
        statements: 70,
      },
    }
  },
})
