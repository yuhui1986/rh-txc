//! 增量事件日志:占地/释放/移动(M5 详细设计 §11.3)。

use rusqlite::{params, Connection};

use crate::error::PersistenceError;

use super::sqlite::rfc3339_utc;

/// 游戏事件(§11.3 event_type:"occupy" / "release" / "move")。
///
/// Move 事件在行军到达目的地时记录一次;schema 只有一组 x/y,
/// 存目的地坐标(出发地在 from 字段,仅用于调用方日志上下文)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameEvent {
    Occupy {
        player_id: u32,
        x: u16,
        y: u16,
    },
    Release {
        player_id: u32,
        x: u16,
        y: u16,
    },
    Move {
        player_id: u32,
        from: (u16, u16),
        to: (u16, u16),
    },
}

/// 记录事件(§11.3)。
pub fn log_event(conn: &Connection, tick: u64, event: &GameEvent) -> Result<(), PersistenceError> {
    let (event_type, player_id, x, y) = match event {
        GameEvent::Occupy { player_id, x, y } => ("occupy", *player_id, Some(*x), Some(*y)),
        GameEvent::Release { player_id, x, y } => ("release", *player_id, Some(*x), Some(*y)),
        GameEvent::Move { player_id, to, .. } => ("move", *player_id, Some(to.0), Some(to.1)),
    };
    conn.execute(
        "INSERT INTO event_log (tick, event_type, player_id, x, y, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            i64::try_from(tick).unwrap_or(i64::MAX),
            event_type,
            i64::from(player_id),
            x.map(i64::from),
            y.map(i64::from),
            rfc3339_utc(std::time::SystemTime::now())
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::sqlite::init_schema;

    fn in_memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        init_schema(&conn).expect("schema");
        conn
    }

    type EventRow = (u64, String, u32, Option<u16>, Option<u16>);

    fn read_all(conn: &Connection) -> Vec<EventRow> {
        let mut stmt = conn
            .prepare("SELECT tick, event_type, player_id, x, y FROM event_log ORDER BY id")
            .expect("prepare");
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)? as u64,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as u32,
                r.get::<_, Option<i64>>(3)?.map(|v| v as u16),
                r.get::<_, Option<i64>>(4)?.map(|v| v as u16),
            ))
        })
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
    }

    /// DoD:事件日志正确记录(占地/释放/移动)。
    #[test]
    fn log_event_records_all_types() {
        let conn = in_memory_db();
        log_event(
            &conn,
            1,
            &GameEvent::Occupy {
                player_id: 1,
                x: 10,
                y: 20,
            },
        )
        .expect("occupy");
        log_event(
            &conn,
            2,
            &GameEvent::Release {
                player_id: 1,
                x: 10,
                y: 20,
            },
        )
        .expect("release");
        log_event(
            &conn,
            3,
            &GameEvent::Move {
                player_id: 2,
                from: (0, 0),
                to: (5, 5),
            },
        )
        .expect("move");

        let rows = read_all(&conn);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], (1, "occupy".into(), 1, Some(10), Some(20)));
        assert_eq!(rows[1], (2, "release".into(), 1, Some(10), Some(20)));
        assert_eq!(
            rows[2],
            (3, "move".into(), 2, Some(5), Some(5)),
            "x/y = 目的地"
        );
    }

    #[test]
    fn log_event_keeps_insertion_order() {
        let conn = in_memory_db();
        for i in 0..5u64 {
            log_event(
                &conn,
                i,
                &GameEvent::Occupy {
                    player_id: 1,
                    x: i as u16,
                    y: 0,
                },
            )
            .expect("log");
        }
        let rows = read_all(&conn);
        let xs: Vec<u16> = rows.iter().map(|r| r.3.expect("x")).collect();
        assert_eq!(xs, vec![0, 1, 2, 3, 4]);
    }
}
