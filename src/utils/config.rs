//! 应用配置持久化：`%APPDATA%/pm-report-gpui/config.json` + keyring 密码托管。
//!
//! 设计对照 Java 版界面回填体验：
//! - json 文件只存 ip/port/db_name/user（**严禁**含密码，明文落盘属安全红线）。
//! - 密码单独走系统凭据库（keyring crate，service `pm-report-gpui`、user `db-password`）；
//!   keyring 不可用（无凭据管理器/被拒）时静默降级为内存态：load 得空密码、save 不落盘。
//! - 文件不存在或 json 损坏 → 返回 `Default`（首次启动体验）。
//!
//! `load_from`/`save_to` 以目录为参数，是 `load`/`save` 的可测试内核（临时目录 round-trip，
//! 不污染真实 AppData）；`load`/`save` 固定指向 `%APPDATA%/pm-report-gpui`。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::utils::db::DbConfig;

/// 应用配置：当前仅数据库连接段（后续视图状态等再扩展）。
#[derive(Clone, Debug, Default)]
pub struct AppConfig {
    /// 数据库连接配置
    pub db: DbConfig,
}

// ---- serde 实现：DbConfig 无派生，这里手动桥接并显式排除 password ----

/// json 落盘形态：只含非敏感字段，密码永不出现。
#[derive(Serialize, Deserialize, Default)]
struct DbConfigDisk {
    ip: String,
    port: String,
    db_name: String,
    user: String,
}

#[derive(Serialize, Deserialize, Default)]
struct AppConfigDisk {
    db: DbConfigDisk,
}

impl Serialize for AppConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // 刻意丢弃 password 字段：序列化即安全边界
        AppConfigDisk {
            db: DbConfigDisk {
                ip: self.db.ip.clone(),
                port: self.db.port.clone(),
                db_name: self.db.db_name.clone(),
                user: self.db.user.clone(),
            },
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for AppConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // 密码不来自 json：反序列化得不含密码的配置，随后由 load 层从 keyring 补齐
        let disk = AppConfigDisk::deserialize(deserializer)?;
        Ok(AppConfig {
            db: DbConfig {
                ip: disk.db.ip,
                port: disk.db.port,
                db_name: disk.db.db_name,
                user: disk.db.user,
                password: String::new(),
            },
        })
    }
}

/// keyring 服务名与账号名（Windows 凭据管理器 / macOS 钥匙串条目标识）
#[cfg_attr(test, allow(dead_code))]
const KEYRING_SERVICE: &str = "pm-report-gpui";
#[cfg_attr(test, allow(dead_code))]
const KEYRING_USER: &str = "db-password";

/// 从系统凭据库读数据库密码；任何失败（无后端/被拒/无条目）静默返回空串。
fn read_password() -> String {
    // 测试环境不触碰真实系统凭据库（隔离性：单测严禁依赖/污染外部状态）
    #[cfg(not(test))]
    {
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .and_then(|e| e.get_password())
            .unwrap_or_default()
    }
    #[cfg(test)]
    {
        String::new()
    }
}

/// 将数据库密码写入系统凭据库；任何失败静默降级为内存态（不报错、不落盘）。
///
/// - `password`：待持久化的明文密码（仅写入系统凭据库，绝不落盘 json）
fn write_password(#[cfg_attr(test, allow(unused_variables))] password: &str) {
    // 同上：测试环境为无操作内核，保证单测隔离；正式环境仅 keyring 后端使用
    #[cfg(not(test))]
    {
        // set_password 本身即覆写语义，无需删除旧条目
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
            let _ = entry.set_password(password);
        }
    }
}

/// 计算配置文件路径：`<dir>/pm-report-gpui/config.json`。
///
/// - `dir`：配置根目录（正式环境为 `%APPDATA%`）
fn config_path(dir: &Path) -> PathBuf {
    dir.join("pm-report-gpui").join("config.json")
}

/// 从默认位置 `%APPDATA%/pm-report-gpui/config.json` 加载配置。
///
/// 文件不存在/损坏 → `Default`；密码从 keyring 补齐（失败得空串）。
pub fn load() -> AppConfig {
    // %APPDATA% 缺失（极端环境）视同首启，走 Default
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    match appdata {
        Some(dir) => load_from(&dir),
        None => AppConfig::default(),
    }
}

/// 从指定根目录加载配置（可测试内核，`load` 的目录参数化版本）。
///
/// - `dir`：配置根目录
pub fn load_from(dir: &Path) -> AppConfig {
    let path = config_path(dir);
    // 读失败/解析失败统一回退 Default：损坏的配置不应阻断启动
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<AppConfig>(&text).ok())
        .unwrap_or_default_with_password(read_password())
}

/// 将配置保存到默认位置 `%APPDATA%/pm-report-gpui/config.json`。
///
/// json 只含非敏感字段；密码走 keyring（失败静默，仅内存态）。
pub fn save(cfg: &AppConfig) {
    if let Some(dir) = std::env::var_os("APPDATA").map(PathBuf::from) {
        save_to(&dir, cfg);
    }
}

/// 将配置保存到指定根目录（可测试内核）。
///
/// - `dir`：配置根目录
/// - `cfg`：待保存配置
pub fn save_to(dir: &Path, cfg: &AppConfig) {
    let path = config_path(dir);
    // 写盘或序列化失败仅打印到 stderr：持久化是尽力而为，不打断主流程
    match serde_json::to_string_pretty(cfg) {
        Ok(text) => {
            if let Some(parent) = path.parent() {
                // 首次启动目录不存在，自动创建
                if std::fs::create_dir_all(parent).is_err() {
                    eprintln!("配置目录创建失败：{}", parent.display());
                    return;
                }
            }
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("配置写入失败：{}", e);
            } else {
                // json 落盘成功后托管密码；keyring 失败静默（内存态由调用方持有）
                write_password(&cfg.db.password);
            }
        }
        Err(e) => eprintln!("配置序列化失败：{e}"),
    }
}

/// 补齐密码的辅助构造（避免 Default trait 上引入 I/O 语义）。
impl AppConfig {
    /// 以当前配置为基础填充从 keyring 读取的密码。
    ///
    /// - `password`：凭据库读出的密码（失败时空串）
    fn with_password(mut self, password: String) -> Self {
        self.db.password = password;
        self
    }
}

/// 给 `Option<AppConfig>` 补密码的私有糖（None 时等价 Default）。
trait DefaultWithPassword {
    fn unwrap_or_default_with_password(self, password: String) -> AppConfig;
}

impl DefaultWithPassword for Option<AppConfig> {
    fn unwrap_or_default_with_password(self, password: String) -> AppConfig {
        self.unwrap_or_default().with_password(password)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时目录夹具：每个用例独立目录，用例间零状态依赖
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            // 测试目标目录位于 target/ 下，天然随 cargo clean 清理，不污染仓库
            let dir = std::env::temp_dir().join(format!("pm-report-gpui-cfg-test-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn should_round_trip_config_in_temp_dir() {
        let tmp = TempDir::new("roundtrip");
        // 初始无文件 → Default
        assert_eq!(load_from(&tmp.0).db.ip, "");
        // 改 → 存 → 读，非敏感字段相等
        let cfg = AppConfig {
            db: DbConfig {
                ip: "10.0.0.1".into(),
                port: "5432".into(),
                db_name: "mydb".into(),
                user: "postgres".into(),
                password: "secret-pw".into(),
            },
        };
        save_to(&tmp.0, &cfg);
        let loaded = load_from(&tmp.0);
        assert_eq!(loaded.db.ip, "10.0.0.1");
        assert_eq!(loaded.db.port, "5432");
        assert_eq!(loaded.db.db_name, "mydb");
        assert_eq!(loaded.db.user, "postgres");
        // 测试 cfg 下 keyring 为无操作内核 → 密码回读为空（隔离验证）
        assert_eq!(loaded.db.password, "");
    }

    #[test]
    fn should_never_write_password_into_json_file() {
        let tmp = TempDir::new("no-password");
        let cfg = AppConfig {
            db: DbConfig {
                ip: "h".into(),
                port: "1".into(),
                db_name: "d".into(),
                user: "u".into(),
                password: "SUPER-SECRET-123".into(),
            },
        };
        save_to(&tmp.0, &cfg);
        let content = std::fs::read_to_string(config_path(&tmp.0)).unwrap();
        // 密码值与键名都不得出现在文件内容中
        assert!(!content.contains("SUPER-SECRET-123"));
        assert!(!content.contains("password"));
    }

    #[test]
    fn should_fall_back_to_default_when_json_corrupted() {
        let tmp = TempDir::new("corrupted");
        let path = config_path(&tmp.0);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // 故意写非法 json：损坏不阻断启动
        std::fs::write(&path, "{ 不是合法 json").unwrap();
        let loaded = load_from(&tmp.0);
        assert_eq!(loaded.db.ip, "");
        assert_eq!(loaded.db.user, "");
    }
}
