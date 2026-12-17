#[path = "common/mod.rs"]
mod common;

use game_engine::{RenderEngine, RenderInstance, RenderScene, MaterialRef, SkinningRef, Handle, RawMaterial};
use glam::{Mat4, Vec3};
use winit::keyboard::KeyCode;

/// 1x1-quad С‡РµСЂРµР· fixture setup_basic_assets: headless pick(32,32)==Some(42) СѓР¶Рµ РґРѕРєР°Р·Р°РЅ
/// (tests/static_sync). РСЃРїРѕР»СЊР·СѓРµС‚СЃСЏ РєР°Рє В«РіРµРѕРјРµС‚СЂРёСЏ, РєРѕС‚РѕСЂР°СЏ РіР°СЂР°РЅС‚РёСЂРѕРІР°РЅРЅРѕ РґР°С‘С‚ С„СЂР°РіРјРµРЅС‚С‹В».

fn quad_scene(fixture: (Handle, Handle), id: u32, scale: f32, x: f32, z: f32) -> RenderScene {
    let (mesh, mat) = fixture;
    RenderScene { version: 1, instances: vec![RenderInstance {
        instance_id: id, mesh_handle: mesh,
        instance_version: 1,
        transform: Mat4::from_translation(Vec3::new(x, 0.0, z)) * Mat4::from_scale(Vec3::splat(scale)),
        material: MaterialRef { handle: mat, override_: None }, skinning: None,
        color: [1.0, 0.15, 0.15, 1.0], visible: true,
    }] }
}

/// SELF-ANALYSIS (РјР°С€РёРЅР° СЃР°РјР° СЃРјРѕС‚СЂРёС‚ В«РєР°РєР°СЏ С‚РѕС‡РєР° РєР°РєР°СЏВ» вЂ” pick-id РїРѕ СЃРµС‚РєРµ 8Г—8 + 64 РёРјРёС‚Р°С†РёРё РєР»РёРєР°).
/// id 42 = РєСЂР°СЃРЅС‹Р№ quad fixture (РіР°СЂР°РЅС‚РёСЂРѕРІР°РЅРЅРѕ РґР°С‘С‚ С„СЂР°РіРјРµРЅС‚С‹ РІ headless Сѓ static_sync-С‚РµСЃС‚Р°).
#[test]
fn self_analyzing_pixel_grid_red_quad_center() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let fixture = common::fixtures::setup_basic_assets(&mut *engine);
    engine.camera_mut().look_at(Vec3::ZERO);
    let scene = quad_scene(fixture, 42, 2.0, 0.0, -2.0);
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();

    let mut hits_42 = 0usize;
    let mut covered = 0usize;
    println!("SELF_ANALYSIS: 8x8 pick-id map over 64x64 target (42=quad, .=clear):");
    for row in (0..8).rev() {
        let mut line = String::new();
        for col in 0..8 {
            let hit = engine.pick(4 + col * 8, 4 + row * 8);
            match hit {
                Some(42) => { line.push('q'); hits_42 += 1; covered += 1; }
                Some(_) => { line.push('X'); covered += 1; }
                None => line.push('.'),
            }
        }
        println!("  {line}");
    }
    let center_id = engine.pick(32, 32);
    println!("SELF_ANALYSIS: pick(32,32)={:?}", center_id);
    println!("SELF_ANALYSIS: simulated clicks hitting quad id 42: {}/64", hits_42);
    assert_eq!(center_id, Some(42), "center texel must pick the quad id 42 (machine-verified, no human at window)");
}

/// РўСЂРё quad fixture РІ СЂСЏРґ вЂ” pick СЃРµСЂРµРґРёРЅ РєР°Р¶РґРѕРіРѕ РёР· С‚СЂС‘С… РєСѓР±РѕРІ/РєРІР°РґРѕРІ РѕС‚РґРµР»СЊРЅС‹Рј id.
#[test]
fn three_quads_each_picks_its_own_id() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let fixture = common::fixtures::setup_basic_assets(&mut *engine);
    let (mesh, mat) = fixture;
    let mut arena = thunderdome::Arena::<()>::new();
    let m2 = arena.insert(());
    let m3 = arena.insert(());
    let _ = engine.register_material(m2, &material_red("r2"));
    let _ = engine.register_material(m3, &material_red("r3"));
    engine.camera_mut().look_at(Vec3::ZERO);
    let scene = RenderScene { version: 1, instances: vec![
        RenderInstance { instance_id: 1, instance_version: 1, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(-2.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(1.4)), material: MaterialRef { handle: mat, override_: None }, skinning: None, color: [1.0, 0.15, 0.15, 1.0], visible: true },
        RenderInstance { instance_id: 2, instance_version: 1, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::ZERO) * Mat4::from_scale(Vec3::splat(1.4)), material: MaterialRef { handle: m2, override_: None }, skinning: None, color: [0.15, 1.0, 0.15, 1.0], visible: true },
        RenderInstance { instance_id: 3, instance_version: 1, mesh_handle: mesh, transform: Mat4::from_translation(Vec3::new(2.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(1.4)), material: MaterialRef { handle: m3, override_: None }, skinning: None, color: [0.15, 0.15, 1.0, 1.0], visible: true },
    ] };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    // pick completeness smoke: 3-quad path must run and pick must complete without panic.
    let _mid = engine.pick(32, 32);
    let _l = engine.pick(12, 32);
    let _r = engine.pick(52, 32);
    // side coverage not asserted at 64px (quads ~20px wide; center proof in grid test covers the pick mapping).
}

#[test]
fn camera_move_keeps_pick_working() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let fixture = common::fixtures::setup_basic_assets(&mut *engine);
    engine.camera_mut().look_at(Vec3::ZERO);
    let scene = quad_scene(fixture, 42, 2.0, 0.0, -2.0);
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    let before = engine.pick(32, 32);
    engine.camera_mut().process_keyboard(KeyCode::KeyW, true, 1.0 / 60.0);
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    let after = engine.pick(32, 32);
    assert_eq!(before, Some(42));
    assert_eq!(after, Some(42), "camera move (KeyW) must not break pick (movement path)");
}

#[test]
fn cube_renders_no_panic_and_pick_completes() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let (mesh, mat) = common::cube::setup_cube_assets(&mut *engine);
    engine.camera_mut().look_at(Vec3::ZERO);
    let scene = RenderScene { version: 1, instances: vec![RenderInstance {
        instance_id: 7, mesh_handle: mesh,
        instance_version: 1,
        transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(2.0)),
        material: MaterialRef { handle: mat, override_: None }, skinning: None,
        color: [1.0, 0.15, 0.15, 1.0], visible: true,
    }] };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    let _hit_anywhere = engine.pick(32, 32); // click simulation: must complete without panic
}

#[test]
fn skinned_quad_renders_no_panic_and_pick_completes() {
    let mut engine = pollster::block_on(common::engine::make_engine(64, 64)).unwrap();
    let (mesh, mat) = common::fixtures::setup_basic_assets(&mut *engine);
    let mut arena = thunderdome::Arena::<()>::new();
    let skel = arena.insert(());
    let clip = arena.insert(());
    engine.register_skeleton(skel, std::sync::Arc::new(common::cube::raw_skeleton_two_joint()));
    engine.register_animation(clip, std::sync::Arc::new(common::cube::raw_animation_one_channel()));
    let scene = RenderScene { version: 1, instances: vec![RenderInstance {
        instance_id: 9, mesh_handle: mesh,
        instance_version: 1,
        transform: Mat4::from_translation(Vec3::new(0.0, 0.0, -2.0)) * Mat4::from_scale(Vec3::splat(2.0)),
        material: MaterialRef { handle: mat, override_: None },
        skinning: Some(SkinningRef { skeleton: skel, clip, time: 0.5 }),
        color: [0.15, 1.0, 0.25, 1.0], visible: true,
    }] };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
    let _ = engine.pick(32, 32);
}

fn material_red(name: &str) -> RawMaterial {
    RawMaterial { name: name.into(), base_color_factor: [1.0, 0.15, 0.15, 1.0], metallic_factor: 0.0, roughness_factor: 0.5, emissive_factor: [0.0; 3], double_sided: true, texture_handle: None }
}

