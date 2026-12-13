//! Windows-only Win32, COM, WinRT, CoreAudio, SetupDi, and DPAPI subsystems.
// HWND, HKEY and HANDLE arguments are opaque handles handed to Win32, never dereferenced here.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub mod app_volumes;
pub mod async_bridge;
pub mod audio_meter;
pub mod bluetooth_battery;
pub mod bluetooth_control;
pub mod call_audio;
pub mod call_camera;
pub mod camera_activity;
pub mod dll_security;
pub mod handy_bridge;
pub mod microphone_activity;
pub mod msg_loop;
pub mod native;
pub mod screen_text;
pub mod sensor_record;
pub mod volume_service;
pub mod weather_location;
pub mod win_sqlite;
pub mod winrt_abi;
