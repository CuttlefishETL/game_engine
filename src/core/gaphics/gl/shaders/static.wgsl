// Static shader — 96-byte InstanceData stride.
// Bind map: 0 uniforms · 1 picking · 2 instance data (b0) + instance id (b1).

struct InstanceData {
    model_matrix: mat4x4<f32>,
    bone_offset: u32,
    _pad1: u32,
    color: vec4<f32>,
}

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

@group(0) @binding(0) var<uniform> u_uniforms: Uniforms;
@group(1) @binding(0) var<uniform> u_picking: PickingUniforms;
@group(2) @binding(0) var<storage, read> s_instances: array<InstanceData>;
@group(2) @binding(1) var<storage, read> s_instance_ids: array<u32>;
@group(2) @binding(2) var base_tex: texture_2d<f32>;
@group(2) @binding(3) var smp: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coord: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coord: vec2<f32>,
}

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let inst = s_instances[instance_index];
    out.position = u_uniforms.view_proj * inst.model_matrix * vec4<f32>(in.position, 1.0);
    let m3 = mat3x3<f32>(
        inst.model_matrix[0].xyz,
        inst.model_matrix[1].xyz,
        inst.model_matrix[2].xyz,
    );
    out.normal = normalize(m3 * in.normal);
    out.color = inst.color;
    out.tex_coord = in.tex_coord;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, smp, in.tex_coord).rgb;
    let l = normalize(u_uniforms.light_direction);
    let diff = max(dot(normalize(in.normal), l), 0.0);
    let lit = in.color.rgb * texel * (0.25 + u_uniforms.light_color * diff * u_uniforms.light_intensity * 0.75);
    return vec4<f32>(lit, in.color.a);
}