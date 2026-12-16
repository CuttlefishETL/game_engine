use glam::{Vec3, Mat4};
use crate::core::common::commons::Aabb;
use crate::core::resource::{GpuMesh};
//use crate::core::tactical::gl::instance_manager::InstanceManager;

#[derive(Debug, Clone)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize(),
        }
    }

    pub fn transform(&self, matrix: Mat4) -> Self {
        let inv = matrix.inverse();
        let origin = inv.transform_point3(self.origin);
        let direction = inv.transform_vector3(self.direction).normalize();
        Self { origin, direction }
    }

    pub fn intersects_aabb(&self, aabb: &Aabb) -> Option<f32> {
        let inv_dir = Vec3::new(1.0 / self.direction.x, 1.0 / self.direction.y, 1.0 / self.direction.z);
        let t1 = (aabb.min.x - self.origin.x) * inv_dir.x;
        let t2 = (aabb.max.x - self.origin.x) * inv_dir.x;
        let t3 = (aabb.min.y - self.origin.y) * inv_dir.y;
        let t4 = (aabb.max.y - self.origin.y) * inv_dir.y;
        let t5 = (aabb.min.z - self.origin.z) * inv_dir.z;
        let t6 = (aabb.max.z - self.origin.z) * inv_dir.z;

        let tmin = t1.min(t2).max(t3.min(t4)).max(t5.min(t6));
        let tmax = t1.max(t2).min(t3.max(t4)).min(t5.max(t6));

        if tmax < 0.0 || tmin > tmax {
            None
        } else {
            Some(if tmin < 0.0 { tmax } else { tmin })
        }
    }
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub instance_id: u32,
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

fn ray_triangle_intersection(
    ray: &Ray,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
) -> Option<(f32, Vec3)> {
    let epsilon = 1e-6;
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let h = ray.direction.cross(edge2);
    let a = edge1.dot(h);
    if a.abs() < epsilon {
        return None;
    }
    let f = 1.0 / a;
    let s = ray.origin - v0;
    let u = f * s.dot(h);
    if u < 0.0 || u > 1.0 {
        return None;
    }
    let q = s.cross(edge1);
    let v = f * ray.direction.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * edge2.dot(q);
    if t > epsilon {
        let normal = edge1.cross(edge2).normalize();
        Some((t, normal))
    } else {
        None
    }
}

fn ray_mesh_intersection(ray: &Ray, mesh: &GpuMesh) -> Option<(f32, Vec3, Vec3)> {
    if ray.intersects_aabb(&mesh.local_aabb).is_none() {
        return None;
    }

    let mut closest_t = f32::INFINITY;
    let mut closest_normal = Vec3::ZERO;
    let vertices = &mesh.cpu_vertices;
    let indices = &mesh.cpu_indices;

    for chunk in indices.chunks_exact(3) {
        let i0 = chunk[0] as usize;
        let i1 = chunk[1] as usize;
        let i2 = chunk[2] as usize;
        let v0 = Vec3::from(vertices[i0].position);
        let v1 = Vec3::from(vertices[i1].position);
        let v2 = Vec3::from(vertices[i2].position);

        if let Some((t, normal)) = ray_triangle_intersection(ray, v0, v1, v2) {
            if t < closest_t {
                closest_t = t;
                closest_normal = normal;
            }
        }
    }

    if closest_t.is_finite() {
        let point = ray.origin + ray.direction * closest_t;
        Some((closest_t, point, closest_normal))
    } else {
        None
    }
}

pub fn raycast_scene<F>(
    ray: &Ray,
    //instance_manager: &InstanceManager,
    should_skip: F,
) -> Option<Hit>
where
    F: Fn(u32) -> bool,
{
    let mut closest_hit: Option<Hit> = None;

    /*
    instance_manager.for_each_instance(resource_manager, |inst: InstanceInfo| {
        if should_skip(inst.instance_id) {
            return;
        }
        let mesh = match instance_manager.get_gpu_mesh(inst.mesh_handle) {
            Some(m) => m,
            None => return,
        };
        let local_ray = ray.transform(inst.world_matrix);
        if let Some((_local_t, local_point, local_normal)) = ray_mesh_intersection(&local_ray, mesh) {
            let world_point = inst.world_matrix.transform_point3(local_point);
            let world_normal = inst.world_matrix.transform_vector3(local_normal).normalize();
            let world_distance = (world_point - ray.origin).length();
            if closest_hit.as_ref().map_or(true, |h| world_distance < h.distance) {
                closest_hit = Some(Hit {
                    instance_id: inst.instance_id,
                    point: world_point,
                    normal: world_normal,
                    distance: world_distance,
                });
            }
        }
    });
 */
    closest_hit
}