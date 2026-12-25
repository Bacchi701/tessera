//! Lógica de Tessera sin dependencias de Windows.
//!
//! Todo lo que decide algo (dónde va una ventana, qué se dibuja, cuándo se
//! pausa) vive aquí para poder probarse en cualquier sistema. El crate `app`
//! solo traduce estas decisiones a llamadas de Win32.
#![forbid(unsafe_code)]

pub mod anim;
pub mod command;
pub mod config;
pub mod geom;
pub mod keys;
pub mod layout;
pub mod panels;
pub mod policy;
pub mod rules;
pub mod search;
pub mod template;
pub mod ui;
pub mod wm;
