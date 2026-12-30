import { Application, Container, Graphics, Sprite, Texture } from 'pixi.js';
import { useEffect, useRef, useState } from 'react';
import { TEAM_COLOR, directionVector, hpColor } from '../replay/geometry.ts';
import { loadRadarImage } from '../replay/radar.ts';
import { frameIndexAt } from '../replay/selectors.ts';
import type { Replay, TeamSide } from '../replay/types.ts';

type Props = {
  replay: Replay;
  tick: number;
  /** 被左栏选中的选手槽位；0 表示 2D 总览，不高亮任何一人 */
  focusSlot: number;
};

const PAD = 14;
const TRAIL_FRAMES = 18;

/** Pixi 场景：所有图形对象常驻复用，切 tick 只 clear + 重绘，避免每帧 destroy 重建 */
type BoardScene = {
  app: Application;
  base: Graphics;
  grid: Graphics;
  sites: Graphics;
  radarSprite: Sprite;
  border: Graphics;
  trails: Record<TeamSide, Graphics>;
  players: Container;
  playerGraphics: Map<number, Graphics>;
  radarImage: HTMLImageElement | null;
  radarTexture: Texture | null;
  staticSize: { width: number; height: number } | null;
  staticHasRadar: boolean;
};

function finite(value: number | undefined, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function createScene(app: Application): BoardScene {
  return {
    app,
    base: new Graphics(),
    grid: new Graphics(),
    sites: new Graphics(),
    radarSprite: new Sprite(Texture.EMPTY),
    border: new Graphics(),
    trails: { t: new Graphics(), ct: new Graphics() },
    players: new Container(),
    playerGraphics: new Map(),
    radarImage: null,
    radarTexture: null,
    staticSize: null,
    staticHasRadar: false,
  };
}

/** 切底图或卸载时释放上一张雷达 Texture（skipCache 创建，显式销毁） */
function destroyScene(scene: BoardScene): void {
  if (scene.radarTexture) {
    scene.radarSprite.texture = Texture.EMPTY;
    scene.radarTexture.destroy(true);
    scene.radarTexture = null;
    scene.radarImage = null;
  }
  scene.playerGraphics.clear();
}

function syncRadarTexture(scene: BoardScene, radar: HTMLImageElement | null): void {
  if (scene.radarImage === radar) return;
  if (scene.radarTexture) {
    scene.radarSprite.texture = Texture.EMPTY;
    scene.radarTexture.destroy(true);
    scene.radarTexture = null;
    scene.radarImage = null;
  }
  if (!radar) return;
  // 跳过全局 TextureCache，引用保存在 scene 上，切图/卸载时统一 destroy(true)
  const texture = Texture.from(radar, true);
  scene.radarTexture = texture;
  scene.radarImage = radar;
  scene.radarSprite.texture = texture;
}

/**
 * 2D 回放板面：地图底格 + 十人点位 + 朝向 + 血量 + 轨迹。
 * 坐标来自 `Replay` 的归一化值，绘制时翻转 y 轴（数据原点在左下）。
 */
export function ReplayBoard({ replay, tick, focusSlot }: Props) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const sceneRef = useRef<BoardScene | null>(null);
  const [radar, setRadar] = useState<HTMLImageElement | null>(null);
  /** 底图 / 画布初始化失败时的可见提示；成功时清空 */
  const [note, setNote] = useState<string | null>(null);
  // 初始化是异步的，用 ref 保存最新入参，init 完成后补画一帧
  const latestRef = useRef({ replay, tick, focusSlot, radar });
  latestRef.current = { replay, tick, focusSlot, radar };

  // 换地图就换底图；取不到就留在网格上，并给出可见原因
  useEffect(() => {
    let cancelled = false;
    setRadar(null);
    setNote(null);
    loadRadarImage(replay.map)
      .then((url) => {
        if (cancelled) return;
        if (!url) {
          setNote(`没取到 ${replay.map} 的雷达底图，先按网格显示`);
          return;
        }
        const image = new Image();
        image.onload = () => {
          if (!cancelled) setRadar(image);
        };
        image.onerror = () => {
          if (!cancelled) setNote('雷达底图解码失败，先按网格显示');
        };
        image.src = url;
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setNote(`雷达底图加载失败：${error instanceof Error ? error.message : String(error)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [replay.map]);

  // Pixi Application 只初始化一次：总览↔POV 切换不再销毁重建画布
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    let disposed = false;
    let ready = false;
    let scene: BoardScene | null = null;
    const app = new Application();

    const boot = async () => {
      try {
        await app.init({
          backgroundAlpha: 0,
          antialias: true,
          resizeTo: host,
          autoDensity: true,
          resolution: window.devicePixelRatio || 1,
        });

        if (disposed) {
          app.destroy(true);
          return;
        }

        host.appendChild(app.canvas);
        scene = createScene(app);
        app.stage.addChild(
          scene.base,
          scene.grid,
          scene.sites,
          scene.radarSprite,
          scene.border,
          scene.trails.t,
          scene.trails.ct,
          scene.players,
        );
        sceneRef.current = scene;
        ready = true;

        // 画布绝对定位由 CSS 控制，这里按宿主真实尺寸显式设定一次渲染尺寸
        const width = Math.max(1, Math.round(host.clientWidth));
        const height = Math.max(1, Math.round(host.clientHeight));
        app.renderer.resize(width, height);

        const latest = latestRef.current;
        paintScene(scene, latest.replay, latest.tick, latest.focusSlot, latest.radar);
      } catch (error) {
        // WebGL / WebGPU 起不来时别只留一块白：把原因显示出来
        setNote(`盘面初始化失败：${error instanceof Error ? error.message : String(error)}`);
      }
    };

    void boot();

    return () => {
      disposed = true;
      if (ready && scene) {
        destroyScene(scene);
        sceneRef.current = null;
        app.destroy(true);
      }
    };
  }, []);

  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    paintScene(scene, replay, tick, focusSlot, radar);
  }, [replay, tick, focusSlot, radar]);

  // 窗口尺寸变化后画布会被拉伸，需要按新尺寸重画
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const observer = new ResizeObserver(() => {
      const scene = sceneRef.current;
      if (!scene) return;
      const width = Math.max(1, Math.round(host.clientWidth));
      const height = Math.max(1, Math.round(host.clientHeight));
      scene.app.renderer.resize(width, height);
      const latest = latestRef.current;
      paintScene(scene, latest.replay, latest.tick, latest.focusSlot, latest.radar);
    });
    observer.observe(host);
    return () => observer.disconnect();
  }, []);

  return (
    <div className="replay-board" ref={hostRef} aria-label="2D 回放板面" data-tick={Math.round(tick)}>
      {note ? (
        <span className="board-note" role="status">
          {note}
        </span>
      ) : null}
    </div>
  );
}

function paintScene(
  scene: BoardScene,
  replay: Replay,
  tick: number,
  focusSlot: number,
  radar: HTMLImageElement | null,
) {
  syncRadarTexture(scene, radar);

  const { app, base, grid, sites, radarSprite, border, trails, players } = scene;
  const width = app.screen.width;
  const height = app.screen.height;
  if (width < 32 || height < 32) return;

  // 雷达图是正方形：按短边取一个居中的方块，人点与底图共用同一套换算
  const box = Math.min(width, height) - 2 * PAD;
  const left = (width - box) * 0.5;
  const top = (height - box) * 0.5;
  const toPx = (x: number, y: number) => ({
    px: left + x * box,
    py: top + (1 - y) * box,
  });

  const hasRadar = Boolean(radar && scene.radarTexture);
  const size = scene.staticSize;
  if (!size || size.width !== width || size.height !== height || scene.staticHasRadar !== hasRadar) {
    // 背景 / 网格 / 边框仅在尺寸或底图模式变化时重绘
    base.clear().roundRect(0, 0, width, height, 6).fill({ color: 0x0c1117, alpha: 1 });
    border.clear().roundRect(left, top, box, box, 4).stroke({ width: 1, color: 0x24303f, alpha: 1 });
    grid.clear();
    sites.clear();
    if (!hasRadar) {
      const step = Math.max(22, Math.round(box / 14));
      for (let px = left; px <= left + box + 0.5; px += step) {
        grid.moveTo(px, top).lineTo(px, top + box);
      }
      for (let py = top; py <= top + box + 0.5; py += step) {
        grid.moveTo(left, py).lineTo(left + box, py);
      }
      grid.stroke({ width: 1, color: 0x24303f, alpha: 0.55 });

      for (const site of [
        { x: 0.66, y: 0.26, color: 0xd29922 },
        { x: 0.18, y: 0.18, color: 0x4c9aff },
      ]) {
        const a = toPx(site.x, site.y);
        const b = toPx(site.x + 0.16, site.y + 0.14);
        sites.rect(a.px, a.py, b.px - a.px, b.py - a.py).fill({ color: site.color, alpha: 0.07 });
        sites
          .rect(a.px, a.py, b.px - a.px, b.py - a.py)
          .stroke({ width: 1, color: site.color, alpha: 0.35 });
      }
    }
    scene.staticSize = { width, height };
    scene.staticHasRadar = hasRadar;
  }

  radarSprite.visible = hasRadar;
  grid.visible = !hasRadar;
  sites.visible = !hasRadar;
  if (hasRadar) {
    radarSprite.x = left;
    radarSprite.y = top;
    radarSprite.width = box;
    radarSprite.height = box;
  }

  const index = frameIndexAt(replay, tick);
  const frame = index >= 0 ? replay.frames[index] : undefined;
  trails.t.clear();
  trails.ct.clear();
  for (const g of scene.playerGraphics.values()) g.visible = false;
  if (!frame) return;
  const teams = new Map(replay.players.map((player) => [player.slot, player.team]));

  // 轨迹：往回取 TRAIL_FRAMES 帧，按阵营复用两条常驻 Graphics
  const from = Math.max(0, index - TRAIL_FRAMES);
  for (const player of frame.players) {
    const trail = trails[teams.get(player.slot) ?? 't'];
    let started = false;
    for (let i = from; i <= index; i += 1) {
      const sampleFrame = replay.frames[i];
      if (!sampleFrame) continue;
      const sample = sampleFrame.players.find((item) => item.slot === player.slot);
      if (!sample || !sample.alive) {
        started = false;
        continue;
      }
      const p = toPx(finite(sample.x, 0.5), finite(sample.y, 0.5));
      if (!started) {
        trail.moveTo(p.px, p.py);
        started = true;
      } else {
        trail.lineTo(p.px, p.py);
      }
    }
  }
  trails.t.stroke({ width: 1, color: TEAM_COLOR.t, alpha: 0.4 });
  trails.ct.stroke({ width: 1, color: TEAM_COLOR.ct, alpha: 0.4 });

  for (const player of frame.players) {
    const team = teams.get(player.slot) ?? 't';
    const p = toPx(finite(player.x, 0.5), finite(player.y, 0.5));
    let dot = scene.playerGraphics.get(player.slot);
    if (!dot) {
      dot = new Graphics();
      scene.playerGraphics.set(player.slot, dot);
      players.addChild(dot);
    }
    dot.visible = true;
    dot.clear();

    dot.circle(p.px, p.py, player.alive ? 6 : 3.5).fill({
      color: player.alive ? TEAM_COLOR[team] : 0x55606c,
      alpha: player.alive ? 1 : 0.6,
    });

    if (player.alive) {
      // hp / dir 可能来自未严格校验的外部 JSON：非有限值一律兜底，避免 NaN 坐标破坏画布
      const hp = Math.max(0, Math.min(100, finite(player.hp, 0)));
      const dir = finite(player.dir, 0);
      const v = directionVector(dir);
      const tipX = p.px + v.dx * 13;
      const tipY = p.py + v.dy * 13;
      const perpX = -v.dy * 3.4;
      const perpY = v.dx * 3.4;
      dot
        .poly([p.px, p.py, tipX + perpX, tipY + perpY, tipX - perpX, tipY - perpY])
        .fill({ color: TEAM_COLOR[team], alpha: 0.85 });

      dot.rect(p.px - 8, p.py - 13, 16, 3).fill({ color: 0x101820, alpha: 0.9 });
      dot.rect(p.px - 8, p.py - 13, 16 * (hp / 100), 3).fill({ color: hpColor(hp), alpha: 1 });

      if (player.slot === focusSlot) {
        dot.circle(p.px, p.py, 10).stroke({ width: 1.5, color: 0xffffff, alpha: 0.9 });
      }
    }
  }
}
