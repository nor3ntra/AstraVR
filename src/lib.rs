#![deny(unsafe_code)]
pub mod avatar; pub mod interaction; pub mod locomotion; pub mod render; pub mod tracking;
pub use glam::{Quat,Vec2,Vec3};
#[cfg(all(windows, feature = "pcvr-runtime"))]
pub mod physics;
pub mod hand;
#[cfg(all(windows, feature = "pcvr-runtime"))]
pub mod asset;
#[cfg(all(windows, feature = "pcvr-runtime"))]
pub mod retarget;
#[cfg(all(windows, feature = "pcvr-runtime"))]
#[allow(unsafe_code)]
pub mod fsr;
