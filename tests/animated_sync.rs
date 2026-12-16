#[test]
fn skinned_instance_uses_bone_matrices() {
    let mut engine = pollock::block_on(make_engine(64, 64));
    let (mesh, mat) = setup_basic_assets(&mut *engine);

    let skel = simple_skeleton();
    let anim = simple_animation();
    engine.register_skeleton(skel_handle, Arc::new(skel));
    engine.register_animation(anim_handle, Arc::new(anim));

    let scene = RenderScene {
        version: 1,
        instances: vec![RenderInstance {
            instance_id: 7,
            mesh_handle: mesh,
            transform: Mat4::IDENTITY,
            material: MaterialRef { handle: mat, override_: None },
            skinning: Some(SkinningRef {
                skeleton: skel_handle,
                clip: anim_handle,
                time: 0.5,
            }),
            color: [0.0, 0.0, 0.0, 1.0],
            visible: true,
        }],
    };
    engine.sync_render_scene(&scene).unwrap();
    engine.render_frame().unwrap();
}
