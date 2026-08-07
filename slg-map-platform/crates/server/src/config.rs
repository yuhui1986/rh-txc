//! 服务端配置(M5 详细设计 §4、§14-T0)。
//!
//! 配置来源优先级:默认值 → 环境变量(`SERVER_*`)→ 命令行参数。
//! 白名单未包含 clap/toml,故命令行参数手工解析,配置文件用环境变量替代。

use crate::error::ServerError;

/// 服务端配置(§4)。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ServerConfig {
    pub listen_addr: String,         // 默认 "0.0.0.0:8080"
    pub map_dir: String,             // runtime/ 路径
    pub tick_rate_hz: u32,           // 默认 1
    pub snapshot_interval_secs: u64, // 默认 60
    pub db_path: String,             // 默认 "data/game.db"
    pub max_players: u32,            // 默认 100
    pub aoi_radius_chunks: u16,      // 默认 2(以 chunk 为单位)
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen_addr: "0.0.0.0:8080".into(),
            map_dir: "runtime/".into(),
            tick_rate_hz: 1,
            snapshot_interval_secs: 60,
            db_path: "data/game.db".into(),
            max_players: 100,
            aoi_radius_chunks: 2,
        }
    }
}

/// 命令行用法说明(`--help` 输出)。
pub const USAGE: &str = "\
用法: server [选项]
  --map-dir <路径>               runtime/ 地图目录
  --listen-addr <addr:port>      WebSocket 监听地址
  --tick-rate-hz <N>             逻辑 tick 频率
  --snapshot-interval-secs <N>   快照间隔(秒)
  --db-path <路径>               SQLite 数据库路径
  --max-players <N>              最大玩家数
  --aoi-radius-chunks <N>        AOI 半径(chunk 数)
  --help                         显示本帮助
环境变量 SERVER_MAP_DIR / SERVER_LISTEN_ADDR / SERVER_TICK_RATE_HZ /
SERVER_SNAPSHOT_INTERVAL_SECS / SERVER_DB_PATH / SERVER_MAX_PLAYERS /
SERVER_AOI_RADIUS_CHUNKS 可覆盖默认值,命令行参数优先级最高。";

impl ServerConfig {
    /// 从命令行参数构造配置(默认值 → 环境变量 → 命令行)。
    pub fn from_args(args: &[String]) -> Result<Self, ServerError> {
        let mut cfg = Self::default();
        cfg.apply_env();
        cfg.apply_cli(args)?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("SERVER_LISTEN_ADDR") {
            self.listen_addr = v;
        }
        if let Ok(v) = std::env::var("SERVER_MAP_DIR") {
            self.map_dir = v;
        }
        if let Ok(v) = std::env::var("SERVER_TICK_RATE_HZ") {
            if let Ok(n) = v.parse() {
                self.tick_rate_hz = n;
            }
        }
        if let Ok(v) = std::env::var("SERVER_SNAPSHOT_INTERVAL_SECS") {
            if let Ok(n) = v.parse() {
                self.snapshot_interval_secs = n;
            }
        }
        if let Ok(v) = std::env::var("SERVER_DB_PATH") {
            self.db_path = v;
        }
        if let Ok(v) = std::env::var("SERVER_MAX_PLAYERS") {
            if let Ok(n) = v.parse() {
                self.max_players = n;
            }
        }
        if let Ok(v) = std::env::var("SERVER_AOI_RADIUS_CHUNKS") {
            if let Ok(n) = v.parse() {
                self.aoi_radius_chunks = n;
            }
        }
    }

    fn apply_cli(&mut self, args: &[String]) -> Result<(), ServerError> {
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            match arg {
                "--map-dir" => self.map_dir = take_value(args, &mut i, arg)?,
                "--listen-addr" => self.listen_addr = take_value(args, &mut i, arg)?,
                "--tick-rate-hz" => {
                    self.tick_rate_hz = parse_value(&take_value(args, &mut i, arg)?, arg)?
                }
                "--snapshot-interval-secs" => {
                    self.snapshot_interval_secs = parse_value(&take_value(args, &mut i, arg)?, arg)?
                }
                "--db-path" => self.db_path = take_value(args, &mut i, arg)?,
                "--max-players" => {
                    self.max_players = parse_value(&take_value(args, &mut i, arg)?, arg)?
                }
                "--aoi-radius-chunks" => {
                    self.aoi_radius_chunks = parse_value(&take_value(args, &mut i, arg)?, arg)?
                }
                other => {
                    return Err(ServerError::MapLoadError(format!(
                        "config: unknown argument '{other}' (see --help)"
                    )));
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ServerError> {
        if self.tick_rate_hz == 0 {
            return Err(ServerError::MapLoadError(
                "config: tick_rate_hz must be >= 1".into(),
            ));
        }
        if self.map_dir.is_empty() {
            return Err(ServerError::MapLoadError(
                "config: map_dir must not be empty".into(),
            ));
        }
        Ok(())
    }
}

/// 取 `--flag value` 形式的值;缺失时报错。
fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, ServerError> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| ServerError::MapLoadError(format!("config: {flag} requires a value")))
}

/// 数值解析;失败时报配置错误。
fn parse_value<T: std::str::FromStr>(raw: &str, flag: &str) -> Result<T, ServerError> {
    raw.parse::<T>()
        .map_err(|_| ServerError::MapLoadError(format!("config: invalid value '{raw}' for {flag}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 配置解析错误在 T0 复用 `ServerError::MapLoadError`(§6.4 无专用变体)。
    fn is_config_err(res: &Result<ServerConfig, ServerError>) -> bool {
        matches!(res, Err(ServerError::MapLoadError(_)))
    }

    #[test]
    fn default_values() {
        let cfg = ServerConfig::default();
        assert_eq!(cfg.listen_addr, "0.0.0.0:8080");
        assert_eq!(cfg.map_dir, "runtime/");
        assert_eq!(cfg.tick_rate_hz, 1);
        assert_eq!(cfg.snapshot_interval_secs, 60);
        assert_eq!(cfg.db_path, "data/game.db");
        assert_eq!(cfg.max_players, 100);
        assert_eq!(cfg.aoi_radius_chunks, 2);
    }

    #[test]
    fn cli_overrides_defaults() {
        let args = ["--map-dir", "target/runtime", "--tick-rate-hz", "2"]
            .map(str::to_string)
            .to_vec();
        let cfg = ServerConfig::from_args(&args).expect("parse");
        assert_eq!(cfg.map_dir, "target/runtime");
        assert_eq!(cfg.tick_rate_hz, 2);
    }

    #[test]
    fn unknown_argument_rejected() {
        let args = ["--bogus"].map(str::to_string).to_vec();
        assert!(is_config_err(&ServerConfig::from_args(&args)));
    }

    #[test]
    fn missing_value_rejected() {
        let args = ["--map-dir"].map(str::to_string).to_vec();
        assert!(is_config_err(&ServerConfig::from_args(&args)));
    }

    #[test]
    fn invalid_number_rejected() {
        let args = ["--tick-rate-hz", "abc"].map(str::to_string).to_vec();
        assert!(is_config_err(&ServerConfig::from_args(&args)));
    }

    #[test]
    fn zero_tick_rate_rejected() {
        let args = ["--tick-rate-hz", "0"].map(str::to_string).to_vec();
        assert!(is_config_err(&ServerConfig::from_args(&args)));
    }
}
