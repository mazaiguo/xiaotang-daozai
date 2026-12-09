//! 内置插件：随本体分发的官方包，启动时预置安装、按版本原地升级。
//!
//! 包内容直接内嵌进程序，安装记录与手动安装完全一致，设置、授权、卸载和
//! 常驻都走既有链路。默认数据源授权只属于宿主内嵌的插件，集市包不享受。

use super::super::{fail, Result};
use super::{cover::CoverPng, source_read::SourceGrant, Manifest, Package, Record, Values};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 用户彻底卸载过的内置插件不再自动装回；手动重装同 ID 会解除。
const REMOVED_FILE: &str = "builtin-removed.json";

struct Builtin {
    id: &'static str,
    manifest: &'static str,
    source: &'static str,
    cover: &'static [u8],
}

static BUILTINS: &[Builtin] = &[
    Builtin {
        id: "herdr.alerts",
        manifest: include_str!("../assets/builtin-plugins/herdr.alerts/plugin.json"),
        source: include_str!("../assets/builtin-plugins/herdr.alerts/main.js"),
        cover: include_bytes!("../assets/builtin-plugins/herdr.alerts/cover.png"),
    },
    Builtin {
        id: "localuser.zhipu-quota",
        manifest: include_str!("../assets/builtin-plugins/localuser.zhipu-quota/plugin.json"),
        source: include_str!("../assets/builtin-plugins/localuser.zhipu-quota/main.js"),
        cover: include_bytes!("../assets/builtin-plugins/localuser.zhipu-quota/cover.png"),
    },
];

impl Builtin {
    fn package(&self) -> Result<Package> {
        let manifest = Manifest::decode(self.manifest)?;
        if manifest.id != self.id {
            return Err(fail("内置插件清单 ID 与目录不一致"));
        }
        let cover = CoverPng::decode(self.cover.to_vec())?;
        Package::from_entry(manifest, self.source.to_owned(), cover)
    }

    /// 内置插件的默认数据源授权：只覆盖固定本机路径和回环地址。
    fn default_grant(&self) -> Option<SourceGrant> {
        match self.id {
            "herdr.alerts" => std::env::var_os("LOCALAPPDATA").map(|root| {
                SourceGrant::File(
                    PathBuf::from(root).join("herdr-daozai-bridge").join("status.json"),
                )
            }),
            "localuser.zhipu-quota" => Some(SourceGrant::Loopback(
                "http://127.0.0.1:3425/v1/magpie/quotas/cards".into(),
            )),
            _ => None,
        }
    }
}

/// 清单版本是校验过的 `主.次.修订` 数字，这里转成可比较的键。
fn version_key(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let mut key = [0u32; 3];
    for slot in &mut key {
        let part = parts.next()?;
        *slot = part.parse::<u32>().ok().filter(|parsed| parsed.to_string() == part)?;
    }
    parts.next().is_none().then_some((key[0], key[1], key[2]))
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Removed(BTreeSet<String>);

fn removed_path(dir: &Path) -> PathBuf {
    dir.join(REMOVED_FILE)
}

fn read_removed(dir: &Path) -> Removed {
    std::fs::read(removed_path(dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_removed(removed: &Removed, dir: &Path) {
    if let Ok(bytes) = serde_json::to_vec(removed) {
        let _ = crate::model::atomic_write(&removed_path(dir), &bytes);
    }
}

pub(super) fn is_builtin(id: &str) -> bool {
    BUILTINS.iter().any(|item| item.id == id)
}

/// 内置插件的默认数据源授权：只覆盖固定本机路径和回环地址，集市包不享受。
pub(super) fn default_grant(id: &str) -> Option<SourceGrant> {
    BUILTINS.iter().find(|item| item.id == id).and_then(Builtin::default_grant)
}

/// 彻底卸载内置插件时记墓碑，之后的启动不再自动装回。
pub(super) fn mark_removed(dir: &Path, id: &str) {
    if !is_builtin(id) {
        return;
    }
    let mut removed = read_removed(dir);
    if removed.0.insert(id.to_owned()) {
        save_removed(&removed, dir);
    }
}

/// 手动重装同 ID 内置插件视为撤销卸载，恢复自动升级。
pub(super) fn clear_removed(dir: &Path, id: &str) {
    if !is_builtin(id) {
        return;
    }
    let mut removed = read_removed(dir);
    if removed.0.remove(id) {
        save_removed(&removed, dir);
    }
}

impl super::LocalPlugins {
    /// 启动时补装或升级内置插件：保留数据卸载的不动，彻底卸载过的尊重墓碑。
    pub(crate) fn ensure_builtin(&mut self) {
        let removed = read_removed(&self.dir);
        for item in BUILTINS {
            let package = match item.package() {
                Ok(package) => package,
                // 内嵌包由清单校验和测试兜底，这里只把异常透出不停机。
                Err(error) => {
                    self.push_notice(&error.to_string());
                    continue;
                }
            };
            let id = item.id;
            if let Some(record) = self.records.get(id) {
                // 「保留数据卸载」的记录只剩数据和设置，尊重用户选择不重装。
                let Some(active) = record.package.as_ref() else {
                    continue;
                };
                let (Some(have), Some(next)) = (
                    version_key(&active.manifest.version),
                    version_key(&package.manifest.version),
                ) else {
                    continue;
                };
                if next <= have {
                    continue;
                }
                let mut record = record.clone();
                // 升级按新清单补默认值；清单没声明的旧键属于用户状态，一并保留。
                let mut values = package.settings_values(&record.values);
                for (key, value) in record.values.iter() {
                    values.entry(key.clone()).or_insert_with(|| value.clone());
                }
                record.values = values;
                record.package = Some(package);
                // 升级后的包改由内嵌通道维护：重装不再依赖原路径，并恢复默认授权。
                record.builtin = true;
                record.source_grant = record.source_grant.or_else(|| default_grant(id));
                if let Err(error) = self.put(id, record) {
                    self.push_notice(&error.to_string());
                }
            } else {
                if removed.0.contains(id)
                    || (self.path(id).exists() && !self.invalid.contains(id))
                {
                    continue;
                }
                let values = package.settings_values(&Values::new());
                let record = Record {
                    origin: PathBuf::new(),
                    builtin: true,
                    from_market: false,
                    official_market: false,
                    #[cfg(windows)]
                    presentation: None,
                    values,
                    enabled: true,
                    package: Some(package),
                    storage: serde_json::Value::Null,
                    material_granted: false,
                    source_grant: item.default_grant(),
                    #[cfg(windows)]
                    device_use_granted: false,
                    #[cfg(windows)]
                    codex_tasks_granted: false,
                    #[cfg(windows)]
                    selection_shortcut: None,
                    quota_accounts: Default::default(),
                    launch_apps: Default::default(),
                    #[cfg(windows)]
                    source_refresh_seconds: None,
                    #[cfg(windows)]
                    market_revoked: false,
                    status_page_disabled: false,
                    status_page_settings_hidden: false,
                    notice_history: Default::default(),
                };
                if let Err(error) = self.put(id, record) {
                    self.push_notice(&error.to_string());
                } else {
                    self.invalid.remove(id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::LocalPlugins;

    fn temp_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "daozai-builtin-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos()).unwrap_or_default(),
        ))
    }

    #[test]
    fn builtin_packages_decode_with_matching_ids_and_versions() {
        for item in BUILTINS {
            let package = item.package().expect(item.id);
            assert_eq!(package.manifest.id, item.id);
            assert!(version_key(&package.manifest.version).is_some());
            assert!(!package.source.trim().is_empty());
            assert!(is_builtin(&package.manifest.id));
        }
        assert!(version_key("1.2").is_none() && version_key("1.2.3.4").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn ensure_installs_missing_builtins_enabled_with_default_grants() -> Result<()> {
        let root = temp_root("fresh");
        let mut host = LocalPlugins::open(root.join("installed"));
        host.ensure_builtin();
        for item in BUILTINS {
            let record = host.records.get(item.id).expect(item.id);
            assert!(record.enabled, "{} 应默认启用", item.id);
            assert!(record.builtin);
            match record.source_grant.as_ref() {
                Some(SourceGrant::File(path)) => {
                    let expected = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
                        .join("herdr-daozai-bridge").join("status.json");
                    assert_eq!(path, &expected);
                }
                Some(SourceGrant::Loopback(url)) => {
                    assert_eq!(url, "http://127.0.0.1:3425/v1/magpie/quotas/cards");
                }
                other => panic!("{} 缺少默认授权：{other:?}", item.id),
            }
        }
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn ensure_upgrades_older_builtin_and_keeps_user_state() -> Result<()> {
        let root = temp_root("upgrade");
        let dir = root.join("installed");
        let id = BUILTINS[0].id;
        {
            let mut host = LocalPlugins::open(dir.clone());
            host.ensure_builtin();
            let mut record = host.records.get(id).expect("预置安装").clone();
            // 伪造一份旧版本的包，验证启动时原地升级并保留用户状态。
            let mut package = BUILTINS[0].package()?;
            package.manifest.version = "0.9.0".into();
            record.package = Some(package);
            record.enabled = false;
            record.storage = serde_json::json!({"seen": {"a": "done:1"}});
            record.values.insert("__kept__".into(), "__kept__".into());
            host.put(id, record)?;
            assert_eq!(host.records.get(id).unwrap().package.as_ref().unwrap().manifest.version, "0.9.0");
        }
        let mut host = LocalPlugins::open(dir);
        host.ensure_builtin();
        let record = host.records.get(id).expect("升级后的记录");
        assert_eq!(record.package.as_ref().unwrap().manifest.version, "1.4.0");
        assert!(!record.enabled, "升级不得改变启用开关");
        assert_eq!(record.storage, serde_json::json!({"seen": {"a": "done:1"}}));
        assert_eq!(record.values.get("__kept__").map(String::as_str), Some("__kept__"));
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn ensure_respects_keep_data_uninstall_and_removal_tombstone() -> Result<()> {
        let root = temp_root("uninstall");
        let dir = root.join("installed");
        let id = BUILTINS[1].id;

        let mut host = LocalPlugins::open(dir.clone());
        host.ensure_builtin();
        host.uninstall(id, true)?;
        assert!(host.records.get(id).unwrap().package.is_none());
        // 保留数据卸载的记录在重启补装后保持卸载状态。
        let mut host = LocalPlugins::open(dir.clone());
        host.ensure_builtin();
        assert!(host.records.get(id).unwrap().package.is_none());

        host.uninstall(id, false)?;
        assert!(!host.records.contains_key(id));
        assert!(read_removed(&dir).0.contains(id));
        // 彻底卸载写入墓碑，重启补装时不再自动装回。
        let mut host = LocalPlugins::open(dir.clone());
        host.ensure_builtin();
        assert!(!host.records.contains_key(id));

        // 手动从任意路径重装同 ID 解除墓碑，之后启动照常可用。
        let copy = root.join("copy");
        std::fs::create_dir_all(&copy)?;
        std::fs::write(copy.join("plugin.json"), BUILTINS[1].manifest)?;
        std::fs::write(copy.join("main.js"), BUILTINS[1].source)?;
        std::fs::write(copy.join("cover.png"), BUILTINS[1].cover)?;
        let mut host = LocalPlugins::open(dir.clone());
        host.install(&copy.join("plugin.json"))?;
        assert!(!read_removed(&dir).0.contains(id));
        let mut host = LocalPlugins::open(dir);
        host.ensure_builtin();
        assert!(host.records.contains_key(id));
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}

