//! Shared host services: callers supply review, vault and transport ports.
#[cfg(feature = "storage")]
pub mod oura;
#[cfg(feature = "live-oura")]
pub mod oura_browser;
#[cfg(feature = "live-oura")]
pub mod oura_callback;
#[cfg(feature = "storage")]
pub mod oura_credentials;
#[cfg(feature = "storage")]
pub mod oura_http;
#[cfg(feature = "live-oura")]
pub mod oura_live_http;
#[cfg(feature = "live-oura")]
pub mod oura_secure_input;

#[cfg(feature = "storage")]
#[allow(
    dead_code,
    reason = "Reuse frozen Staging implementation; legacy replay-only EventInput is not a library consumer"
)]
pub mod files;
#[cfg(feature = "storage")]
pub mod oura_assets;
#[cfg(feature = "storage")]
pub mod oura_flow;
#[cfg(feature = "live-oura")]
pub mod oura_o3_host;
#[cfg(feature = "live-oura")]
#[allow(
    dead_code,
    reason = "Reuse the frozen terminal owner and queue; legacy host helpers remain unused in this library"
)]
mod terminal;

#[cfg(feature = "live-oura")]
mod lease;

#[cfg(feature = "live-oura")]
pub mod oura_real_host;

#[cfg(feature = "live-oura")]
pub mod connect_auth_transport;
#[cfg(feature = "live-oura")]
pub mod garmin_personal_http;
#[cfg(feature = "live-oura")]
pub mod eight_sleep;
#[cfg(feature = "live-oura")]
pub mod connect_service;

#[cfg(feature = "live-oura")]
pub mod connect_local;
