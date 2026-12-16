// Instanced (animated) shader — 96-byte InstanceData stride.
// Bind map сжат до max_bind_groups=4: 0 uniforms · 1 picking · 2 bones · 3 instance data+id.

struct InstanceData {
    model_matrix: mat4x4<f32>,
    bone_offset: u32,
    _pad1: vec3<u32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u_uniforms: Uniforms;
@group(1) @binding(0) var<uniform> u_picking: PickingUniforms;
@group(2) @binding(0) var<storage, read> s_bones: array<mat4x4<f32>>;
@group(3) @binding(0) var<storage, read> s_instances: array<InstanceData>;
@group(3) @binding(1) var<storage, read> s_instance_ids: array<u32>;

struct Uniforms { view_proj: mat4x4<f32>, light_direction: vec3<f32>, _pad1: u32, light_color: vec3<f32>, light_intensity: f32, }
struct PickingUniforms { instance_id: u32, alpha_threshold: f32, }

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coord: vec2<f32>,
}
struct VertexOutput { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32>, }

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let inst = s_instances[instance_index];
    out.position = u_uniforms.view_proj * inst.model_matrix * vec4<f32>(in.position, 1.0);
    out.color = inst.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> { return in.color; }