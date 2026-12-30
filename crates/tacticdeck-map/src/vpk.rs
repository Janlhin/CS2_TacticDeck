//! 最小可用的 Valve VPK 目录解析：只做「按路径取出一段字节」这件事。
//!
//! VPK 结构（v1 / v2 都适用）：
//! - 文件头：签名 0x55AA1234、版本号、目录树长度；v2 再多 4 个 u32 段长度
//! - 目录树：扩展名 / 目录 / 文件名逐层以空串分隔，每个条目 18 字节
//! - 条目数据：archive index 为 0x7FFF 时在本体文件里（offset 相对 header_len + tree_size），
//!   否则在 `pak01_NNN.vpk`（offset 相对分片文件起点）

use anyhow::{Context as _, Result, bail};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const SIGNATURE: u32 = 0x55aa_1234;
const DIR_ARCHIVE: u16 = 0x7fff;
/// 单个 VPK 条目的上限：本 crate 只取 overview 文本与雷达 VTEX，挡住目录树里伪造的 `length` 造成巨量分配
const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct VpkEntry {
    pub extension: String,
    pub directory: String,
    pub name: String,
    pub archive_index: u16,
    pub offset: u32,
    pub length: u32,
    pub preload: Vec<u8>,
}

impl VpkEntry {
    pub fn full_name(&self) -> String {
        if self.directory.is_empty() {
            format!("{}.{}", self.name, self.extension)
        } else {
            format!("{}/{}.{}", self.directory, self.name, self.extension)
        }
    }
}

pub struct Vpk {
    dir_path: PathBuf,
    dir_bytes: Vec<u8>,
    entries: Vec<VpkEntry>,
    /// 目录树末尾 = header_len + tree_size，即 `DIR_ARCHIVE` 条目的 offset 基准
    data_base: usize,
}

fn read_string(bytes: &[u8], cursor: &mut usize, what: &str) -> Result<String> {
    let rest = bytes
        .get(*cursor..)
        .with_context(|| format!("VPK 目录树在 {what} 处截断"))?;
    let end = rest
        .iter()
        .position(|byte| *byte == 0)
        .with_context(|| format!("VPK 目录树的 {what} 没有结束符"))?;
    *cursor += end + 1;
    Ok(String::from_utf8(rest[..end].to_vec())
        .unwrap_or_else(|_| String::from_utf8_lossy(&rest[..end]).into_owned()))
}

impl Vpk {
    pub fn open(dir_path: &Path) -> Result<Self> {
        let mut file = File::open(dir_path)
            .with_context(|| format!("打开 VPK 索引 {} 失败", dir_path.display()))?;
        let mut dir_bytes = Vec::new();
        file.read_to_end(&mut dir_bytes)?;

        anyhow::ensure!(dir_bytes.len() >= 12, "VPK 文件太小，不是合法索引");
        let signature = u32::from_le_bytes(dir_bytes[0..4].try_into()?);
        anyhow::ensure!(signature == SIGNATURE, "VPK 签名不符：{signature:#x}");
        let version = u32::from_le_bytes(dir_bytes[4..8].try_into()?);
        anyhow::ensure!((1..=2).contains(&version), "不支持的 VPK 版本：{version}");
        let tree_size = u32::from_le_bytes(dir_bytes[8..12].try_into()?) as usize;

        // 目录树起点：v1 在 12 字节后，v2 在 28 字节后
        let header_len: usize = if version == 1 { 12 } else { 28 };
        let data_base = header_len
            .checked_add(tree_size)
            .context("VPK 目录长度溢出")?;
        anyhow::ensure!(
            data_base <= dir_bytes.len(),
            "VPK 目录树长度 {tree_size} 超出文件长度 {}",
            dir_bytes.len()
        );

        let mut cursor = header_len;
        let mut entries = Vec::new();

        loop {
            let extension = read_string(&dir_bytes, &mut cursor, "扩展名")?;
            if extension.is_empty() {
                break;
            }
            loop {
                let directory = read_string(&dir_bytes, &mut cursor, "目录")?;
                if directory.is_empty() {
                    break;
                }
                loop {
                    let name = read_string(&dir_bytes, &mut cursor, "文件名")?;
                    if name.is_empty() {
                        break;
                    }
                    let header_end = cursor.checked_add(18).context("VPK 游标溢出")?;
                    let header = dir_bytes
                        .get(cursor..header_end)
                        .context("VPK 目录条目截断")?;
                    let archive_index = u16::from_le_bytes(header[6..8].try_into()?);
                    let offset = u32::from_le_bytes(header[8..12].try_into()?);
                    let length = u32::from_le_bytes(header[12..16].try_into()?);
                    let preload_len = u16::from_le_bytes(header[4..6].try_into()?) as usize;
                    cursor = header_end;

                    let preload_end = cursor
                        .checked_add(preload_len)
                        .context("VPK 预载长度溢出")?;
                    let preload = dir_bytes
                        .get(cursor..preload_end)
                        .context("VPK 预载数据截断")?
                        .to_vec();
                    cursor = preload_end;

                    entries.push(VpkEntry {
                        extension: extension.clone(),
                        directory: directory.clone(),
                        name,
                        archive_index,
                        offset,
                        length,
                        preload,
                    });
                }
            }
        }

        Ok(Self {
            dir_path: dir_path.to_path_buf(),
            dir_bytes,
            entries,
            data_base,
        })
    }

    /// 找出某个目录下指定扩展名的全部条目（不区分大小写）
    pub fn find(&self, directory: &str, extension: &str) -> Vec<&VpkEntry> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.directory.eq_ignore_ascii_case(directory)
                    && entry.extension.eq_ignore_ascii_case(extension)
            })
            .collect()
    }

    /// 读取一个条目的完整字节（预载段 + 归档段）
    pub fn read(&self, entry: &VpkEntry) -> Result<Vec<u8>> {
        let length = entry.length as usize;
        if length > MAX_ENTRY_BYTES {
            bail!(
                "VPK 条目 {} 声明 {length} 字节，超过上限 {MAX_ENTRY_BYTES}",
                entry.full_name()
            );
        }
        let mut out = entry.preload.clone();
        if entry.length > 0 {
            if entry.archive_index == DIR_ARCHIVE {
                // VPK 规范：0x7FFF 的 offset 相对目录树末尾（header_len + tree_size）
                let start = self
                    .data_base
                    .checked_add(entry.offset as usize)
                    .context("VPK 内嵌条目偏移溢出")?;
                let end = start.checked_add(length).context("VPK 内嵌条目长度溢出")?;
                let slice = self
                    .dir_bytes
                    .get(start..end)
                    .context("VPK 内嵌条目偏移越界（本体文件）")?;
                out.extend_from_slice(slice);
            } else {
                let archive = self.archive_path(entry.archive_index);
                let mut file = File::open(&archive)
                    .with_context(|| format!("打开归档 {} 失败", archive.display()))?;
                let file_len = file
                    .metadata()
                    .with_context(|| format!("读取归档 {} 元信息失败", archive.display()))?
                    .len();
                let offset = u64::from(entry.offset);
                let end = offset
                    .checked_add(length as u64)
                    .context("VPK 归档偏移溢出")?;
                // 先校验实际文件长度，再按已验证的 length 分配缓冲（#86）
                anyhow::ensure!(
                    end <= file_len,
                    "VPK 条目 {} 在归档 {} 中越界：需要 {end} 字节（偏移 {offset} + 长度 {length}），实际仅 {file_len} 字节",
                    entry.full_name(),
                    archive.display()
                );
                file.seek(SeekFrom::Start(offset))?;
                let mut chunk = vec![0u8; length];
                file.read_exact(&mut chunk)?;
                out.extend_from_slice(&chunk);
            }
        }
        Ok(out)
    }

    fn archive_path(&self, index: u16) -> PathBuf {
        let base = self
            .dir_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("pak01_dir.vpk");
        let prefix = base
            .strip_suffix("_dir.vpk")
            .filter(|prefix| !prefix.is_empty())
            .unwrap_or("pak01");
        self.dir_path
            .with_file_name(format!("{prefix}_{index:03}.vpk"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[derive(Clone, Copy)]
    struct RawEntry {
        name: &'static str,
        archive_index: u16,
        offset: u32,
        length: u32,
    }

    /// 拼一个最小 VPK v1：目录树 + 内嵌数据，返回 `header_len + tree_size`
    fn write_v1(path: &Path, entries: &[RawEntry], payload: &[u8]) -> usize {
        let mut tree = Vec::new();
        tree.extend_from_slice(b"txt\0");
        tree.extend_from_slice(b"resource/overviews\0");
        for entry in entries {
            tree.extend_from_slice(entry.name.as_bytes());
            tree.push(0);
            tree.extend_from_slice(&0u32.to_le_bytes()); // CRC
            tree.extend_from_slice(&0u16.to_le_bytes()); // preload 长度
            tree.extend_from_slice(&entry.archive_index.to_le_bytes());
            tree.extend_from_slice(&entry.offset.to_le_bytes());
            tree.extend_from_slice(&entry.length.to_le_bytes());
            tree.extend_from_slice(&0xFFFFu16.to_le_bytes()); // terminator
        }
        tree.push(0); // 文件名结束
        tree.push(0); // 目录结束
        tree.push(0); // 扩展名结束

        let data_base = 12 + tree.len();
        let mut file = File::create(path).unwrap();
        file.write_all(&SIGNATURE.to_le_bytes()).unwrap();
        file.write_all(&1u32.to_le_bytes()).unwrap();
        file.write_all(&(tree.len() as u32).to_le_bytes()).unwrap();
        file.write_all(&tree).unwrap();
        file.write_all(payload).unwrap();
        data_base
    }

    #[test]
    fn reads_entry_from_dir_archive() {
        let dir = std::env::temp_dir().join(format!("tacticdeck-vpk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk_path = dir.join("pak01_dir.vpk");
        let first = b"\"de_test\"\n{\n\t\"pos_x\"\t\"0\"\n}\n";
        let second = b"\"de_test_1\"\n{\n\t\"pos_y\"\t\"1\"\n}\n";
        let mut payload = first.to_vec();
        payload.extend_from_slice(second);
        // 0x7FFF 条目的 offset 相对 data_base，而不是目录树起点
        let data_base = write_v1(
            &vpk_path,
            &[
                RawEntry {
                    name: "de_test",
                    archive_index: DIR_ARCHIVE,
                    offset: 0,
                    length: first.len() as u32,
                },
                RawEntry {
                    name: "de_test_1",
                    archive_index: DIR_ARCHIVE,
                    offset: first.len() as u32,
                    length: second.len() as u32,
                },
            ],
            &payload,
        );

        let vpk = Vpk::open(&vpk_path).unwrap();
        assert_eq!(
            vpk.data_base, data_base,
            "data_base 应为 header_len + tree_size"
        );
        assert_eq!(
            vpk.data_base,
            std::fs::metadata(&vpk_path).unwrap().len() as usize - payload.len()
        );
        let found = vpk.find("resource/overviews", "txt");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].full_name(), "resource/overviews/de_test.txt");
        assert_eq!(vpk.read(found[0]).unwrap(), first);
        assert_eq!(vpk.read(found[1]).unwrap(), second);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_entry_above_declared_cap() {
        let dir = std::env::temp_dir().join(format!("tacticdeck-vpk-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk_path = dir.join("pak01_dir.vpk");
        let huge = (MAX_ENTRY_BYTES + 1) as u32;
        write_v1(
            &vpk_path,
            &[RawEntry {
                name: "de_huge",
                archive_index: 0,
                offset: 0,
                length: huge,
            }],
            &[],
        );
        let vpk = Vpk::open(&vpk_path).unwrap();
        let error = vpk
            .read(vpk.find("resource/overviews", "txt")[0])
            .unwrap_err();
        assert!(error.to_string().contains("超过上限"), "{error}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_archive_entry_before_allocating() {
        let dir = std::env::temp_dir().join(format!("tacticdeck-vpk-short-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk_path = dir.join("pak01_dir.vpk");
        let declared = 16 * 1024 * 1024;
        write_v1(
            &vpk_path,
            &[RawEntry {
                name: "de_short",
                archive_index: 0,
                offset: 0,
                length: declared,
            }],
            &[],
        );
        std::fs::write(dir.join("pak01_000.vpk"), b"1234").unwrap();

        let vpk = Vpk::open(&vpk_path).unwrap();
        let error = vpk
            .read(vpk.find("resource/overviews", "txt")[0])
            .unwrap_err();
        let msg = error.to_string();
        assert!(
            msg.contains("越界") && msg.contains("实际仅 4 字节"),
            "{msg}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reads_archive_entry_within_file_len() {
        let dir = std::env::temp_dir().join(format!("tacticdeck-vpk-ok-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk_path = dir.join("pak01_dir.vpk");
        let payload = b"overview from chunk";
        write_v1(
            &vpk_path,
            &[RawEntry {
                name: "de_chunk",
                archive_index: 4,
                offset: 3,
                length: payload.len() as u32,
            }],
            &[],
        );
        let mut chunk = vec![0u8; 3];
        chunk.extend_from_slice(payload);
        std::fs::write(dir.join("pak01_004.vpk"), &chunk).unwrap();

        let vpk = Vpk::open(&vpk_path).unwrap();
        assert_eq!(
            vpk.read(vpk.find("resource/overviews", "txt")[0]).unwrap(),
            payload
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
