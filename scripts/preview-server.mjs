/**
 * 冒烟静态服务：把 `vite build` 产出的 `dist/` 按原路径吐给浏览器。
 *
 * 零依赖（仅 node:http + node:fs/promises），仅供 scripts/media-smoke.ps1 拉起，
 * 不进生产链路，也不替代 Vite dev。本机 Vite dev 的依赖预优化阶段会挂起，
 * 冒烟链路改为托管构建产物，故需要这个最小静态服务器。
 *
 * 环境变量：
 *  - PREVIEW_ROOT：dist 目录绝对路径（必填）
 *  - PREVIEW_PORT：监听端口，默认 5174
 */

import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, sep } from 'node:path';

const root = process.env.PREVIEW_ROOT;
if (!root) {
  throw new Error('PREVIEW_ROOT 未设置（dist 目录绝对路径）');
}
const port = Number(process.env.PREVIEW_PORT ?? 5174);

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.mp4': 'video/mp4',
  '.webm': 'video/webm',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
};

const normalizedRoot = normalize(root + sep);

const server = createServer(async (req, res) => {
  try {
    const urlPath = decodeURIComponent(new URL(req.url ?? '/', 'http://localhost').pathname);
    let filePath = normalize(join(normalizedRoot, urlPath));
    if (!filePath.startsWith(normalizedRoot)) {
      res.writeHead(403);
      res.end('forbidden');
      return;
    }
    const info = await stat(filePath).catch(() => null);
    if (info?.isDirectory()) {
      filePath = join(filePath, 'index.html');
    }
    const data = await readFile(filePath);
    const range = req.headers.range;
    if (range) {
      // 形如 bytes=1234-5678；浏览器 seek 时靠分段读取定位，缺 206 响应会放弃定位
      const match = /^bytes=(\d*)-(\d*)$/.exec(range);
      if (match) {
        const total = data.length;
        let start = match[1] === '' ? NaN : Number(match[1]);
        let end = match[2] === '' ? NaN : Number(match[2]);
        if (Number.isNaN(start) && Number.isNaN(end)) {
          res.writeHead(416, { 'Content-Range': `bytes */${total}` });
          res.end();
          return;
        }
        if (Number.isNaN(start)) start = total - end;
        if (Number.isNaN(end)) end = total - 1;
        // RFC 9110 §14.1.1：last-byte-pos ≥ 文件长度时按 length-1 解释（钳制到 end），不算 416；
        // 只有 start 越界（start ≥ total）或 start > end 才是不可满足区间。
        end = Math.min(end, total - 1);
        if (start > end || start < 0 || start >= total) {
          res.writeHead(416, { 'Content-Range': `bytes */${total}` });
          res.end();
          return;
        }
        const chunk = data.subarray(start, end + 1);
        res.writeHead(206, {
          'Content-Type': MIME[extname(filePath)] ?? 'application/octet-stream',
          'Content-Length': chunk.length,
          'Content-Range': `bytes ${start}-${end}/${total}`,
          'Accept-Ranges': 'bytes',
        });
        res.end(chunk);
        return;
      }
    }
    res.writeHead(200, {
      'Content-Type': MIME[extname(filePath)] ?? 'application/octet-stream',
      'Content-Length': data.length,
      'Accept-Ranges': 'bytes',
    });
    res.end(data);
  } catch {
    res.writeHead(404);
    res.end('not found');
  }
});

server.listen(port, '127.0.0.1', () => {
  console.log(`preview-server ready http://127.0.0.1:${port}/`);
});
