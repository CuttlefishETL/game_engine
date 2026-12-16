# Instanced Renderer — Static/Animated Unification & Picking Parity

## Goal
Make static and animated rendering use one code path with correct bind-group indices,
and guarantee picking parity (same draw order, same instance-id write) so `pick(x,y)`
returns the exact instance rendered at that pixel.

## Non-goals
- No asset format changes.
- No new runtime features beyond parity fixes.
- No winit/event loop changes.

## Current state (evidence)
- `instanced_renderer.rs:41-42` holds `animated_renderer` and `static_renderer`.
- `instanced_renderer.rs:164-170` exposes `render_animated`/`render_static` with `is_picking`.
- `animated.rs:366-395` bind-group layout:
  - 0 = uniforms
  - 1 = picking uniform (only when `is_picking`)
  - 2 = bones
  - 3 = material
  - 4 = instance data
  - 5 = instance id (only when `is_picking`)
- `static_.rs:270-296` bind-group layout:
  - 0 = uniforms
  - 1 = picking uniform (only when `is_picking`)
  - 2 = material
  - 3 = instance data
  - 4 = instance id (only when `is_picking`)
- `picking.rs:29-130` does:
  - `update_picking_uniform(0, 0.0)`
  - single encoder/render pass
  - `render_static(.., true)` then `render_animated(.., true)`
  - copy 1px → map → `u32` id (0 ⇒ None)
- `instance_manager.rs:16-25` owns `AnimatedInstanceManager` + `StaticInstanceManager`.
- `instance_manager.rs:142-146` `update_from_scene` updates both.
- `render/scene.rs:11-26` `RenderInstance.instance_id` is the picking id (game-side resolves).
- `render/tactical.rs:273-277` unified frame path: static → animated, both `is_picking=false`.
- `render/tactical.rs:290-301` `pick` forwards to `PickingManager::pick`.
- `tests/static_sync.rs:1-24` expects `pick(32,32) == Some(42)` for a single static quad.
- `tests/animated_sync.rs:1-29` builds a skinned instance but does not assert a pick value.

## Problems
1. **Bind-group index drift.** Static uses 2/3/4 for material/instance/id; animated uses 2/3/4/5 with bones at 2.
   Any shared helper must not assume the same indices.
2. **Picking uniform scope.** `update_picking_uniform` is per-renderer, but the pass is shared; the animated path
   reads bind-group 1 while static writes it — both must see the same buffer and offset.
3. **Draw-order parity.** Frame renders static→animated; picking does the same. If animated writes instance ids
   to a different buffer than static, the 1px read must be taken from the same attachment after both draws.
4. **No test asserts animated picking.** `animated_sync.rs` stops after `render_frame`; no `pick` check.

## Decision
- Enforce one bind-group index map for both paths (static/animated):
  - 0 = uniforms
  - 1 = picking uniform (single shared buffer + bind group owned by `InstancedRenderer`; both sub-renderers bind index 1 when `is_picking=true`)
  - 2 = material
  - 3 = instance data
  - 4 = instance id (bound only when `is_picking=true`)
  - animated-only: bones move to 5 when `is_picking=true`; otherwise bones at 2 and material shifts to 3,
    instance data to 4, instance id to 5. The unified map is the *target*; animated must remap internally
    to match it when `is_picking` toggles.
- `InstancedRenderer` owns exactly one picking uniform buffer + one bind group; `PickingManager` calls
  `instanced_renderer.update_picking_uniform(..)` once per pick. Both sub-renderers bind index 1 when `is_picking=true`.
- PickingManager owns one `Rgba32Uint` texture + one depth view; both renderers bind the same depth view
  (`instanced_renderer.rs:172` `depth_view()`).
- Draw order for pick == frame: static → animated. No reordering.
- Add a minimal animated pick test mirroring `static_sync.rs` (quad + skeleton + clip) asserting `Some(7)`.

## Tasks (ordered)
0. Run `cargo check --workspace --all-targets --quiet` from the repo root; capture full error list with file:line.
   Save output to `.kilo/plans/1797409780689-cargo-check-errors.md` (verbatim, no filtering). This is the
   authoritative error backlog for the plan.
1. In `instanced_renderer.rs`, above `render_static`/`render_animated`, document the unified bind-group map
   (0 uniforms, 1 picking shared, 2 material, 3 instance data, 4 instance id; animated bones remap to 5 when picking).
   Add a second comment: `InstancedRenderer` owns one picking uniform buffer + one bind group; both sub-renderers
   bind index 1 when `is_picking=true`.
2. In `static_.rs` and `animated.rs`, add debug asserts that `is_picking` toggles bind groups 1 and 4 exactly once
   per draw call; animated additionally asserts bones bind group is 5 when `is_picking` else 2.
3. In `picking.rs`, after the single encoder submit, add a comment referencing `tactical.rs:273-277` order
   (static → animated) and that the read buffer maps only after both draws complete.
4. Add `tests/animated_pick.rs`:
   - headless engine 64×64
   - register mesh/material/skeleton/animation
   - `RenderScene` with one skinned instance `instance_id=7`
   - `sync_render_scene` → `render_frame` → `pick(32,32)` → assert `Some(7)`
5. Run `cargo test --lib --quiet` and `cargo test --test static_sync --test animated_pick --quiet`.
6. Re-run `cargo check --workspace --all-targets --quiet`; confirm the error count is strictly lower than step 0.
   Any remaining errors must be enumerated in the plan with owner + fix or explicit “out of scope”.

## Validation
- `static_sync` must still pass (guards static path).
- New `animated_pick` must pass (guards animated path + bind-group parity).
- No changes to public `RenderEngine` trait surface.
- Manual check: in `picking.rs`, the single encoder must contain both `render_static(.., true)` and
  `render_animated(.., true)` with no extra passes; the 1px copy must occur after `queue.submit`.
- Confirm `InstancedRenderer` owns exactly one picking uniform buffer + one bind group; both sub-renderers
  bind index 1 when `is_picking=true`.
- Confirm `static_.rs` binds 2/3/4 and `animated.rs` binds 2/3/4/5 with bones at 5 when picking (else 2).
- `cargo check --workspace --all-targets --quiet` after fixes must show strictly fewer errors than the
  baseline captured in step 0; remaining errors are listed with owner or marked out of scope.

## Risks
- If animated instance-id buffer is not populated when `is_picking=true`, pick returns 0. Fix in
  `animated.rs` `update_from_scene` to always write `instance_ids` (currently does).
- If depth view differs between static/animated passes, the second draw overwrites depth; both must use
  `renderer.depth_view()` (already true).
- Bind-group remap in `animated.rs` must not change non-picking frame layout; guard with `#[cfg(debug_assertions)]`
  asserts only.
- Baseline `cargo check` may surface unrelated workspace errors; do not bundle them into this plan.
  Enumerate them in `.kilo/plans/1797409780689-cargo-check-errors.md` and mark each as “fix in this plan”
  (only if caused by the parity changes) or “out of scope” with owner.

## Out of scope
- Batching/instancing perf, frustum culling, shader material changes, UI integration.
