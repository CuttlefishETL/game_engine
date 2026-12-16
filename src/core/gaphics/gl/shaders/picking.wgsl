// Picking shader (96-byte InstanceData stride; only model_matrix and instance id are read).

struct InstanceData {
    model_matrix: mat4x4<f32>,
    bone_offset: u32,
    _pad1: vec3<u32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u_uniforms: Uniforms;
@group(1) @binding(0) var<uniform> u_picking: PickingUniforms;
@group(2) @binding(0) var<storage, read> s_instances: array<InstanceData>;
@group(3) @binding(0) var<storage, read> s_instance_ids: array<u32>;

struct Uniforms {
    view_proj: mat4x4<f32>,
    light_direction: vec3<f32>,
    _pad1: u32,
    light_color: vec3<f32>,
    light_intensity: f32,
}

struct PickingUniforms {
    instance_id: u32,
    alpha_threshold: f32,
}

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) id: u32,
}

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let inst = s_instances[instance_index];
    out.position = u_uniforms.view_proj * inst.model_matrix * vec4<f32>(in.position, 1.0);
    out.id = instance_index < arrayLength(&s_instance_ids) as u32 ? s_instance_ids[instance_index] : 0u;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<u32> {
    return vec4<u32>(in.id, 0u, 0u, 0u);
}