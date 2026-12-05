# wgpu-hal 26.0.5 with two changes for Blinc

This folder is the published `wgpu-hal` 26.0.5 crate. The root `Cargo.toml` uses it in place of
the crates.io copy, through `[patch.crates-io]`. Only workspace builds use it. A crate that
depends on `blinc_gpu` from crates.io gets the published `wgpu-hal`.

## The first change: no empty command buffers

wgpu records each render pass into its own command buffer, and adds one more before it for the
pass's resource transitions. On Metal, a transition encodes nothing, but the published crate makes
an `MTLCommandBuffer` in `begin_encoding` anyway. Each of these empty buffers is created,
committed and completed, and each costs CPU time in the app and in Metal's queue thread.

In this copy, the Metal command encoder waits for the first command that needs an
`MTLCommandBuffer`, and makes it then. If nothing was encoded, `end_encoding` returns no buffer and
`submit` skips it. The fence signal goes on the last buffer that has commands. If no buffer has
commands, the signal goes on a new buffer, as before.

This change is in `src/metal/command.rs`, `src/metal/mod.rs` and `src/metal/device.rs`. The other
backends are unchanged. `Cargo.toml` also allows the `mismatched_lifetime_syntaxes` lint. Cargo
hides the warnings of a registry crate, but not of a path dependency such as this one.

## The second change: a switch for presenting in the transaction

When a window is resized, it shows the last frame scaled to the new size until a frame at that
size arrives. A Metal layer avoids this if it presents each frame in the same Core Animation
transaction as the resize.

The published crate supports this through the field `present_with_transaction` of
`wgpu_hal::metal::Surface`. The surface sets the field when it is made, and `wgpu::Surface::as_hal`
returns only a shared reference, so an app cannot change the field later.

This copy makes the field an `AtomicBool` and adds `Surface::set_present_with_transaction(&self,
on)`. The method sets the field and the `presentsWithTransaction` property of the layer.
`configure` copies the field to the layer, and `acquire_texture` copies it into the frame. If the
field is on, `present` commits the command buffer, waits until the GPU schedules it, and then
presents the drawable. If the field is off, `present` asks the command buffer to present the
drawable. The change is in `src/metal/mod.rs` and `src/metal/surface.rs`.

The method does not exist in the published crate. `blinc_gpu` calls it only when its feature
`patched-wgpu-hal` is on, and it does not compile with the feature on and this change missing.
`blinc_app` forwards the feature. `blinc_app_examples` and `blinc-bench` turn it on. A build from
crates.io leaves it off, and its windows present each frame on the GPU's own schedule.

`blinc_app` calls the method before it acquires each frame of a window. It turns the switch on for
a frame drawn within 120 ms of a resize event and off for any other frame. The reasoning and the
measurements are in git-bug issue
4f4867510200f8f809e64747ce6d452c0a3918a691ef7e4c6abe884b4760f155.

## When wgpu is upgraded

1. Copy the new `wgpu-hal` from the cargo registry into this folder, in the version the root
   `Cargo.toml` pins.
2. Remove `Cargo.toml.orig`, `Cargo.lock`, `.cargo_vcs_info.json` and `.cargo-ok`.
3. If the new release makes Metal command buffers on first use, do not apply the first change. If
   it lets an app switch `presentsWithTransaction` while the surface is alive, do not apply the
   second change. Change `blinc_gpu::surface_present` to use the new way, and remove the
   `patched-wgpu-hal` feature. Apply the changes that remain. If none remain, remove this folder
   and the `[patch.crates-io]` entry.
4. Update `ci/workspace.lock`.

The measurements of the first change are in git-bug issue
7936e4bcdce1ff52853aebec21d68df924e60aa5f04f56d7e59f0479d62720e4.
