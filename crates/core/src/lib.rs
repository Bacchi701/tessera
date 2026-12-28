//! Lógica de Tessera sin dependencias de Windows.
//!
//! Todo lo que decide algo (dónde va una ventana, qué se dibuja, cuándo se
//! pausa) vive aquí para poder probarse en cualquier sistema. El crate `app`
//! solo traduce estas decisiones a llamadas de Win32.
#![forbid(unsafe_code)]

pub mod almanac;
pub mod anim;
pub mod bits;
pub mod bridge;
pub mod calc;
pub mod calc_view;
pub mod calculator;
pub mod catalog;
pub mod center;
pub mod center_view;
pub mod codec;
pub mod command;
pub mod config;
pub mod cpu;
pub mod dates;
pub mod disk;
pub mod disk_view;
pub mod docs;
pub mod edit;
pub mod files;
pub mod find;
pub mod formula;
pub mod geom;
pub mod graph;
pub mod keys;
pub mod layout;
pub mod lens;
pub mod live;
pub mod math;
pub mod menu;
pub mod news;
pub mod night;
pub mod notes;
pub mod notes_menu;
pub mod notes_view;
pub mod notices;
pub(crate) mod notices_view;
pub mod notify;
pub mod number;
pub mod overview;
pub mod pad;
pub mod page;
pub mod paint;
pub mod panels;
pub mod paper;
pub mod photo;
pub mod photo_view;
pub mod policy;
pub mod reach;
pub mod roll;
pub mod rules;
pub mod search;
pub mod seek;
pub mod services;
pub mod sheet;
pub mod shelf;
pub mod spell;
pub mod start;
pub mod startup;
pub mod strip;
pub mod table;
pub mod tasks;
pub mod tasks_view;
pub mod template;
pub mod text;
pub mod treemap;
pub mod ui;
pub mod units;
pub mod usage;
pub mod wm;
pub mod writer;
