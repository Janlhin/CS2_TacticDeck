import { mock, test } from 'bun:test';


import { cachedRadar, clearRadarCache, loadRadarImage, rememberRadar } from '../src/replay/radar.ts';

const bridgeCalls: string[] = [];
mock.module('@tauri-apps/api/core', () => ({
  invoke: async (command: string) => {
    bridgeCalls.push(command);
    return 'data:image/png;base64,FROM_BRIDGE';
  },
}));

function withTauriBridge<T>(fn: () => Promise<T>): Promise<T> {
  (globalThis as { window?: unknown }).window = { __TAURI_INTERNALS__: {} };
  return fn().finally(() => { delete (globalThis as { window?: unknown }).window; });
}

test('雷达缓存：取过的地址会被记住', () => {
  clearRadarCache();
  rememberRadar('de_mirage', 'data:image/png;base64,AAA');
  if (cachedRadar('de_mirage') !== 'data:image/png;base64,AAA') throw new Error('缓存没记住地址');
  if (cachedRadar('de_dust2') !== null) throw new Error('没取过的地图应是 null');
});

test('雷达缓存：可以记住“没有底图”（负缓存命中时不再请求 Rust 桥）', async () => {
  clearRadarCache();
  rememberRadar('de_nuke', null);
  if (cachedRadar('de_nuke') !== null) throw new Error('空结果应是 null');
  await withTauriBridge(async () => {
    bridgeCalls.length = 0;
    if (await loadRadarImage('de_nuke') !== null) throw new Error('负缓存应直接返回 null');
    if (bridgeCalls.length !== 0) throw new Error('负缓存命中不应调用 Rust 桥');
    if (await loadRadarImage('de_mirage') !== 'data:image/png;base64,FROM_BRIDGE') {
      throw new Error('未缓存地图应走 Rust 桥取底图');
    }
    if (bridgeCalls.length !== 1 || bridgeCalls[0] !== 'radar_image') {
      throw new Error(`Rust 桥调用次数/命令不符：${bridgeCalls.join(', ')}`);
    }
  });
});

test('浏览器预览没有 Rust 桥，取底图返回 null', async () => {
  clearRadarCache();
  const url = await loadRadarImage('de_mirage');
  if (url !== null) throw new Error('浏览器里不该拿到底图');
});
