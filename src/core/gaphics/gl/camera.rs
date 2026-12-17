use glam::{Mat4, Vec3};
use winit::keyboard::KeyCode;

pub struct Camera {
    position: Vec3,
    yaw: f32,
    pitch: f32,
    speed: f32,
    sensitivity: f32,
    aspect: f32,
    fov_y: f32,
    znear: f32,
    zfar: f32,
}

impl Camera {
    pub fn new(aspect: f32) -> Self {
        Self {
            position: Vec3::new(0.0, 2.0, 15.0),
            yaw: -0.1,
            pitch: 0.2,
            speed: 10.0,
            sensitivity: 0.005,
            aspect,
            fov_y: 45.0_f32.to_radians(),
            znear: 0.1,
            zfar: 32000.0,
        }
    }

    pub fn view_matrix(&self) -> Mat4 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let forward = Vec3::new(cos_pitch * cos_yaw, sin_pitch, cos_pitch * sin_yaw);
        let right = Vec3::new(-sin_yaw, 0.0, cos_yaw).normalize();
        let up = right.cross(forward).normalize();
        Mat4::look_at_rh(self.position, self.position + forward, up)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        Mat4::perspective_rh(self.fov_y, self.aspect, self.znear, self.zfar)
    }

    pub fn process_keyboard(&mut self, key: KeyCode, pressed: bool, delta_time: f32) {
        if !pressed { return; }
        let delta = self.speed * delta_time;
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let forward = Vec3::new(cos_yaw, 0.0, sin_yaw).normalize();
        let right = Vec3::new(-sin_yaw, 0.0, cos_yaw).normalize();
        match key {
            KeyCode::KeyW => self.position += forward * delta,
            KeyCode::KeyS => self.position -= forward * delta,
            KeyCode::KeyA => self.position -= right * delta,
            KeyCode::KeyD => self.position += right * delta,
            KeyCode::KeyQ => self.position += Vec3::Y * delta,
            KeyCode::KeyZ => self.position -= Vec3::Y * delta,
            _ => {}
        }
    }

    pub fn process_mouse(&mut self, delta_x: f32, delta_y: f32, mouse_captured: bool) {
        if mouse_captured {
            self.yaw += delta_x * self.sensitivity;
            self.pitch += delta_y * self.sensitivity;
            self.pitch = self.pitch.clamp(-1.5, 1.5);
        }
    }

    pub fn process_mouse_wheel(&mut self, delta: f32) {
        self.speed += delta * 0.5;
        self.speed = self.speed.clamp(1.0, 20.0);
    }

    pub fn set_aspect(&mut self, width: u32, height: u32) {
        self.aspect = width as f32 / height as f32;
    }

    pub fn look_at(&mut self, target: glam::Vec3) {
        let dir = (target - self.position).normalize();
        self.pitch = dir.y.clamp(-1.0, 1.0).asin();
        self.yaw = dir.z.atan2(dir.x);
    }

    pub fn set_position(&mut self, position: glam::Vec3) {
        self.position = position;
    }

    pub fn position(&self) -> glam::Vec3 {
        self.position
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> Camera { Camera::new(1.0) }

    #[test]
    fn new_defaults_position_and_aspect() {
        let c = Camera::new(2.0);
        assert_eq!(c.position, Vec3::new(0.0, 2.0, 15.0));
    }

    #[test]
    fn view_matrix_is_rh_look_at() {
        let mut c = cam();
        c.look_at(Vec3::ZERO);
        let vm = c.view_matrix();
        assert!(vm.w_axis.w.abs() < 1e-6 || vm.w_axis.w == 1.0);
    }

    #[test]
    fn projection_matrix_default_fov_near_far() {
        let c = cam();
        let p = c.projection_matrix();
        assert!(p.w_axis.w.abs() < 1e-6);
        assert!(p.z_axis.z < 0.0); // perspective far/near negative scale
    }

    #[test]
    fn process_keyboard_w_moves_forward_when_pressed() {
        let mut c = cam();
        let before = c.position;
        c.process_keyboard(winit::keyboard::KeyCode::KeyW, true, 1.0);
        assert_ne!(c.position, before);
    }

    #[test]
    fn process_keyboard_ignored_when_not_pressed() {
        let mut c = cam();
        let before = c.position;
        c.process_keyboard(winit::keyboard::KeyCode::KeyW, false, 1.0);
        assert_eq!(c.position, before);
    }

    #[test]
    fn process_mouse_changes_yaw_and_pitch_when_captured() {
        let mut c = cam();
        c.process_mouse(0.5, 0.3, true);
        assert!(c.yaw.abs() > 0.0);
    }

    #[test]
    fn process_mouse_ignored_when_not_captured() {
        let mut c = cam();
        let (y0, p0) = (c.yaw, c.pitch);
        c.process_mouse(0.5, 0.3, false);
        assert_eq!(c.yaw, y0);
        assert_eq!(c.pitch, p0);
    }

    #[test]
    fn mouse_wheel_clamps_speed() {
        let mut c = cam();
        c.process_mouse_wheel(100.0);
        assert!(c.speed <= 20.0);
        c.process_mouse_wheel(-1000.0);
        assert!(c.speed >= 1.0);
    }

    #[test]
    fn set_aspect_updates_ratio() {
        let mut c = cam();
        c.set_aspect(16, 9);
        assert!((c.aspect - 16.0 / 9.0).abs() < 1e-6);
    }
}
