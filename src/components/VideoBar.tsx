import { useCallback, useEffect, useRef, useState } from 'react';
import { DEFAULT_TOLERANCE_TICKS, shouldSeekOnPause, videoTimeFromTick } from '../replay/sync.ts';
import {
  mountedVideoSlots,
  selectTrack,
  sliceTracksByRange,
  visibleCoverRange,
  type TrackIndex,
  type TrackManifest,
} from '../replay/tracks.ts';

/**
 * 封面单项步距（px）：单个封面 `flex-basis` 120 px（含 1 px 边框）加 8 px gap。
 * 与 `styles.scss` 的 `.video-cover` / `.video-bar-covers` 保持一致；改宽度必须两处同步。
 */
const COVER_ITEM_WIDTH = 128;
/** 视口外左右多缓冲的封面数，避免快速横向滚动时边缘白屏 */
const COVER_OVERSCAN = 1;
/** 挂载前的视口宽度兜底常量；挂载后由容器实测 `clientWidth` 覆盖，避免首屏区间算空 */
const COVER_VIEWPORT_FALLBACK = 360;

type Props = {
  /** 已注入的清单；null 表示尚未接线，此时只渲染空态文案 */
  manifest: TrackManifest | null;
  /** 清单注入时构建的 slot → 轨 索引；切主不重建 */
  index: TrackIndex;
  /** 当前主视图槽位（player 槽 id 即 slot）；overview 为 0 */
  activeSlot: number;
  /** 点击封面切主；唯一入口仍是 store 的 setActiveView */
  onSelect: (slot: number) => void;
  /** 拉取清单失败时的可见提示；成功为 null */
  error?: string | null;
  /** 当前播放头 tick；null 表示未接同步层。暂停态据此把主轨视频定位到对应位置 */
  tick: number | null;
  /** 是否在播放；播放中不反向改写 currentTime，避免与原生播放竞争 */
  playing: boolean;
};

/**
 * T-07 视频条：上方主视频区只挂当前主轨一路 `<video>`，下方横向封面条按可见区间懒渲染。
 * 本轮不加载真实媒体：封面 / 视频路径都来自清单数据，组件不硬编码任何媒体 URL。
 */
export function VideoBar({ manifest, index, activeSlot, onSelect, error = null, tick, playing }: Props) {
  // hooks 必须先于提前 return 调用：空态分支也走同一组件实例
  const listRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const observerRef = useRef<ResizeObserver | null>(null);
  const [scrollOffset, setScrollOffset] = useState(0);
  const [viewportWidth, setViewportWidth] = useState(COVER_VIEWPORT_FALLBACK);

  // callback ref：空态切到有清单、容器真正挂载时才绑定 ResizeObserver，避免 [] effect 提前退出
  const attachList = useCallback((node: HTMLDivElement | null) => {
    listRef.current = node;
    observerRef.current?.disconnect();
    observerRef.current = null;
    if (!node) return;
    const sync = () => {
      setScrollOffset(node.scrollLeft);
      setViewportWidth(node.clientWidth);
    };
    sync();
    if (typeof ResizeObserver !== 'undefined') {
      const observer = new ResizeObserver(sync);
      observer.observe(node);
      observerRef.current = observer;
    }
  }, []);

  // 清单切换后同步一次实际滚动位置与视口宽度
  useEffect(() => {
    const container = listRef.current;
    if (!container) return;
    setScrollOffset(container.scrollLeft);
    setViewportWidth(container.clientWidth);
  }, [manifest]);

  // 暂停态按共享 tick 定位主轨视频；播放中不反向改写，避免与原生播放竞争。
  // 切主后 activeTrack 变化，本效果重跑，新元素按当前 tick 落到对应秒数。
  // C-03：React 先换 src 再跑 effect，此刻 video.currentTime 仍是旧轨残留值——换源时必须
  // 无条件 seek 到新轨目标秒（决策逻辑见 sync.ts shouldSeekOnPause），否则旧值恰好接近目标
  // 时写入被跳过，新视频从 0 起播静默失同步。容差统一取 sync 层 2-tick 口径。
  const lastVideoSrcRef = useRef<string | null>(null);
  useEffect(() => {
    if (playing || tick === null || !manifest) return;
    const track = selectTrack(index, activeSlot);
    const video = videoRef.current;
    if (!track || !video) return;
    const { seconds } = videoTimeFromTick(track, tick, manifest.tickRate);
    const sourceChanged = lastVideoSrcRef.current !== track.video;
    lastVideoSrcRef.current = track.video;
    if (
      shouldSeekOnPause({
        sourceChanged,
        currentTime: video.currentTime,
        targetSeconds: seconds,
        toleranceSeconds: DEFAULT_TOLERANCE_TICKS / manifest.tickRate,
      })
    ) {
      video.currentTime = seconds;
    }
  }, [playing, tick, manifest, index, activeSlot]);

  if (!manifest) {
    return (
      <div className="video-bar video-bar-empty">
        <span className="viewport-placeholder-title">录像轨清单未注入</span>
        <span className="viewport-placeholder-sub">
          接入录制产出后，这里按回合列出各路 POV 封面并点击切主；当前只到可视化与逻辑层。
        </span>
        {error ? (
          <span className="video-bar-note" role="status">
            清单拉取失败：{error}
          </span>
        ) : null}
      </div>
    );
  }

  // 只允许主视图那一路挂载视频元素，最多 1 个；其余路数只留封面，不挂 `<video>`
  const mounted = mountedVideoSlots(index, activeSlot);
  const activeTrack = mounted[0] !== undefined ? selectTrack(index, mounted[0]) : undefined;

  // 按可见区间切出本帧应挂载 DOM 的封面；区间外的路数不渲染，不是渲染后再隐藏
  const range = visibleCoverRange(
    scrollOffset,
    COVER_ITEM_WIDTH,
    viewportWidth,
    manifest.tracks.length,
    COVER_OVERSCAN,
  );
  const visibleTracks = sliceTracksByRange(manifest.tracks, range);

  return (
    <div className="video-bar">
      <div className="video-bar-stage">
        {activeTrack ? (
          <video
            ref={videoRef}
            className="video-bar-main"
            playsInline
            preload="none"
            poster={activeTrack.cover}
            src={activeTrack.video}
            // 不自动播放、不带声音；暂停态定位由上方同步效果接管，播放对齐仍属后续同步层
            muted
          />
        ) : (
          <div className="viewport-placeholder">
            <span className="viewport-placeholder-title">当前主视角暂无录像轨</span>
            <span className="viewport-placeholder-sub">该槽位不在本回合清单内；下方封面列出已注入的录像路数。</span>
          </div>
        )}
      </div>

      <div
        ref={attachList}
        className="video-bar-covers"
        aria-label="录像轨封面列表"
        onScroll={(event) => setScrollOffset(event.currentTarget.scrollLeft)}
      >
        {/* 总宽占位层维持 tracks.length * COVER_ITEM_WIDTH 的可滚动宽度，避免虚拟化自锁 */}
        <div
          className="video-bar-covers-track"
          style={{ width: manifest.tracks.length * COVER_ITEM_WIDTH }}
        >
          {visibleTracks.map((track, offset) => (
            <button
              key={track.slot}
              type="button"
              className={`video-cover${track.slot === activeSlot ? ' is-active' : ''}`}
              style={{ left: (range.start + offset) * COVER_ITEM_WIDTH }}
              onClick={() => onSelect(track.slot)}
              title={`P${track.slot}`}
            >
              <img src={track.cover} alt={`P${track.slot} 封面`} loading="lazy" decoding="async" />
              <span className="video-cover-label">P{track.slot}</span>
            </button>
          ))}
        </div>
      </div>

      {error ? (
        <span className="video-bar-note" role="status">
          清单拉取失败：{error}
        </span>
      ) : null}
    </div>
  );
}
