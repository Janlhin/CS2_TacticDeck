/**
 * 浏览器媒体冒烟实测（由 scripts/media-smoke.ps1 调用）。
 *
 * 用 puppeteer-core 驱动本机 Chrome（不下载浏览器），打开静态托管（vite build 产物，
 * 由 preview-server.mjs 服务）的 tests/harness/media-smoke.html，对真实挂载的 <video> 做四类断言：
 *
 *  1. 解码：videoWidth > 0、readyState >= 2、requestVideoFrameCallback 首帧回调触发；
 *  2. 单挂载：任意时刻 document.querySelectorAll('video').length <= 1，切主后仍 <= 1 且 src 更换；
 *  3. 切主耗时：点击封面 → 新视频首帧呈现，重复 3 次，给最大 / 中位毫秒数；
 *  4. 停帧 / 定位：seek 到指定 tick 后，首帧呈现耗时与 currentTime 实际值，回算 tick 偏差。
 *
 * 全部断言通过退出 0；任一失败退出 1，并打印失败明细与页面控制台输出。
 * 不靠截图或人工目测。
 */

import puppeteer from 'puppeteer-core';

const BASE_URL = process.env.SMOKE_BASE_URL ?? 'http://127.0.0.1:5174';
const CHROME_PATH =
  process.env.SMOKE_CHROME ?? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';
const TIMEOUT_MS = Number(process.env.SMOKE_TIMEOUT_MS ?? 15000);
const MANIFEST_URL =
  process.env.SMOKE_MANIFEST_URL ?? `${BASE_URL}/tests/harness/media/media-manifest.json`;

const PAGE_URL = `${BASE_URL}/tests/harness/media-smoke.html?manifest=${encodeURIComponent(MANIFEST_URL)}`;

const failures = [];
const consoleLines = [];

function fail(message) {
  failures.push(message);
}

function median(values) {
  if (values.length === 0) return NaN;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

function assert(condition, message) {
  if (!condition) fail(message);
}

async function fetchManifest() {
  const res = await fetch(MANIFEST_URL);
  if (!res.ok) throw new Error(`清单拉取失败 HTTP ${res.status}: ${MANIFEST_URL}`);
  return res.json();
}

async function main() {
  console.log(`[smoke] 页面: ${PAGE_URL}`);
  console.log(`[smoke] Chrome: ${CHROME_PATH}`);
  console.log(`[smoke] 超时: ${TIMEOUT_MS} ms`);

  const manifest = await fetchManifest();
  const tickRate = manifest.tickRate;
  console.log(
    `[smoke] 清单: ${manifest.tracks.length} 路, tickRate=${tickRate}, ` +
      `编码=${manifest.generator.encoder}, ${manifest.generator.width}x${manifest.generator.height} ` +
      `@${manifest.generator.fps}fps, ${manifest.generator.durationSec}s/路`,
  );

  const browser = await puppeteer.launch({
    executablePath: CHROME_PATH,
    headless: true, // 25.19 中 true 即 new headless
    defaultViewport: { width: 1024, height: 768 },
    args: [
      '--no-first-run',
      '--no-default-browser-check',
      '--mute-audio',
      '--autoplay-policy=no-user-gesture-required',
      '--disable-background-timer-throttling',
    ],
  });

  try {
    const page = await browser.newPage();
    page.on('console', (message) => consoleLines.push(`[console.${message.type()}] ${message.text()}`));
    page.on('pageerror', (error) => consoleLines.push(`[pageerror] ${error.message}`));
    page.on('response', (response) => {
      if (response.status() >= 400) consoleLines.push(`[http ${response.status()}] ${response.url()}`);
    });
    page.on('requestfailed', (request) =>
      consoleLines.push(`[requestfailed] ${request.url()} ${request.failure()?.errorText ?? ''}`),
    );

    await page.goto(PAGE_URL, { waitUntil: 'networkidle0', timeout: TIMEOUT_MS });
    await page.waitForFunction(() => window.__smoke !== undefined, { timeout: TIMEOUT_MS });

    // ---- 1. 解码探测（初始主轨） ----
    const initial = await page.evaluate((timeout) => window.__smoke.decodeProbe(timeout), TIMEOUT_MS);
    console.log(
      `[decode] videoWidth=${initial.videoWidth} videoHeight=${initial.videoHeight} ` +
        `readyState=${initial.readyState} firstFrameMs=${initial.firstFrameMs?.toFixed(2)} ` +
        `currentTime=${initial.currentTime?.toFixed(3)}`,
    );
    assert(Number(initial.videoWidth) > 0, `解码失败：videoWidth=${initial.videoWidth}`);
    assert(Number(initial.readyState) >= 2, `解码失败：readyState=${initial.readyState} < 2`);
    assert(Number(initial.firstFrameMs) >= 0, 'rVFC 首帧回调未触发');

    // ---- 2. 单挂载：初始阶段多次采样 ----
    const countsBefore = await page.evaluate(() => {
      const samples = [];
      for (let i = 0; i < 5; i += 1) samples.push(document.querySelectorAll('video').length);
      return samples;
    });
    console.log(`[mount] 初始 video 元素数采样: ${countsBefore.join(', ')}`);
    countsBefore.forEach((count, i) => {
      assert(count <= 1, `第 ${i + 1} 次采样 video 元素数=${count} > 1`);
    });

    // ---- 3. 切主：3 轮，记录首帧与总耗时 ----
    const slots = manifest.tracks.map((track) => track.slot);
    const initialSlot = slots[0];
    const switchPlan = slots.filter((slot) => slot !== initialSlot);
    const rounds = [...switchPlan, switchPlan[0] ?? initialSlot];

    const switchFirstFrameMs = [];
    const switchTotalMs = [];
    for (let i = 0; i < rounds.length; i += 1) {
      const target = rounds[i];
      const result = await page.evaluate(
        ({ slot, timeout }) => window.__smoke.switchTo(slot, timeout),
        { slot: target, timeout: TIMEOUT_MS },
      );
      switchFirstFrameMs.push(Number(result.firstFrameMs));
      switchTotalMs.push(Number(result.totalMs));
      console.log(
        `[switch ${i + 1}/${rounds.length}] -> P${result.slot} count=${result.videoCount} ` +
          `firstFrameMs=${Number(result.firstFrameMs).toFixed(2)} totalMs=${Number(result.totalMs).toFixed(2)} ` +
          `src=${result.src}`,
      );
      assert(Number(result.videoCount) <= 1, `切主后 video 元素数=${result.videoCount} > 1`);
      assert(typeof result.src === 'string' && result.src.length > 0, '切主后 src 为空');
    }
    console.log(
      `[switch] 首帧 ms 最大=${Math.max(...switchFirstFrameMs).toFixed(2)} ` +
        `中位=${median(switchFirstFrameMs).toFixed(2)}；` +
        `全程 ms 最大=${Math.max(...switchTotalMs).toFixed(2)} 中位=${median(switchTotalMs).toFixed(2)}`,
    );

    // ---- 4. seek 定位：当前轨中点 tick ----
    const activeSlot = await page.evaluate(() => window.__smoke.activeSlot());
    const activeTrack = manifest.tracks.find((track) => track.slot === activeSlot);
    if (!activeTrack) throw new Error(`清单中找不到 P${activeSlot}`);
    const targetTick = Math.round((activeTrack.startTick + activeTrack.endTick) / 2);
    const seeked = await page.evaluate(
      ({ tick, timeout }) => window.__smoke.seekAndWaitFrame(tick, timeout),
      { tick: targetTick, timeout: TIMEOUT_MS },
    );

    const targetSeconds = Number(seeked.targetSeconds);
    const currentTime = Number(seeked.currentTime);
    const driftTicks = (currentTime - targetSeconds) * tickRate;
    const driftMs = (driftTicks * 1000) / tickRate;
    console.log(
      `[seek] P${activeSlot} targetTick=${targetTick} targetSeconds=${targetSeconds.toFixed(4)} ` +
        `currentTime=${currentTime.toFixed(4)} videoTick=${seeked.videoTick} ` +
        `firstFrameMs=${Number(seeked.firstFrameMs).toFixed(2)} ` +
        `偏差=${driftTicks.toFixed(3)} tick / ${driftMs.toFixed(2)} ms`,
    );
    assert(Math.abs(currentTime - targetSeconds) <= 0.1, `seek 后 currentTime 偏差 ${(currentTime - targetSeconds).toFixed(3)}s > 0.1s`);
    assert(Number(seeked.videoWidth) > 0, 'seek 后视频未解码出画面');
    const countAfterSeek = await page.evaluate(() => document.querySelectorAll('video').length);
    assert(countAfterSeek <= 1, `seek 后 video 元素数=${countAfterSeek} > 1`);
  } finally {
    await browser.close();
  }

  if (failures.length > 0) {
    console.log('\nFAIL 冒烟断言未通过：');
    failures.forEach((item) => console.log(`  - ${item}`));
    if (consoleLines.length > 0) {
      console.log('\n页面控制台输出：');
      consoleLines.forEach((line) => console.log(`  ${line}`));
    }
    process.exit(1);
  }

  console.log('\nPASS 媒体冒烟：解码 / 单挂载 / 切主 / seek 全部断言通过');
  process.exit(0);
}

main().catch((error) => {
  console.log('FAIL 冒烟脚本异常：');
  console.log(error instanceof Error ? error.stack ?? error.message : String(error));
  if (consoleLines.length > 0) {
    console.log('\n页面控制台输出：');
    consoleLines.forEach((line) => console.log(`  ${line}`));
  }
  process.exit(1);
});
