//! The track converter (`docs/06-track-editor.md`): a neutral scene ([`scene::Scene`], what
//! the Maya package sends) to Screamer Rally's own track files, written exactly as the game's
//! loaders, physics, AI and renderer read them. Pure Rust, no Windows code: the editor game
//! links it for the live link, `srtool` for command-line builds and round-trip tests.

pub mod areas;
pub mod bits;
pub mod border;
pub mod cheer;
pub mod compile;
pub mod data;
pub mod derive;
pub mod drive;
pub mod laps;
pub mod geom;
pub mod gfx;
pub mod landmarks;
pub mod link;
pub mod notes;
pub mod pack;
pub mod reflection;
pub mod sample;
pub mod scene;
pub mod sight;
pub mod sun;
pub mod texture;
pub mod tunnels;
pub mod tv;
pub mod world;
