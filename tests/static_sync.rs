#[test]
fn one_static_instance_renders_and_picks() {
    let mut engine = pollster::block_on(make_engine(64, 64));
    let (mesh, mat) = setup_basic_assets(&mut *engine);

    let scene = RenderScene {
        version: 1,
        instances: vec![RenderInstance {
            instance_id: 42,
            mesh_handle: mesh,
            transform: Mat4::IDENTITY,
            material: MaterialRef { handle: mat, override_: None },
            skinning: None,
            color: [0.0, 0.0, 0.0, 1.0],
            visible: true,
        }],
    };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();

    // Квадрат по центру экрана — pick в центр должен вернуть 42
    let hit = engine.pick(32, 32);
    assert_eq!(hit, Some(42));
}