import { create } from 'zustand';
import type { Replay } from '../replay/types.ts';
import { totalTicks } from '../replay/selectors.ts';
import {
  buildTrackIndex,
  parseTrackManifest,
  selectTrack,
  type RecordingTrack,
  type TrackIndex,
  type TrackManifest,
  type TrackSource,
} from '../replay/tracks.ts';
import {
  OVERVIEW_ID,
  buildViews,
  bindAllSources,
  loadedCount as countLoaded,
  rotateView,
  type ViewSlot,
} from './rail.ts';

type AppState = {
  views: ViewSlot[];
  activeView: number;
  replay: Replay | null;
  /** 当前播放头（tick） */
  tick: number;
  playing: boolean;
  /** 播放倍率：0.5 / 1 / 2 / 4 */
  speed: number;
  bindSource: (id: number, source: string) => void;
  setActiveView: (id: number) => void;
  rotate: (step: number) => void;
  loadedCount: () => number;
  loadReplay: (replay: Replay, source: string) => void;
  seekTick: (tick: number) => void;
  advance: (deltaMs: number) => void;
  togglePlay: () => void;
  setSpeed: (speed: number) => void;
  /** 当前回合已注入的录像轨清单；未注入为 null */
  trackManifest: TrackManifest | null;
  /** slot → 轨 的索引，清单注入时建一次；切主只查表，不重建 */
  trackIndex: TrackIndex;
  /** 可注入的清单来源；null 表示尚未接线（本轮测试用静态源喂假清单） */
  trackSource: TrackSource | null;
  /** 最近一次拉清单失败的原因；成功或未接线时为 null */
  trackError: string | null;
  setTrackSource: (source: TrackSource | null) => void;
  setTrackManifest: (manifest: TrackManifest) => void;
  /** 按回合序号从已注入来源拉取清单，校验后落库 */
  fetchTracks: (roundIndex: number) => Promise<void>;
  /** 当前主视图对应的录像轨；主槽不在清单里时为 undefined */
  activeTrack: () => RecordingTrack | undefined;
};

/** 清单请求序号：后发起的请求优先，慢响应不覆盖新回合 */
let trackFetchSeq = 0;

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const useAppStore = create<AppState>((set, get) => ({
  views: buildViews(),
  activeView: OVERVIEW_ID,
  replay: null,
  tick: 0,
  playing: false,
  speed: 1,
  trackManifest: null,
  trackIndex: new Map(),
  trackSource: null,
  trackError: null,

  bindSource: (id, source) =>
    set((state) => ({
      views: state.views.map((view) => (view.id === id ? { ...view, source } : view)),
    })),

  setActiveView: (id) => set({ activeView: id }),

  rotate: (step) => set((state) => ({ activeView: rotateView(state.views, state.activeView, step) })),

  loadedCount: () => countLoaded(get().views),

  loadReplay: (replay, source) => {
    // 换回放即作废上一份回放的录像轨清单、索引与错误；同时让在途的清单请求失效
    ++trackFetchSeq;
    set((state) => ({
      replay,
      tick: replay.rounds[0]?.startTick ?? 0,
      playing: false,
      views: bindAllSources(state.views, source),
      trackManifest: null,
      trackIndex: new Map(),
      trackError: null,
    }));
  },

  seekTick: (tick) => {
    const replay = get().replay;
    if (!replay || !Number.isFinite(tick)) return;
    set({ tick: Math.min(Math.max(0, Math.round(tick)), totalTicks(replay)) });
  },

  advance: (deltaMs) => {
    const { replay, tick, playing, speed } = get();
    if (!replay || !playing) return;
    const end = totalTicks(replay);
    // 任一输入非法时绝不把 NaN / 负倍率写进播放头，退回安全值并停止播放
    if (
      !Number.isFinite(deltaMs) ||
      deltaMs < 0 ||
      !Number.isFinite(tick) ||
      !Number.isFinite(speed) ||
      speed <= 0 ||
      !Number.isFinite(end)
    ) {
      const safeStart = Number.isFinite(replay.rounds[0]?.startTick)
        ? (replay.rounds[0]?.startTick ?? 0)
        : 0;
      const safeTick = Number.isFinite(tick)
        ? Math.min(Math.max(0, Math.round(tick)), Math.max(0, end))
        : safeStart;
      set({
        tick: safeTick,
        playing: false,
        speed: Number.isFinite(speed) && speed > 0 ? speed : 1,
      });
      return;
    }
    const next = tick + (deltaMs / 1000) * replay.tickRate * speed;
    if (!Number.isFinite(next) || next >= end) {
      set({ tick: end, playing: false });
      return;
    }
    set({ tick: next });
  },

  togglePlay: () => set((state) => ({ playing: !state.playing })),

  setSpeed: (speed) => {
    if (!Number.isFinite(speed) || speed <= 0) return;
    set({ speed });
  },

  setTrackSource: (source) => {
    ++trackFetchSeq;
    set({
      trackSource: source,
      trackManifest: null,
      trackIndex: new Map(),
      trackError: null,
    });
  },

  // 索引在清单注入这一刻构建一次；切主路径只做 Map 查表，不再重解析或重排清单
  setTrackManifest: (manifest) =>
    set({ trackManifest: manifest, trackIndex: buildTrackIndex(manifest), trackError: null }),

  fetchTracks: async (roundIndex) => {
    const source = get().trackSource;
    if (!source) return;
    // 递增序号：慢响应回来时若已有更新的请求，就丢弃，避免旧回合一帧把新回合顶掉
    const seq = ++trackFetchSeq;
    try {
      const raw = await source.list(roundIndex);
      if (seq !== trackFetchSeq) return;
      get().setTrackManifest(parseTrackManifest(raw));
    } catch (error) {
      if (seq !== trackFetchSeq) return;
      // 拉取失败不留上一份回合的轨，避免显示与当前回合不符的旧清单
      set({ trackManifest: null, trackIndex: new Map(), trackError: errorText(error) });
    }
  },

  activeTrack: () => selectTrack(get().trackIndex, get().activeView),
}));
