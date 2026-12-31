//! 标注本体、命令与手册（含撤销栈）

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// 标注可绑定的 slot 范围（与十人 POV 对齐）
const MIN_SLOT: u8 = 1;
const MAX_SLOT: u8 = 10;

/// 原子写临时文件用的序号，避免并发保存互相踩踏
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn default_next_id() -> u64 {
    1
}

/// 一条标注：挂在某个回合的某段 tick 上，可选绑定某名选手
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    /// 手册内唯一 id，由 [`Manual`] 递增分配
    pub id: u64,
    /// 所属回合（从 1 开始，与回放里的回合条对齐）
    pub round: u32,
    /// 起始 tick（含）
    pub start_tick: u32,
    /// 结束 tick（含），必须 ≥ `start_tick`
    pub end_tick: u32,
    /// 标注针对的槽位（1..=10），不填就是「全队」
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
    /// 正文；空字符串也算合法（先画框，回头再写）
    pub text: String,
    /// 颜色，`#rrggbb`
    pub color: String,
}

impl Annotation {
    /// 是否覆盖某个 tick
    #[must_use]
    pub fn covers(&self, tick: u32) -> bool {
        (self.start_tick..=self.end_tick).contains(&tick)
    }
}

/// 一次编辑动作
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Command {
    /// 新增一条标注
    Add { annotation: Annotation },
    /// 改正文 / 颜色 / 区间（整体替换，id 不变）
    Update {
        before: Annotation,
        after: Annotation,
    },
    /// 删除一条标注
    Remove { annotation: Annotation },
}

/// 一本手册：某个 demo 上的全部标注
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manual {
    /// 对应的 demo 文件名或回放 id，空表示还没绑定
    pub source: String,
    pub annotations: Vec<Annotation>,
    #[serde(default = "default_next_id")]
    next_id: u64,
}

impl Default for Manual {
    fn default() -> Self {
        Self::new("")
    }
}

impl Manual {
    /// 新建一本绑定到某份回放的手册
    #[must_use]
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            annotations: Vec::new(),
            next_id: 1,
        }
    }

    /// 取下一个可用 id（由 [`UndoStack::apply`] 内部调用）
    ///
    /// `annotations` 是公开字段，调用方可能直接改动它；分配前先把 `next_id`
    /// 抬升到所有已有 id 之上，避免分配出冲突 id 或溢出。
    pub fn take_id(&mut self) -> Result<u64> {
        self.sync_next_id()?;
        let id = self.next_id;
        self.next_id = id.checked_add(1).context("标注 id 已用尽，无法继续分配")?;
        Ok(id)
    }

    /// 把 `next_id` 与 `annotations` 对齐，并确认 id 空间未耗尽
    fn sync_next_id(&mut self) -> Result<()> {
        validate_annotations(&self.annotations)?;
        if self.next_id == 0 {
            bail!("nextId 不能为 0");
        }
        if self.next_id == u64::MAX {
            bail!("标注 id 已用尽，无法继续分配");
        }
        let max_id = self.annotations.iter().map(|a| a.id).max().unwrap_or(0);
        let min_next = max_id.checked_add(1).context("标注 id 已用尽")?;
        self.next_id = self.next_id.max(min_next);
        if self.next_id == u64::MAX {
            bail!("标注 id 已用尽，无法继续分配");
        }
        Ok(())
    }

    /// 当前覆盖某个 tick 的标注（按开始 tick 排序）
    #[must_use]
    pub fn at_tick(&self, tick: u32) -> Vec<&Annotation> {
        let mut hits: Vec<&Annotation> =
            self.annotations.iter().filter(|a| a.covers(tick)).collect();
        hits.sort_by_key(|a| (a.start_tick, a.id));
        hits
    }

    /// 落盘成 JSON（UTF-8、两空格缩进，方便人直接改）
    ///
    /// 写同目录临时文件 → `sync_all` → `rename` 原子替换，失败时清理临时文件并保留原文件。
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let mut snapshot = self.clone();
        snapshot.sync_next_id()?;
        let json = serde_json::to_string_pretty(&snapshot).context("手册序列化失败")?;
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("建目录 {} 失败", parent.display()))?;
        }
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("手册路径 {} 缺少有效文件名", path.display()))?;
        let tmp = path.with_file_name(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| -> Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .with_context(|| format!("创建临时文件 {} 失败", tmp.display()))?;
            file.write_all(json.as_bytes())
                .with_context(|| format!("写临时文件 {} 失败", tmp.display()))?;
            file.sync_all()
                .with_context(|| format!("刷盘临时文件 {} 失败", tmp.display()))?;
            drop(file);
            std::fs::rename(&tmp, path)
                .with_context(|| format!("原子替换 {} 失败", path.display()))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.with_context(|| format!("保存 {} 失败", path.display()))
    }

    /// 从 JSON 读回；不校验 tick 区间是否在回放范围内，那是上层结合 `replay.json` 的事
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text =
            std::fs::read_to_string(path).with_context(|| format!("读 {} 失败", path.display()))?;
        Self::from_json(&text).with_context(|| format!("解析手册 {} 失败", path.display()))
    }

    /// 从 JSON 字符串解析
    ///
    /// 手改过的 JSON 也要能挡住：id 唯一且非 0、区间自洽、slot 在 1..=10、颜色是 `#rrggbb`。
    pub fn from_json(text: &str) -> Result<Self> {
        let mut manual: Self = serde_json::from_str(text).context("手册 JSON 不合法")?;
        // next_id 缺失（serde 默认 1）或落后于已有 id（手改过 JSON）时，往上抬到安全值
        manual.sync_next_id()?;
        Ok(manual)
    }
}

/// 校验单条标注本体；只做结构与取值域，不核对 tick 是否落在回放区间内。
fn validate_annotation(a: &Annotation) -> Result<()> {
    if a.id == 0 {
        bail!("标注 id 不能为 0（0 是新增命令的占位值）");
    }
    validate_annotation_body(a)
}

/// 校验字段取值域；允许 id=0 作为 Add 命令的占位值（由 `take_id` 分配真 id）
fn validate_annotation_body(a: &Annotation) -> Result<()> {
    if a.id == u64::MAX {
        bail!("标注 id {} 达到 u64::MAX，无法安全递增", a.id);
    }
    if a.start_tick > a.end_tick {
        bail!(
            "标注 {} 的起始 tick {} 晚于结束 tick {}",
            a.id,
            a.start_tick,
            a.end_tick
        );
    }
    if let Some(slot) = a.slot
        && !(MIN_SLOT..=MAX_SLOT).contains(&slot)
    {
        bail!(
            "标注 {} 的 slot {slot} 不在 {MIN_SLOT}..={MAX_SLOT} 范围内",
            a.id
        );
    }
    if !is_hex_color(&a.color) {
        bail!("标注 {} 的颜色 {} 不是 #rrggbb", a.id, a.color);
    }
    Ok(())
}

/// 校验手册内的标注本体与 id 唯一性
fn validate_annotations(annotations: &[Annotation]) -> Result<()> {
    let mut ids = HashSet::new();
    for a in annotations {
        validate_annotation(a)?;
        if !ids.insert(a.id) {
            bail!("标注 id {} 重复出现", a.id);
        }
    }
    Ok(())
}

/// `#` 加六位十六进制，大小写都收
fn is_hex_color(color: &str) -> bool {
    let Some(hex) = color.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 撤销栈：`done` 是可重放的历史，`undone` 是被撤销、还能重做的命令
#[derive(Debug, Default)]
pub struct UndoStack {
    done: Vec<Command>,
    undone: Vec<Command>,
}

impl UndoStack {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 已生效的命令条数
    #[must_use]
    pub fn len(&self) -> usize {
        self.done.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.done.is_empty()
    }

    /// 还能撤销几次
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.done.len()
    }

    /// 还能重做几次
    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.undone.len()
    }

    /// 执行一条命令并记进历史；任何新命令都会清空重做栈
    ///
    /// 先校验命令与手册当前状态，失败时手册和撤销栈都保持不变。
    pub fn apply(&mut self, manual: &mut Manual, command: Command) -> Result<()> {
        // 新增命令里的 id 可能是占位的 0：先让手册分配真 id，再把「带真 id 的命令」记进历史，
        // 否则撤销时会按 id 对不上、删不掉刚才那条
        let command = match command {
            Command::Add { mut annotation } => {
                validate_annotation_body(&annotation)?;
                if annotation.id == 0 {
                    annotation.id = manual.take_id()?;
                } else {
                    ensure_no_duplicate_id(manual, annotation.id)?;
                    bump_next_id(manual, annotation.id)?;
                }
                Command::Add { annotation }
            }
            Command::Update { before, after } => {
                validate_annotation(&before)?;
                validate_annotation(&after)?;
                if before.id != after.id {
                    bail!(
                        "Update 前后 id 必须一致：before={} after={}",
                        before.id,
                        after.id
                    );
                }
                let idx = find_unique_index(manual, before.id)?;
                if manual.annotations[idx] != before {
                    bail!("Update 的 before 与当前标注 {} 不一致", before.id);
                }
                Command::Update { before, after }
            }
            Command::Remove { annotation } => {
                if annotation.id == 0 {
                    bail!("待删除标注 id 不能为 0");
                }
                if annotation.id == u64::MAX {
                    bail!("待删除标注 id {} 达到 u64::MAX", annotation.id);
                }
                let idx = find_unique_index(manual, annotation.id)?;
                // 规范化为手册里实际的那条，撤销时才能精确还原
                Command::Remove {
                    annotation: manual.annotations[idx].clone(),
                }
            }
        };
        apply_raw(manual, &command);
        self.done.push(command);
        self.undone.clear();
        Ok(())
    }

    /// 撤销最近一条命令，返回是否真的撤销了
    pub fn undo(&mut self, manual: &mut Manual) -> bool {
        let Some(command) = self.done.pop() else {
            return false;
        };
        revert(manual, &command);
        self.undone.push(command);
        true
    }

    /// 重做最近撤销的命令
    pub fn redo(&mut self, manual: &mut Manual) -> bool {
        let Some(command) = self.undone.pop() else {
            return false;
        };
        apply_raw(manual, &command);
        self.done.push(command);
        true
    }

    /// 清空历史（切 demo 时用）
    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
    }
}

/// 定位唯一匹配的标注下标；不存在或重复都报错
fn find_unique_index(manual: &Manual, id: u64) -> Result<usize> {
    let mut found = None;
    for (idx, a) in manual.annotations.iter().enumerate() {
        if a.id == id {
            if found.is_some() {
                bail!("标注 id {} 重复出现，无法定位唯一目标", id);
            }
            found = Some(idx);
        }
    }
    found.ok_or_else(|| anyhow::anyhow!("找不到 id 为 {} 的标注", id))
}

fn ensure_no_duplicate_id(manual: &Manual, id: u64) -> Result<()> {
    if manual.annotations.iter().any(|a| a.id == id) {
        bail!("标注 id {} 已存在", id);
    }
    Ok(())
}

fn bump_next_id(manual: &mut Manual, id: u64) -> Result<()> {
    let min_next = id.checked_add(1).context("标注 id 达到 u64::MAX")?;
    if min_next == u64::MAX {
        bail!("标注 id 已用尽，无法继续分配");
    }
    manual.next_id = manual.next_id.max(min_next);
    Ok(())
}

fn index_of_id(manual: &Manual, id: u64) -> Option<usize> {
    manual.annotations.iter().position(|a| a.id == id)
}

fn apply_raw(manual: &mut Manual, command: &Command) {
    match command {
        Command::Add { annotation } => {
            manual.annotations.push(annotation.clone());
        }
        Command::Update { after, .. } => {
            if let Some(idx) = index_of_id(manual, after.id) {
                manual.annotations[idx] = after.clone();
            }
        }
        Command::Remove { annotation } => {
            // 按下标删除单条，绝不按 id 批量 retain
            if let Some(idx) = index_of_id(manual, annotation.id) {
                manual.annotations.remove(idx);
            }
        }
    }
}

fn revert(manual: &mut Manual, command: &Command) {
    match command {
        Command::Add { annotation } => {
            if let Some(idx) = index_of_id(manual, annotation.id) {
                manual.annotations.remove(idx);
            }
        }
        Command::Update { before, .. } => {
            if let Some(idx) = index_of_id(manual, before.id) {
                manual.annotations[idx] = before.clone();
            }
        }
        Command::Remove { annotation } => {
            manual.annotations.push(annotation.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Annotation, Command, Manual, UndoStack};

    fn ann(id: u64, text: &str) -> Annotation {
        Annotation {
            id,
            round: 1,
            start_tick: 100,
            end_tick: 200,
            slot: Some(3),
            text: text.to_string(),
            color: "#ff8844".to_string(),
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "tacticdeck-annotate-test-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn add_update_remove_with_undo_redo() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();

        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "架枪"),
                },
            )
            .unwrap();
        assert_eq!(manual.annotations.len(), 1);
        assert_eq!(manual.annotations[0].id, 1);

        let before = manual.annotations[0].clone();
        let mut updated = before.clone();
        updated.text = "架枪 + 补烟".to_string();
        stack
            .apply(
                &mut manual,
                Command::Update {
                    before,
                    after: updated.clone(),
                },
            )
            .unwrap();
        assert_eq!(manual.annotations[0].text, "架枪 + 补烟");

        assert!(stack.undo(&mut manual));
        assert_eq!(manual.annotations[0].text, "架枪");
        assert!(stack.redo(&mut manual));
        assert_eq!(manual.annotations[0].text, "架枪 + 补烟");

        let removed = manual.annotations[0].clone();
        stack
            .apply(
                &mut manual,
                Command::Remove {
                    annotation: removed,
                },
            )
            .unwrap();
        assert!(manual.annotations.is_empty());

        assert!(stack.undo(&mut manual));
        assert_eq!(manual.annotations.len(), 1);
        assert_eq!(stack.undo_depth(), 2);
        assert_eq!(stack.redo_depth(), 1);
    }

    #[test]
    fn new_command_clears_redo_stack() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "a"),
                },
            )
            .unwrap();
        assert!(stack.undo(&mut manual));
        assert_eq!(stack.redo_depth(), 1);

        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "b"),
                },
            )
            .unwrap();
        assert_eq!(stack.redo_depth(), 0, "新命令必须清掉重做栈");
        assert_eq!(manual.annotations.len(), 1);
    }

    #[test]
    fn queries_by_tick() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "early"),
                },
            )
            .unwrap();
        let mut late = ann(0, "late");
        late.start_tick = 300;
        late.end_tick = 400;
        stack
            .apply(&mut manual, Command::Add { annotation: late })
            .unwrap();

        assert_eq!(manual.at_tick(150).len(), 1);
        assert_eq!(manual.at_tick(350).len(), 1);
        assert!(manual.at_tick(250).is_empty());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let manual = {
            let mut manual = Manual::new("demo.dem");
            manual.annotations.push(ann(1, "回防"));
            manual
        };
        let path = dir.join("demo.json");
        manual.save(&path).unwrap();
        let loaded = Manual::load(&path).unwrap();
        assert_eq!(
            loaded.annotations, manual.annotations,
            "落盘再读回，标注本体要一致"
        );
        assert!(loaded.next_id >= 2, "读回后的 next_id 要跳过已有 id");
    }

    #[test]
    fn from_json_raises_next_id_above_existing_ids() {
        let text = r##"{
          "source": "demo.dem",
          "annotations": [
            {"id": 7, "round": 2, "startTick": 10, "endTick": 20, "text": "手改", "color": "#ffffff"}
          ],
          "nextId": 1
        }"##;
        let manual = Manual::from_json(text).unwrap();
        assert_eq!(manual.annotations[0].id, 7);
        assert!(manual.next_id >= 8);
    }

    #[test]
    fn from_json_rejects_bad_annotation_bodies() {
        let template =
            |body: &str| format!(r##"{{"source":"demo.dem","annotations":[{body}],"nextId":1}}"##);
        let one = |id: u64, color: &str, slot: Option<u8>| {
            let slot_part = slot.map_or_else(String::new, |s| format!(r#","slot":{s}"#));
            format!(
                r#"{{"id":{id},"round":1,"startTick":{start},"endTick":{end},"text":"x"{slot_part},"color":"{color}"}}"#,
                start = 10,
                end = 20
            )
        };

        // 起始晚于结束
        let inverted =
            r##"{"id":1,"round":1,"startTick":200,"endTick":100,"text":"x","color":"#ff8844"}"##;
        let err = Manual::from_json(&template(inverted)).unwrap_err();
        assert!(err.to_string().contains("晚于"), "{err}");

        // slot 越界
        let err = Manual::from_json(&template(&one(1, "#ff8844", Some(11)))).unwrap_err();
        assert!(err.to_string().contains("slot 11"), "{err}");

        // 颜色不是 #rrggbb
        for bad in ["#fff", "ff8844", "#gg8844", "#ff88441"] {
            let err = Manual::from_json(&template(&one(1, bad, None))).unwrap_err();
            assert!(err.to_string().contains("颜色"), "{bad} 应被拒：{err}");
        }

        // id 重复
        let dup = format!("{},{}", one(1, "#ff8844", None), one(1, "#ff8844", None));
        let err = Manual::from_json(&template(&dup)).unwrap_err();
        assert!(err.to_string().contains("重复"), "{err}");

        // id 为 0（新增占位值不能落盘）
        let err = Manual::from_json(&template(&one(0, "#ff8844", None))).unwrap_err();
        assert!(err.to_string().contains("不能为 0"), "{err}");

        // id 为 u64::MAX（无法安全递增）
        let err = Manual::from_json(&template(&one(u64::MAX, "#ff8844", None))).unwrap_err();
        assert!(err.to_string().contains("u64::MAX"), "{err}");
    }

    #[test]
    fn from_json_accepts_absent_slot_and_varied_case() {
        let text = r##"{"source":"demo.dem","annotations":[
            {"id":2,"round":1,"startTick":10,"endTick":10,"text":"","color":"#FFAA22"}
        ],"nextId":1}"##;
        Manual::from_json(text).unwrap();
    }

    // --- #48：default 与 id 上限 ---

    #[test]
    fn default_matches_new_and_allocates_from_one() {
        let mut manual = Manual::default();
        assert_eq!(manual, Manual::new(""));
        assert_eq!(manual.take_id().unwrap(), 1);
        assert_eq!(manual.take_id().unwrap(), 2);
        manual.annotations.push(ann(5, "手加"));
        assert_eq!(manual.take_id().unwrap(), 6);
        assert_eq!(manual.take_id().unwrap(), 7);
    }

    #[test]
    fn take_id_rejects_exhausted_id_space_without_wraparound() {
        let mut manual = Manual::new("demo.dem");
        manual.next_id = u64::MAX - 1;
        assert_eq!(manual.take_id().unwrap(), u64::MAX - 1);
        assert!(manual.take_id().is_err(), "不能溢出回绕到 0");
        assert_eq!(manual.next_id, u64::MAX, "失败时 next_id 保持不变");

        let mut stack = UndoStack::new();
        assert!(
            stack
                .apply(
                    &mut manual,
                    Command::Add {
                        annotation: ann(u64::MAX, "溢出"),
                    },
                )
                .is_err()
        );
        assert!(manual.annotations.is_empty());
    }

    #[test]
    fn from_json_rejects_invalid_next_id() {
        let base = r##"{"source":"demo.dem","annotations":[]"##;
        assert_eq!(Manual::from_json(&format!("{base}}}")).unwrap().next_id, 1);
        assert!(
            Manual::from_json(r##"{"source":"demo.dem","annotations":[],"nextId":0}"##)
                .unwrap_err()
                .to_string()
                .contains("不能为 0")
        );
        assert!(
            Manual::from_json(&format!("{base},\"nextId\":{}}}", u64::MAX))
                .unwrap_err()
                .to_string()
                .contains("用尽")
        );
        // 拼错字段名的 nextId 按缺失处理，取默认值 1
        let misspelled = r##"{"source":"demo.dem","annotations":[],"nextid":99}"##;
        assert_eq!(Manual::from_json(misspelled).unwrap().next_id, 1);
    }

    // --- #49 / #67：apply 前置校验与撤销语义 ---

    #[test]
    fn apply_rejects_duplicate_explicit_id_without_touching_state() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(1, "一"),
                },
            )
            .unwrap();

        let err = stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(1, "重复"),
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("已存在"), "{err}");
        assert_eq!(manual.annotations.len(), 1);
        assert_eq!(stack.len(), 1);
        assert!(stack.undo(&mut manual));
        assert!(
            manual.annotations.is_empty(),
            "撤销不能再误删另一条同 id 标注"
        );
    }

    #[test]
    fn remove_nonexistent_is_rejected_and_undo_never_invents_annotations() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        let err = stack
            .apply(
                &mut manual,
                Command::Remove {
                    annotation: ann(42, "不存在"),
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("找不到"), "{err}");
        assert!(manual.annotations.is_empty());
        assert_eq!(stack.len(), 0);
        assert!(!stack.undo(&mut manual), "未入栈的空操作不能被撤销");
        assert!(manual.annotations.is_empty());
    }

    #[test]
    fn update_validates_id_equality_and_current_value() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "原始"),
                },
            )
            .unwrap();
        let before = manual.annotations[0].clone();

        // before/after 不同 id
        let mut wrong_id = before.clone();
        wrong_id.id = 999;
        let err = stack
            .apply(
                &mut manual,
                Command::Update {
                    before: before.clone(),
                    after: wrong_id,
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("id 必须一致"), "{err}");
        assert_eq!(manual.annotations, vec![before.clone()]);
        assert_eq!(stack.len(), 1);

        // before 与当前值不符
        let mut stale = before.clone();
        stale.text = "过期".to_string();
        let mut after = before.clone();
        after.text = "新".to_string();
        let err = stack
            .apply(
                &mut manual,
                Command::Update {
                    before: stale,
                    after,
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("不一致"), "{err}");
        assert_eq!(manual.annotations, vec![before]);
        assert_eq!(stack.len(), 1);
    }

    #[test]
    fn apply_rejects_invalid_annotation_bodies() {
        let mut manual = Manual::new("demo.dem");
        let mut stack = UndoStack::new();
        for mut bad in [ann(0, "inverted"), ann(0, "slot"), ann(0, "color")] {
            match bad.text.as_str() {
                "inverted" => bad.start_tick = 300,
                "slot" => bad.slot = Some(11),
                "color" => bad.color = "#xyz".to_string(),
                _ => unreachable!(),
            }
            let err = stack
                .apply(
                    &mut manual,
                    Command::Add {
                        annotation: bad.clone(),
                    },
                )
                .unwrap_err();
            assert!(!err.to_string().is_empty(), "{err}");
            assert!(manual.annotations.is_empty(), "失败不得改动手册");
            assert_eq!(stack.len(), 0, "失败不得入栈");
        }
        // Update 同样校验 after
        stack
            .apply(
                &mut manual,
                Command::Add {
                    annotation: ann(0, "ok"),
                },
            )
            .unwrap();
        let before = manual.annotations[0].clone();
        let mut after = before.clone();
        after.end_tick = 1;
        assert!(
            stack
                .apply(&mut manual, Command::Update { before, after })
                .is_err()
        );
        assert_eq!(manual.annotations[0].end_tick, 200);
        assert_eq!(stack.len(), 1);
    }

    // --- #68：pub annotations 与 next_id 同步 ---

    #[test]
    fn take_id_and_save_raise_next_id_for_directly_pushed_annotations() {
        let dir = temp_dir("sync-next-id");
        let mut manual = Manual::new("demo.dem");
        manual.annotations.push(ann(9, "直接 push"));
        assert_eq!(manual.take_id().unwrap(), 10);
        manual.annotations.push(ann(20, "再 push"));
        let path = dir.join("manual.json");
        manual.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"nextId\": 21"), "{text}");
        let mut loaded = Manual::load(&path).unwrap();
        assert_eq!(loaded.take_id().unwrap(), 21);
    }

    #[test]
    fn load_error_carries_file_path() {
        let dir = temp_dir("load-err");
        let path = dir.join("broken.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        let err = Manual::load(&path).unwrap_err();
        assert!(
            err.to_string().contains(&path.display().to_string()),
            "{err}"
        );
        let path2 = dir.join("bad-body.json");
        std::fs::write(
            &path2,
            r##"{"source":"demo.dem","annotations":[{"id":0,"round":1,"startTick":1,"endTick":2,"text":"x","color":"#ffffff"}]}"##,
        )
        .unwrap();
        let err = Manual::load(&path2).unwrap_err();
        assert!(
            err.to_string().contains(&path2.display().to_string()),
            "{err}"
        );
    }

    // --- #50：原子保存 ---

    #[test]
    fn failed_save_preserves_original_and_cleans_temp_files() {
        let dir = temp_dir("atomic-save");
        let path = dir.join("demo.json");
        let original = r#"{"source":"demo.dem","annotations":[],"nextId":1}"#;
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, original).unwrap();

        // 目标路径是目录时 rename 必然失败，原文件必须完好无损
        let mut manual = Manual::new("demo.dem");
        manual.annotations.push(ann(1, "不能覆盖"));
        let target_dir = dir.join("as-a-directory");
        std::fs::create_dir_all(&target_dir).unwrap();
        let err = manual.save(&target_dir).unwrap_err();
        assert!(err.to_string().contains("保存"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            original,
            "原子替换失败时原文件必须保持不变"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "失败后不得残留临时文件：{leftovers:?}"
        );

        // 正常保存覆盖成功且无残留
        manual.save(&path).unwrap();
        assert_eq!(Manual::load(&path).unwrap().annotations.len(), 1);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "正常保存后不得残留临时文件：{leftovers:?}"
        );
    }
}
