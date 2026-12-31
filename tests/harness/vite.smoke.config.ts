import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

/**
 * 媒体冒烟专用构建配置（不影响生产默认 vite.config.ts）。
 *
 * 本机 Vite dev 的依赖预优化阶段会挂起（见 docs/video-track-manifest.md
 * 「真实媒体冒烟」一节的环境记录），因此冒烟链路走 `vite build` 产出静态包，
 * 再由 scripts/preview-server.mjs 托管。这里把主入口与冒烟页都登记为 rollup 输入。
 */
const harnessDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(harnessDir, '../..');

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  build: {
    target: 'chrome110',
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        main: resolve(repoRoot, 'index.html'),
        smoke: resolve(harnessDir, 'media-smoke.html'),
      },
    },
  },
});
