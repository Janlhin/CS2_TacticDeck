/**
 * 媒体冒烟页面（浏览器实测用，不进生产构建链路）。
 *
 * 由 scripts/media-smoke.ps1 拉起 preview-server.mjs（托管 vite build 产物）后，
 * puppeteer-core 打开本页：
 * 拉取现场生成的占位视频清单，挂载真实 `VideoBar`，并在 `window.__smoke`
 * 暴露解码探测 / 切主 / seek 等句柄供脚本断言。页面不自动播放、不带声音。
 */
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';

import '/src/styles.scss';
import { VideoBar } from '/src/components/VideoBar.tsx';
import {
  buildTrackIndex,
  parseTrackManifest,
  type RecordingTrack,
  type TrackIndex,
  type TrackManifest,
} from '/src/replay/tracks.ts';
import { tickFromVideoTime, videoTimeFromTick } from '/src/replay/sync.ts';

type SmokeTrack = RecordingTrack & { color: string };

type SmokeManifest = {
  roundIndex: number;
  tickRate: number;
  generator: {
    encoder: string;
    width: number;
    height: number;
    fps: number;
    durationSec: number;
  };
  tracks: SmokeTrack[];
};

function coverSvg(color: string, slot: number): string {
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="120" height="68">` +
    `<rect width="120" height="68" fill="#${color}"/>` +
    `<text x="10" y="40" font-family="Arial, sans-serif" font-size="22" fill="#ffffff">P${slot}</text>` +
    `</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

async function loadSmokeManifest(): Promise<TrackManifest> {
  const params = new URLSearchParams(window.location.search);
  const url = params.get('manifest') ?? '/tests/harness/media/media-manifest.json';
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`清单拉取失败 HTTP ${res.status}: ${url}`);
  }
  const smoke = (await res.json()) as SmokeManifest;
  const base = new URL(url, window.location.href).href.replace(/[^/]*$/, '');
  const tracks: RecordingTrack[] = smoke.tracks.map((track) => ({
    slot: track.slot,
    cover: coverSvg(track.color, track.slot),
    video: `${base}${track.video}`,
    startTick: track.startTick,
    endTick: track.endTick,
  }));
  return parseTrackManifest({ roundIndex: smoke.roundIndex, tickRate: smoke.tickRate, tracks });
}

function videoEl(): HTMLVideoElement | null {
  return document.querySelector('video');
}

async function waitReady(video: HTMLVideoElement, timeoutMs: number): Promise<void> {
  // preload="none" 下浏览器不会主动拉元数据；实测前显式 load() 触发取流（不播放、不带声音）
  video.load();
  await new Promise((resolve, reject) => {
    const t0 = performance.now();
    const poll = () => {
      if (video.readyState >= 2) return resolve();
      if (performance.now() - t0 > timeoutMs) {
        reject(new Error(`readyState 超时（当前 ${video.readyState}）`));
        return;
      }
      setTimeout(poll, 25);
    };
    poll();
  });
}

function firstFrameAfter(video: HTMLVideoElement, timeoutMs: number): Promise<number> {
  return new Promise((resolve, reject) => {
    if (typeof video.requestVideoFrameCallback !== 'function') {
      reject(new Error('浏览器不支持 requestVideoFrameCallback'));
      return;
    }
    const t0 = performance.now();
    const timer = setTimeout(() => reject(new Error('rVFC 首帧回调超时')), timeoutMs);
    video.requestVideoFrameCallback(() => {
      clearTimeout(timer);
      resolve(performance.now() - t0);
    });
  });
}

type SmokeState = { activeSlot: number; index: TrackIndex };

type SmokeHandle = {
  activeSlot: () => number;
  videoCount: () => number;
  readVideo: () => Record<string, unknown> | null;
  decodeProbe: (timeoutMs: number) => Promise<Record<string, unknown>>;
  switchTo: (slot: number, timeoutMs: number) => Promise<Record<string, unknown>>;
  seekAndWaitFrame: (targetTick: number, timeoutMs: number) => Promise<Record<string, unknown>>;
};

function makeHandle(manifest: TrackManifest, state: SmokeState): SmokeHandle {
  const readVideo = () => {
    const video = videoEl();
    if (!video) return null;
    const track = state.index.get(state.activeSlot);
    const mapped = track ? tickFromVideoTime(track, video.currentTime, manifest.tickRate) : null;
    return {
      src: video.currentSrc,
      currentTime: video.currentTime,
      videoWidth: video.videoWidth,
      videoHeight: video.videoHeight,
      readyState: video.readyState,
      paused: video.paused,
      videoTick: mapped?.tick ?? null,
      residualTicks: mapped ? Number(mapped.residualTicks.toFixed(4)) : null,
    };
  };

  return {
    activeSlot: () => state.activeSlot,
    videoCount: () => document.querySelectorAll('video').length,
    readVideo,

    async decodeProbe(timeoutMs: number) {
      const video = videoEl();
      if (!video) throw new Error('页面上无 video 元素');
      // rVFC 必须在 load() 之前注册：暂停态首帧一旦在注册前呈现，就不会再有下一帧回调
      const frameMs = firstFrameAfter(video, timeoutMs);
      await waitReady(video, timeoutMs);
      const firstFrameMs = await frameMs;
      return { ...readVideo(), firstFrameMs };
    },

    async switchTo(slot: number, timeoutMs: number) {
      const before = videoEl();
      const beforeSrc = before?.currentSrc ?? null;
      const start = performance.now();
      const button = document.querySelector(`button.video-cover[title="P${slot}"]`);
      if (!button) throw new Error(`找不到 P${slot} 封面按钮`);
      button.click();

      await new Promise((resolve, reject) => {
        const t0 = performance.now();
        const poll = () => {
          const current = videoEl();
          if (current && current.currentSrc && current.currentSrc !== beforeSrc) return resolve();
          if (performance.now() - t0 > timeoutMs) {
            reject(new Error('切主后 video src 未更新'));
            return;
          }
          setTimeout(poll, 20);
        };
        poll();
      });

      const video = videoEl();
      if (!video) throw new Error('切主后无 video 元素');
      // 先挂首帧回调再等就绪，避免首帧在注册前呈现后暂停态无下一帧
      const frameMs = firstFrameAfter(video, timeoutMs);
      await waitReady(video, timeoutMs);
      const firstFrameMs = await frameMs;
      return {
        slot,
        videoCount: document.querySelectorAll('video').length,
        firstFrameMs,
        totalMs: performance.now() - start,
        ...readVideo(),
      };
    },

    async seekAndWaitFrame(targetTick: number, timeoutMs: number) {
      const video = videoEl();
      if (!video) throw new Error('无 video 元素');
      const track = state.index.get(state.activeSlot);
      if (!track) throw new Error('当前轨不存在');
      const time = videoTimeFromTick(track, targetTick, manifest.tickRate);
      // rVFC 必须在赋值 currentTime 之前注册：定位帧一旦在注册前上屏，暂停态不会再有下一帧
      const frameMs = firstFrameAfter(video, timeoutMs);
      video.currentTime = time.seconds;
      await new Promise((resolve, reject) => {
        const t0 = performance.now();
        const onSeeked = () => resolve();
        video.addEventListener('seeked', onSeeked, { once: true });
        const poll = () => {
          if (video.readyState >= 2) return resolve();
          if (performance.now() - t0 > timeoutMs) {
            reject(new Error('seeked 等待超时'));
            return;
          }
          setTimeout(poll, 25);
        };
        poll();
      });
      const firstFrameMs = await frameMs;
      return {
        targetTick,
        targetSeconds: time.seconds,
        clampedTick: time.tick,
        startTick: track.startTick,
        endTick: track.endTick,
        firstFrameMs,
        ...readVideo(),
      };
    },
  };
}

function SmokeApp({ manifest, state }: { manifest: TrackManifest; state: SmokeState }) {
  const index = useMemo(() => buildTrackIndex(manifest), [manifest]);
  const firstSlot = manifest.tracks[0]?.slot ?? 0;
  const [activeSlot, setActiveSlot] = useState(firstSlot);
  const [tick, setTick] = useState<number | null>(manifest.tracks[0]?.startTick ?? null);

  return (
    <div style={{ padding: 12 }}>
      <VideoBar
        manifest={manifest}
        index={index}
        activeSlot={activeSlot}
        onSelect={(slot) => {
          state.activeSlot = slot;
          setActiveSlot(slot);
        }}
        tick={tick}
        playing={false}
      />
      <p style={{ fontFamily: 'sans-serif', fontSize: 12, color: '#666' }}>
        冒烟页：tick={tick ?? '—'} · 当前 P{activeSlot}
      </p>
    </div>
  );
}

const root = document.getElementById('root');
if (!root) throw new Error('缺少 #root 容器');

loadSmokeManifest()
  .then((manifest) => {
    const firstSlot = manifest.tracks[0]?.slot ?? 0;
    const state: SmokeState = { activeSlot: firstSlot, index: buildTrackIndex(manifest) };
    ;(window as unknown as { __smoke: SmokeHandle }).__smoke = makeHandle(manifest, state);
    createRoot(root).render(<SmokeApp manifest={manifest} state={state} />);
  })
  .catch((error: unknown) => {
    root.textContent = `冒烟清单加载失败：${error instanceof Error ? error.message : String(error)}`;
    throw error;
  });
