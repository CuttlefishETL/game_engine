# Cargo check — error backlog (workspace root, all targets)

Command: `cargo check --workspace --all-targets --quiet`
Result: `game_engine` lib + lib tests fail to compile (39 errors, 7 warnings). No other crates listed.
Last verified: `cargo check ... | Select-String '^error' | Measure-Object` → 39 error lines.

## Appendix — unique error lines (verbatim, sorted)
- error: could not compile `game_engine` (lib test) due to 37 previous errors; 7 warnings emitted
- error: could not compile `game_engine` (lib) due to 37 previous errors; 7 warnings emitted
- error: couldn't read `src\core\gaphics\gl\new\../shaders/instanced.wgsl`: Не удается найти указанный файл. (os error 2)
- error: couldn't read `src\core\gaphics\gl\new\../shaders/picking.wgsl`: Не удается найти указанный файл. (os error 2)
- error: couldn't read `src\core\gaphics\gl\new\../shaders/static.wgsl`: Не удается найти указанный файл. (os error 2)
- error[E0405]: cannot find trait `ResourceProvider` in this scope
- error[E0425]: cannot find type `Faction` in this scope
- error[E0425]: cannot find type `InstanceManager` in this scope
- error[E0425]: cannot find type `Scene` in this scope
- error[E0425]: cannot find type `TilePosition` in this scope
- error[E0425]: cannot find type `Vertex` in this scope
- error[E0425]: cannot find value `resource_manager` in this scope
- error[E0425]: cannot find value `resources` in this scope
- error[E0432]: unresolved import `crate::core::gaphics::common::static_scene::StaticSceneProvider`
- error[E0432]: unresolved import `crate::core::gaphics::gl::animation::AnimationEvaluator`
- error[E0432]: unresolved import `crate::core::resource`
- error[E0433]: failed to resolve: could not find `common` in `core`
- error[E0433]: failed to resolve: could not find `tactical` in `core`
- error[E0433]: failed to resolve: use of undeclared type `Faction`
- error[E0583]: file not found for module `common`
1. **Wrong module path in `instanced_renderer.rs` / `instanced_renderer.rs`**
   - `crate::core::tactical::gl::new::...` does not exist; actual path is `crate::core::gaphics::gl::new::...`.
   - Errors: E0433 at `instanced_renderer.rs:41,42,101,110`; `instanced_renderer.rs:41,42,101,110`.
   - Fix: use `crate::core::gaphics::gl::new::{animated, static_}` or direct `use ...::AnimatedRenderer/StaticRenderer`.

2. **Missing module `common` under `core` (E0433/E0432 chain)**
   - `crate::core::common` not found; `crate::core::gaphics::common` is the existing one.
   - `crate::core::resource` unresolved; `crate::core::gaphics::common::static_scene::StaticSceneProvider` unresolved.
   - `animation::AnimationEvaluator` import fails because `crate::core::gaphics::gl::animation` is not the same as
     `crate::core::gaphics::gl::new::animation` (or the module is not exported).
   - Fix: audit `core/mod.rs` and `core/gaphics/mod.rs` exports; re-export `common`, `resource`, and `animation`
     under the paths that `new/*` expects, or update imports to the real locations.

3. **Shader files not found (E0583 + file-not-found)**
   - `src/core/gaphics/gl/new/../shaders/instanced.wgsl`, `picking.wgsl`, `static.wgsl` missing.
   - Fix: create the three `.wgsl` files at `src/core/gaphics/gl/shaders/` with correct entry points, or move the
     existing shaders there and update `include_str!` paths.

4. **Missing trait/type imports in `new/*`**
   - `ResourceProvider` not in scope (`animated.rs:50`, `instance_manager.rs:...`).
     Fix: `use crate::common::provider::ResourceProvider;` (or correct path).
   - `Scene` not in scope (`animated.rs:116`, `static_.rs:60`, `instance_manager.rs:142`).
     Fix: import the project's `Scene` type (not `gltf::Scene`).
   - `Faction` / `TilePosition` not in scope (`instance_manager.rs:662,672`).
     Fix: import the ECS components or gate that code behind a feature.
   - `for_each_instance` signature references `ResourceProvider` without import (`instance_manager.rs:618`).

5. **Unused imports (warnings)**
   - `glam::Mat4` in `bone_renderer.rs:2`, `animation/bone_renderer.rs:2`, `new/animated.rs:2`.
   - `wgpu::util::DeviceExt` in `bone_renderer.rs:3`, `animation/bone_renderer.rs:3`.
   - `BindGroupLayout`, `BufferDescriptor` in `new/instanced_renderer.rs:3`.
   - `Buffer` in `new/picking.rs:2`.

## Ordered plan (analysis only — no file edits)
1. **Path correction (blocking).**
   - In `instanced_renderer.rs` (and any file using `crate::core::tactical`), replace with `crate::core::gaphics`.
   - Add `use crate::core::gaphics::gl::new::{animated, static_};` and refer to `animated::AnimatedRenderer`,
     `static_::StaticRenderer`.

2. **Module map repair (blocking).**
   - In `core/mod.rs`, ensure `pub mod gaphics;` is present and `gaphics/mod.rs` re-exports `common`, `resource`,
     and `animation` where needed.
   - In `core/gaphics/gl/mod.rs`, add `pub mod animation;` (or re-export) so `crate::core::gaphics::gl::animation`
     resolves; or update `new/instanced_renderer.rs` to use `crate::core::gaphics::gl::new::animation`.
   - Confirm `crate::core::resource` exists; if not, add `pub mod resource;` under `core` or fix imports to
     `crate::core::gaphics::resource`.

3. **Shader files (blocking).**
   - Create `src/core/gaphics/gl/shaders/instanced.wgsl`, `static.wgsl`, `picking.wgsl` with the expected entry points
     (`vs_main`/`fs_main`). If they exist elsewhere, move/copy them and update `include_str!` paths.

4. **Trait/type imports (blocking).**
   - Add `ResourceProvider` import to `animated.rs`, `static_.rs`, `instance_manager.rs`.
   - Import the project `Scene` type into `animated.rs`, `static_.rs`, `instance_manager.rs`.
   - Import `Faction` and `TilePosition` into `instance_manager.rs`, or gate behind `#[cfg(feature = "game")]`.

5. **Instance manager method scope.**
   - Ensure `for_each_instance` and `update_from_scene` see `ResourceProvider` and `Scene` via the same imports.
   - If `Faction`/`TilePosition` are game-only, stub for lib build.

6. **Warnings cleanup (non-blocking, after errors).**
   - Remove the unused imports listed above.

7. **Re-check gate.**
   - Run `cargo check --workspace --all-targets --quiet` again.
   - Success criterion: 0 errors; warnings may remain but must be enumerated.
   - If errors remain, list each with file:line and owner; do not start implementation until the list is empty.

## Validation (read-only)
- `cargo check` must pass for `game_engine` lib and lib tests.
- No changes to public `RenderEngine` trait surface.
- `tests/static_sync.rs` and the new `tests/animated_pick.rs` (from the parity plan) must compile once the
  import/path errors are fixed.

## Out of scope (for this analysis)
- Implementing the bind-group parity changes from the previous plan.
- Performance, culling, shader material changes, UI.

## Next step (separate turn)
- After this plan is approved, create a second plan that sequences: path fix → module map → shaders → imports →
  feature-gating → warning cleanup → re-check → then the picking-parity tasks.