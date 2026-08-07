//! SQLite 操作:数据库打开与建表(M5 详细设计 §11.1)。

use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::PersistenceError;

/// 共享数据库句柄。
///
/// rusqlite `Connection` 是同步的;服务端多个 tokio 任务(Tick 循环 /
/// 启动恢复 / 停机快照)共享同一连接,故包一层 `Arc<Mutex<_>>`。
/// 设计 §11.2 的 `async fn` 签名相应落地为同步函数 + 调用方短暂持锁:
/// rusqlite 0.32 无 async 驱动,tokio-rusqlite 不在 §2.1 白名单
/// (偏差记录于任务执行记录 T4)。
pub type DbPool = Arc<Mutex<Connection>>;

/// 打开(或创建)数据库并初始化 §11.1 表结构。
///
/// 父目录需调用方预先创建(main.rs::open_database);本函数不做目录创建
/// (PersistenceError 变体由 §6.4 锁定,无 Io 变体)。
pub fn open_db(path: &str) -> Result<DbPool, PersistenceError> {
    let conn = Connection::open(path)?;
    init_schema(&conn)?;
    Ok(Arc::new(Mutex::new(conn)))
}

/// 建表(§11.1 schema 原样)。
pub(crate) fn init_schema(conn: &Connection) -> Result<(), PersistenceError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tick INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            data BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS event_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tick INTEGER NOT NULL,
            event_type TEXT NOT NULL,
            player_id INTEGER NOT NULL,
            x INTEGER,
            y INTEGER,
            created_at TEXT NOT NULL
        );",
    )?;
    Ok(())
}

/// 取数据库锁;中毒锁恢复内层连接(持久化故障不得导致服务崩溃)。
pub fn lock_db(db: &DbPool) -> MutexGuard<'_, Connection> {
    db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// RFC 3339 UTC 时间戳(如 `2026-08-07T00:00:00Z`)。
///
/// chrono 不在 §2.1 白名单,用 std 实现 civil 日期换算
/// (Howard Hinnant days→civil 算法)。
pub(crate) fn rfc3339_utc(now: std::time::SystemTime) -> String {
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // days since 1970-01-01 →  civil (year, month, day)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if mo <= 2 { y + 1 } else { y };
    format!("{year:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_db_creates_schema() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("game.db");
        let db = open_db(path.to_str().expect("utf8")).expect("open");
        let conn = lock_db(&db);
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .expect("prepare")
            .query_map([], |r| r.get(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect();
        assert!(tables.contains(&"event_log".to_string()));
        assert!(tables.contains(&"snapshots".to_string()));
    }

    #[test]
    fn open_db_is_idempotent() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("game.db");
        open_db(path.to_str().expect("utf8")).expect("open 1");
        open_db(path.to_str().expect("utf8")).expect("open 2(重建表不报错)");
    }

    #[test]
    fn rfc3339_known_values() {
        use std::time::{Duration, UNIX_EPOCH};
        assert_eq!(rfc3339_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_secs(1_577_836_800)),
            "2020-01-01T00:00:00Z"
        );
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_secs(1_786_060_800)),
            "2026-08-07T00:00:00Z"
        );
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_secs(1_786_060_800 + 3661)),
            "2026-08-07T01:01:01Z"
        );
    }
}
