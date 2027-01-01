//! Capa de Windows de Tessera. Traduce las decisiones de `tessera-core` a Win32.
//!
//! Reglas de la casa:
//! - Nada se inyecta en otros procesos.
//! - El único gancho de teclado es el de [`input`], que se puede desactivar.
//! - El hilo principal solo despierta por eventos o por temporizadores.
//! - Los procedimientos de ventana solo encolan; el trabajo se hace en
//!   [`app::run`], así que no hay reentradas.
#![cfg(windows)]

pub mod animator;
pub mod app;
pub mod arrivals;
pub mod audio;
pub mod autostart;
pub mod behind;
pub mod board;
pub mod bridge;
pub mod captures;
pub mod center;
pub mod clipboard;
pub mod copies;
pub mod drag;
pub mod files;
pub mod folders;
pub mod frame;
pub mod glass;
pub mod glazier;
pub mod guard;
pub mod hand;
pub mod helper;
pub mod icons;
pub mod index;
pub mod input;
pub mod ipc;
pub mod letters;
pub mod log;
pub mod notify;
pub mod openers;
pub mod pages;
pub mod paths;
pub mod programs;
pub mod progress;
pub mod recovery;
pub mod region;
pub mod replace;
pub mod reveal;
pub mod sample;
pub mod side;
pub mod stage;
pub mod steam;
pub mod surface;
pub mod thumbs;
pub mod trash;
pub mod tray;
pub mod tweaks;
pub mod usage;
pub mod win;
