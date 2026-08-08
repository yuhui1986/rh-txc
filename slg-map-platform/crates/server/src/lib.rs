//! SLG 游戏服务端库(M5 详细设计)。
//!
//! 库/二进制分离:集成测试(crates/server/tests/)需要以 `use server::...`
//! 访问公共 API(§13 integration.rs 用例),故模块挂在 lib 目标下。

pub mod ai;
pub mod aoi;
pub mod config;
pub mod error;
pub mod network;
pub mod persistence;
pub mod report;
pub mod sandbox;
pub mod state;
pub mod systems;
pub mod testutil;
pub mod tick;
