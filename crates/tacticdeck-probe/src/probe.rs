use source2_demo::proto::CSvcMsgServerInfo;
use std::collections::{BTreeMap, BTreeSet};

/// 游戏事件里的整数取值
fn event_u8(ge: &GameEvent, key: &str) -> Option<u8> {
    ge.get_value(key).ok()?.try_into().ok()
}

fn event_u32(ge: &GameEvent, key: &str) -> Option<u32> {
    ge.get_value(key).ok()?.try_into().ok()
}

fn event_bool(ge: &GameEvent, key: &str) -> Option<bool> {
    ge.get_value(key).ok()?.try_into().ok()
}

/// 一帧里的一行原始数据：槽位、世界 x、世界 y、朝向、血量、是否存活
pub type RawRow = (u8, f32, f32, f32, i32, bool);

/// Source 2 格子边长（Hammer 单位）：2^9
pub const CELL_SIZE: f32 = 512.0;
/// 世界可寻址范围的一半：格子网格从 -WORLD_HALF 开始
pub const WORLD_HALF: f32 = 16384.0;
/// 花名册上限：十人 POV 契约只有 1..=10 号槽位
const MAX_ROSTER: usize = 10;
/// 花名册已齐时按 raw tick 定期同步 entity index 的间隔（未齐时每个采样 tick 都同步）
const ROSTER_SYNC_TICKS: u32 = 16;

/// 把「格子编号 + 格内偏移」还原成世界坐标：cell * CELL_SIZE - WORLD_HALF + offset
pub fn cell_to_world(cell: u16, offset: f32) -> f32 {
    f32::from(cell) * CELL_SIZE - WORLD_HALF + offset
}

/// 收口回合结束 tick，保证不会早于该回合起点
fn round_end_tick(tick: u32, start_tick: u32) -> u32 {
    tick.max(start_tick)
}

/// 一行原始采样能否参与 bounds 统计与成帧：必须十人齐全且坐标/朝向有效
pub fn valid_raw_row(row: &[RawRow]) -> bool {
    row.len() == MAX_ROSTER
        && row
            .iter()
            .all(|(_, x, y, dir, _, _)| x.is_finite() && y.is_finite() && dir.is_finite())
}

/// 只从「十人齐全且坐标合理」的行统计世界坐标包围盒，避免丢弃行污染 bounds
pub fn bounds_of_rows(rows: &[(u32, Vec<RawRow>)]) -> Option<[f32; 4]> {
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut found = false;
    for (_, row) in rows {
        if !valid_raw_row(row) {
            continue;
        }
        found = true;
        for (_, x, y, _, _, _) in row {
            bounds[0] = bounds[0].min(*x);
            bounds[1] = bounds[1].min(*y);
            bounds[2] = bounds[2].max(*x);
            bounds[3] = bounds[3].max(*y);
        }
    }
    found.then_some(bounds)
}

/// 花名册里的一名选手：以稳定的 m_steamID 为键，controller_key 随重连更新，slot 不变
#[derive(Clone, Debug, PartialEq, Eq)]
struct Roster {
    /// m_steamID（0 / 缺失时为 None，退回用名字+阵营配对）
    steam_id: Option<u64>,
    controller_key: u32,
    slot: u8,
    name: String,
    team: String,
}

/// 从当前 tick 的 CCSPlayerController 实体读出的候选选手
#[derive(Clone, Debug)]
struct RosterCandidate {
    steam_id: Option<u64>,
    controller_key: u32,
    name: String,
    team: String,
}

#[derive(Default)]
struct RoundAcc {
    start_tick: u32,
    end_tick: u32,
    winner: Option<String>,
}

#[derive(Default)]
struct Probe {
    step: u32,
    tick_rate: f64,
    map: String,
    roster: Vec<Roster>,
    rounds: Vec<RoundAcc>,
    current_round: Option<usize>,
    events: Vec<KillEvent>,
    unmapped_kills: u32,
    world_kills: u32,
    /// 槽位 → 最后一次已知的世界坐标与朝向，死亡后角色实体解绑时沿用
    last_pos: BTreeMap<u8, (f32, f32, f32)>,
    bounds: Option<[f32; 4]>,
    /// 采样得到的原始世界坐标，等解析完拿到全局包围盒再归一化
    raw_frames: Vec<(u32, Vec<RawRow>)>,
    /// 调试用：只打印第一次见到的事件名
    seen_events: Vec<String>,
}

impl Probe {
    fn slot_for(&self, controller_key: u32) -> Option<u8> {
        self.roster
            .iter()
            .find(|r| r.controller_key == controller_key)
            .map(|r| r.slot)
    }

    fn team_name(team: u8) -> Option<&'static str> {
        match team {
            2 => Some("t"),
            3 => Some("ct"),
            _ => None,
        }
    }

    /// 逐个实体安全读取花名册候选：上游 `get_property` 遇到 schema 不合会 panic，
    /// 这里把单实体读取包进 catch_unwind，坏实体跳过而不中断整份名单。
    fn read_candidate(entity: &Entity) -> Option<RosterCandidate> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let name: String = try_property!(entity, String, "m_iszPlayerName")?;
            if name.trim().is_empty() {
                return None;
            }
            let team_byte: u8 = try_property!(entity, u8, "m_iTeamNum")?;
            let team = Probe::team_name(team_byte)?;
            let steam_id: Option<u64> = try_property!(entity, u64, "m_steamID").filter(|id| *id != 0);
            Some(RosterCandidate {
                steam_id,
                controller_key: entity.index(),
                name,
                team: team.to_string(),
            })
        }))
        .ok()
        .flatten()
    }

    /// 按 m_steamID（无 steamID 时按名字+阵营）补齐/校正花名册。
    /// 全程在局部 Vec 上构造，只有完整成功才一次性替换 self.roster，
    /// 避免异常导致残缺花名册被永久固化。
    fn sync_roster(&mut self, ctx: &Context) -> bool {
        let mut candidates = Vec::new();
        for entity in ctx.entities().iter() {
            if entity.class().name() != "CCSPlayerController" {
                continue;
            }
            if let Some(candidate) = Probe::read_candidate(entity) {
                candidates.push(candidate);
            }
        }
        candidates.sort_by_key(|c| c.controller_key);
        if std::env::var("TACTICDECK_DEBUG_ROSTER").is_ok() {
            eprintln!("控制器候选 {} 人：{candidates:?}", candidates.len());
        }
        let next = apply_roster_sync(&self.roster, candidates);
        self.roster = next;
        !self.roster.is_empty()
    }

    fn sample(&mut self, ctx: &Context) {
        let roster = self.roster.clone();
        let mut row = Vec::with_capacity(MAX_ROSTER);
        for member in &roster {
            let Some(controller) = ctx
                .entities()
                .iter()
                .find(|e| e.index() == member.controller_key)
            else {
                continue;
            };
            let pawn_handle = safe_pawn_handle(controller);
            // 句柄 0 是空句柄：get_by_handle 会按低 14 位取到 0 号 CWorld 实体，
            // 所以仅在 handle != 0 且实体确实是 pawn 时才采用，否则走反查兜底。
            let pawn = (pawn_handle != 0)
                .then(|| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        ctx.entities().get_by_handle(pawn_handle as usize).ok()
                    }))
                    .ok()
                    .flatten()
                })
                .flatten()
                .filter(|e| is_pawn_entity(e))
                .or_else(|| find_pawn_by_controller(ctx, member.controller_key));
            let Some(pawn) = pawn else {
                // 角色实体解绑（一般是已经阵亡），沿用最后已知位置
                if let Some((x, y, dir)) = self.last_pos.get(&member.slot).copied() {
                    row.push((member.slot, x, y, dir, 0, false));
                }
                continue;
            };
            let (world_x, world_y, yaw, hp, alive) = match std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| read_pawn(pawn)),
            ) {
                Ok(values) => values,
                // 某个字段在这个 demo 里读不通：这一帧跳过这名选手，别把整个解析线程带崩
                Err(_) => continue,
            };
            self.last_pos
                .insert(member.slot, (world_x, world_y, yaw));
            row.push((member.slot, world_x, world_y, yaw, hp, alive));
        }
        if row.is_empty() {
            return;
        }
        if row.len() != MAX_ROSTER && std::env::var("TACTICDECK_DEBUG_ROWS").is_ok() {
            let have: Vec<u8> = row.iter().map(|(slot, ..)| *slot).collect();
            eprintln!("tick {} 只有 {} 人：{have:?}", ctx.tick(), row.len());
        }
        // bounds 只累计完整且坐标有效的行，与 build_frames 的筛选口径一致
        if valid_raw_row(&row) {
            let bounds = self.bounds.get_or_insert([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
            for (_, x, y, _, _, _) in &row {
                bounds[0] = bounds[0].min(*x);
                bounds[1] = bounds[1].min(*y);
                bounds[2] = bounds[2].max(*x);
                bounds[3] = bounds[3].max(*y);
            }
        }
        self.raw_frames.push((ctx.tick(), row));
    }

    /// 只记录回合内的击杀，热身/回合外死亡不计入 events 与统计
    fn record_death(&mut self, tick: u32, victim_key: u32, attacker_key: u32, headshot: bool) {
        if self.current_round.is_none() {
            return;
        }
        if attacker_key == 0 || attacker_key == victim_key {
            // 环境致死或自杀：本来就没有击杀者，单独计数
            self.world_kills += 1;
            return;
        }
        match (self.slot_for(attacker_key), self.slot_for(victim_key)) {
            (Some(killer), Some(victim)) => self.events.push(KillEvent {
                tick,
                killer,
                victim,
                headshot,
            }),
            _ => self.unmapped_kills += 1,
        }
    }
}

/// 按稳定键把当前 tick 的候选合并进已有花名册，返回新的完整名单（不改传入值）
fn apply_roster_sync(existing: &[Roster], candidates: Vec<RosterCandidate>) -> Vec<Roster> {
    let mut roster = existing.to_vec();
    let mut seen = BTreeSet::new();
    for candidate in candidates {
        let key = match candidate.steam_id {
            Some(id) => format!("steam:{id}"),
            None => format!("name:{}:{}", candidate.name, candidate.team),
        };
        if !seen.insert(key) {
            continue;
        }
        let matched = roster.iter().position(|r| match (r.steam_id, candidate.steam_id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => r.name == candidate.name && r.team == candidate.team,
            _ => false,
        });
        if let Some(index) = matched {
            // 重连后 controller entity index 变了，但 slot 必须保持不变
            roster[index].controller_key = candidate.controller_key;
            roster[index].name = candidate.name;
            roster[index].team = candidate.team;
            continue;
        }
        let Some(slot) = next_free_slot(&roster, &candidate.team) else {
            eprintln!("名单超过 {MAX_ROSTER} 人，忽略后续选手：{}", candidate.name);
            continue;
        };
        roster.push(Roster {
            steam_id: candidate.steam_id,
            controller_key: candidate.controller_key,
            slot,
            name: candidate.name,
            team: candidate.team,
        });
    }
    roster.sort_by_key(|r| r.slot);
    roster
}

/// 优先分配本阵营的 5 个槽位（T=1..5，CT=6..10），本阵营满了再补其余空槽
fn next_free_slot(roster: &[Roster], team: &str) -> Option<u8> {
    let used: BTreeSet<u8> = roster.iter().map(|r| r.slot).collect();
    let preferred = if team == "t" { 1..=5 } else { 6..=10 };
    preferred.chain(1..=MAX_ROSTER as u8).find(|slot| !used.contains(slot))
}

/// 安全读 `m_hPlayerPawn`，属性读取 panic 时当空句柄处理
fn safe_pawn_handle(entity: &Entity) -> u32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        try_property!(entity, u32, "m_hPlayerPawn")
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

fn is_pawn_class_name(name: &str) -> bool {
    matches!(name, "C_CSPlayerPawn" | "CCSPlayerPawn")
}

fn is_pawn_entity(entity: &Entity) -> bool {
    is_pawn_class_name(entity.class().name())
}

/// 从 pawn 实体读出世界坐标、朝向、血量、存活与否
fn read_pawn(pawn: &Entity) -> (f32, f32, f32, i32, bool) {
    let cell_x: u16 =
        try_property!(pawn, u16, "CBodyComponent.m_skeletonInstance.m_vecOrigin.m_cellX")
            .unwrap_or_default();
    let vec_x: f32 =
        try_property!(pawn, f32, "CBodyComponent.m_skeletonInstance.m_vecOrigin.m_vecX")
            .unwrap_or_default();
    let cell_y: u16 =
        try_property!(pawn, u16, "CBodyComponent.m_skeletonInstance.m_vecOrigin.m_cellY")
            .unwrap_or_default();
    let vec_y: f32 =
        try_property!(pawn, f32, "CBodyComponent.m_skeletonInstance.m_vecOrigin.m_vecY")
            .unwrap_or_default();
    let hp: i32 = try_property!(pawn, i32, "m_iHealth").unwrap_or(0);
    let life: u8 = try_property!(pawn, u8, "m_lifeState").unwrap_or(0);
    let angles: [f32; 3] =
        try_property!(pawn, [f32; 3], "m_angEyeAngles").unwrap_or([0.0, 0.0, 0.0]);

    // Source 2 的世界坐标是「格子 + 格内偏移」两段式存的：格子边长 512，
    // 世界原点在 -16384（格子网格以世界原点为中心）。少了这一步坐标会整体偏掉。
    let world_x = cell_to_world(cell_x, vec_x);
    let world_y = cell_to_world(cell_y, vec_y);
    (world_x, world_y, angles[1], hp, life == 0 && hp > 0)
}

/// 实体句柄低 14 位才是实体序号
fn handle_entity_index(handle: u32) -> usize {
    (handle as usize) & 0x3fff
}

/// 扫全场的 player pawn，找出 `m_hController` 指向这名控制器的那个
///
/// 不同版本的 demo 里 pawn 的字段名不完全一致，缺字段时上游库会 panic，
/// 所以这里把单次属性读取包进 `catch_unwind`，读不到就当它不是目标。
fn find_pawn_by_controller(ctx: &Context, controller_key: u32) -> Option<&Entity> {
    ctx.entities().iter().find(|e| {
        is_pawn_entity(e)
            && controller_handle_of(e).is_some_and(|h| handle_entity_index(h) == controller_key as usize)
    })
}

/// 读 pawn 的 `m_hController`，读不到或字库对不上时返回 None 而不是让解析线程崩掉
fn controller_handle_of(entity: &Entity) -> Option<u32> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        try_property!(entity, u32, "m_hController")
    }))
    .ok()
    .flatten()
}

impl Observer for Probe {
    fn interests(&self) -> Interests {
        Interests::TICK_START
            | Interests::ENTITY_STATE
            | Interests::BASE_GAME_EVENT
            | Interests::SVC_MESSAGE
            | Interests::REPLAY_END
    }

    fn on_svc_message(
        &mut self,
        _ctx: &Context,
        msg_type: SvcMessages,
        msg: &[u8],
    ) -> ObserverResult {
        if msg_type == SvcMessages::SvcServerInfo {
            match CSvcMsgServerInfo::decode(msg) {
                Ok(info) => {
                    if let Some(map) = info.map_name {
                        self.map = map;
                    }
                    if let Some(interval) = info.tick_interval.filter(|value| *value > 0.0) {
                        self.tick_rate = 1.0 / interval as f64;
                    }
                }
                Err(error) => eprintln!("服务端信息解析失败: {error}"),
            }
        }
        Ok(())
    }

    fn on_tick_start(&mut self, ctx: &Context) -> ObserverResult {
        let tick = ctx.tick();
        if tick == u32::MAX {
            return Ok(());
        }
        if self.step == 0 {
            self.step = 8;
        }
        if self.tick_rate <= 0.0 {
            self.tick_rate = 64.0;
        }
        if !tick.is_multiple_of(self.step) {
            return Ok(());
        }
        // 以 m_steamID 持续补齐/校正花名册与 entity index 映射
        if self.roster.len() < MAX_ROSTER || tick.is_multiple_of(ROSTER_SYNC_TICKS) {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.sync_roster(ctx)))
                .unwrap_or(false);
            if !ok {
                return Ok(());
            }
        }
        if self.current_round.is_none() {
            return Ok(());
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.sample(ctx)));
        Ok(())
    }

    fn on_game_event(&mut self, ctx: &Context, ge: &GameEvent) -> ObserverResult {
        let tick = ctx.tick();
        if std::env::var("TACTICDECK_DEBUG_EVENTS").is_ok() {
            let name = ge.name().to_string();
            if !self.seen_events.contains(&name) {
                eprintln!("事件 {name} @ {tick}");
                self.seen_events.push(name);
            }
        }
        match ge.name() {
            // CS2 用 round_prestart / round_officially_ended；CS:GO 老名字一起接住
            "round_start" | "round_prestart" => {
                // 上一回合如果没等到结束事件（中途重启、录像截断），就在这里收口
                if let Some(idx) = self.current_round
                    && self.rounds[idx].end_tick == 0
                {
                    self.rounds[idx].end_tick = round_end_tick(tick, self.rounds[idx].start_tick);
                }
                self.rounds.push(RoundAcc {
                    start_tick: tick,
                    end_tick: 0,
                    winner: None,
                });
                self.current_round = Some(self.rounds.len() - 1);
            }
            "round_end" | "round_officially_ended" => {
                let winner = event_u8(ge, "winner")
                    .and_then(Probe::team_name)
                    .map(|w| w.to_string());
                if let Some(idx) = self.current_round {
                    self.rounds[idx].end_tick = round_end_tick(tick, self.rounds[idx].start_tick);
                    self.rounds[idx].winner = winner;
                }
                self.current_round = None;
            }
            "player_death" => {
                let Some(victim_key) = event_u32(ge, "userid") else {
                    return Ok(());
                };
                let attacker_key = event_u32(ge, "attacker").unwrap_or(0);
                let headshot = event_bool(ge, "headshot").unwrap_or(false);
                self.record_death(tick, victim_key, attacker_key, headshot);
            }
            _ => {}
        }
        Ok(())
    }

    fn on_stop(&mut self, ctx: &Context) -> ObserverResult {
        // 归一化放到 main 里做：那里才知道有没有地图标定文件
        self.raw_frames.sort_by_key(|(tick, _)| *tick);
        self.bounds = bounds_of_rows(&self.raw_frames);
        if let Some(last) = self.rounds.last_mut()
            && last.end_tick == 0
        {
            // 用解析结束 tick 收口，避免最后采样帧早于 start_tick 导致 end_tick < start_tick
            last.end_tick = round_end_tick(ctx.tick(), last.start_tick);
        }
        Ok(())
    }
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    fn candidate(steam_id: Option<u64>, controller_key: u32, name: &str, team: &str) -> RosterCandidate {
        RosterCandidate {
            steam_id,
            controller_key,
            name: name.to_string(),
            team: team.to_string(),
        }
    }

    fn entry(steam_id: Option<u64>, controller_key: u32, slot: u8, name: &str, team: &str) -> Roster {
        Roster {
            steam_id,
            controller_key,
            slot,
            name: name.to_string(),
            team: team.to_string(),
        }
    }

    fn ten_candidates() -> Vec<RosterCandidate> {
        (1..=5u32)
            .map(|i| candidate(Some(1000 + u64::from(i)), i, &format!("T{i}"), "t"))
            .chain(
                (6..=10u32)
                    .map(|i| candidate(Some(1000 + u64::from(i)), i, &format!("CT{i}"), "ct")),
            )
            .collect()
    }

    #[test]
    fn roster_assigns_t_1_to_5_ct_6_to_10() {
        let roster = apply_roster_sync(&[], ten_candidates());
        assert_eq!(roster.len(), 10);
        let slots: Vec<u8> = roster.iter().map(|r| r.slot).collect();
        assert_eq!(slots, (1..=10).collect::<Vec<_>>());
        assert!(roster[..5].iter().all(|r| r.team == "t"));
        assert!(roster[5..].iter().all(|r| r.team == "ct"));
    }

    #[test]
    fn roster_reconnect_keeps_slot_and_updates_controller_key_by_steam_id() {
        let initial = apply_roster_sync(&[], ten_candidates());
        let mut tick_candidates = ten_candidates();
        // 3 号选手重连：entity index 由 3 变成 23，名字也改了
        tick_candidates[2] = candidate(Some(1003), 23, "T3-new", "t");
        let updated = apply_roster_sync(&initial, tick_candidates);
        assert_eq!(updated.len(), 10);
        assert_eq!(updated[2].controller_key, 23);
        assert_eq!(updated[2].name, "T3-new");
        assert_eq!(updated[2].slot, 3, "slot 必须保持不变");
        assert_eq!(updated[2].steam_id, Some(1003));
    }

    #[test]
    fn roster_partial_sync_fills_missing_players_without_changing_existing() {
        let initial = apply_roster_sync(&[], ten_candidates());
        // 只有 9 人在线，另一个人的 steamID 尚未同步到
        let mut partial = ten_candidates();
        partial.remove(7);
        let synced = apply_roster_sync(&initial, partial);
        assert_eq!(synced.len(), 10, "已建立的 slot 不应丢失");
        assert_eq!(synced[7].slot, 8);
        assert_eq!(synced[7].controller_key, 8);
    }

    #[test]
    fn roster_adds_new_player_into_free_slot() {
        let initial = apply_roster_sync(&[], ten_candidates());
        // 假设某个选手彻底离线，花名册只保留 9 人（slot 8 空出来）
        let reduced: Vec<Roster> = initial
            .into_iter()
            .filter(|r| r.slot != 8)
            .collect();
        assert_eq!(reduced.len(), 9);
        let with_new = apply_roster_sync(
            &reduced,
            vec![candidate(Some(2008), 88, "CT8-new", "ct")],
        );
        assert_eq!(with_new.len(), 10);
        assert_eq!(with_new[7].slot, 8, "CT 新选手补进 CT 侧空槽");
        assert_eq!(with_new[7].steam_id, Some(2008));
        assert_eq!(with_new[7].controller_key, 88);
        // 已有选手 slot 不变
        for r in &reduced {
            assert_eq!(with_new.iter().find(|x| x.steam_id == r.steam_id).unwrap().slot, r.slot);
        }
    }

    #[test]
    fn roster_without_steam_id_pairs_by_name_and_team() {
        let initial = apply_roster_sync(
            &[],
            vec![candidate(None, 1, "BotA", "t"), candidate(None, 2, "BotB", "ct")],
        );
        let updated = apply_roster_sync(&initial, vec![candidate(None, 17, "BotA", "t")]);
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[0].controller_key, 17);
        assert_eq!(updated[0].slot, 1);
    }

    #[test]
    fn valid_raw_row_rejects_incomplete_or_non_finite_rows() {
        let good: Vec<RawRow> = (1..=10)
            .map(|slot| (slot, 100.0, 200.0, 0.0, 100, true))
            .collect();
        assert!(valid_raw_row(&good));
        assert!(!valid_raw_row(&good[..9]));
        let mut nan = good.clone();
        nan[0].1 = f32::NAN;
        assert!(!valid_raw_row(&nan));
        let mut inf = good;
        inf[2].2 = f32::INFINITY;
        assert!(!valid_raw_row(&inf));
    }

    #[test]
    fn bounds_of_rows_ignores_dropped_rows() {
        let bad: Vec<RawRow> = (1..=9)
            .map(|slot| (slot, -16384.0, -16384.0, 0.0, 0, false))
            .collect();
        let good: Vec<RawRow> = (1..=10)
            .map(|slot| (slot, slot as f32 * 10.0, slot as f32 * 20.0, 0.0, 100, true))
            .collect();
        let rows = vec![(0, bad.clone()), (8, good)];
        assert_eq!(bounds_of_rows(&rows), Some([10.0, 20.0, 100.0, 200.0]));
        assert_eq!(bounds_of_rows(&[(0, bad)]), None);
        assert_eq!(bounds_of_rows(&[]), None);
    }

    #[test]
    fn death_outside_round_is_ignored() {
        let mut probe = Probe {
            roster: vec![entry(Some(1), 1, 1, "A", "t"), entry(Some(2), 2, 2, "B", "ct")],
            ..Probe::default()
        };
        probe.record_death(100, 2, 1, true);
        assert!(probe.events.is_empty());
        assert_eq!(probe.world_kills, 0);

        probe.rounds.push(RoundAcc {
            start_tick: 200,
            end_tick: 500,
            winner: None,
        });
        probe.current_round = Some(0);
        probe.record_death(250, 2, 1, true);
        assert_eq!(probe.events.len(), 1);
        assert_eq!(probe.events[0].killer, 1);
        assert_eq!(probe.events[0].victim, 2);
        probe.record_death(260, 2, 0, false);
        assert_eq!(probe.world_kills, 1);
        probe.record_death(270, 2, 2, false);
        assert_eq!(probe.world_kills, 2);
        assert_eq!(probe.events.len(), 1);
    }

    #[test]
    fn end_tick_never_goes_before_start_tick() {
        let start_tick = 500;
        for tick in [0, 120, 500, 900] {
            assert!(round_end_tick(tick, start_tick) >= start_tick);
        }
        assert_eq!(round_end_tick(120, start_tick), 500);
        assert_eq!(round_end_tick(900, start_tick), 900);
    }

    #[test]
    fn pawn_class_names_are_checked() {
        assert!(is_pawn_class_name("C_CSPlayerPawn"));
        assert!(is_pawn_class_name("CCSPlayerPawn"));
        assert!(!is_pawn_class_name("CWorld"));
        assert!(!is_pawn_class_name("CCSPlayerController"));
    }
}
