//! The example in the crate README, run as written.
#![cfg(feature = "headless")]

use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

#[test]
fn a_box_is_found_by_its_class() {
    if !Headless::available() {
        return; // no GPU adapter on this machine
    }
    let mut ui = Headless::new(400, 200).expect("headless");
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.mount(|_| div().class("card").w(120.0).h(40.0));
    ui.settle();

    assert!(ui.find(".card").is_some());
}
