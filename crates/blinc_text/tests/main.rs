//! The integration tests, as one binary: each file is a module, so the
//! crate and its dependencies are linked once rather than once per file.

mod cff_rasterize;
mod colr;
mod fallback_layout;
mod registry_font_file;
mod subpixel_cost;
mod variable_weight;

mod shape_plans;
mod shaping_migration;
