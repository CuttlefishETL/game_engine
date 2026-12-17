import sys, re
p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()

def rep(old, new):
    global src
    if old not in src:
        sys.exit("MISS: " + old[:60])
    src = src.replace(old, new, 1)

# 2: acquire (current file text may have comment variants just match minimal core)
acq_old = "        let (color_view, surface_frame) = match &self.target {\n            OutputTarget::Surface(surface) => {\n                let frame = surface.get_current_texture()?;\n                let view = frame.texture.create_view(&TextureViewDescriptor::default());\n                (view, Some(frame))\n            }\n            OutputTarget::Offscreen(texture) => {\n                let view = texture.create_view(&TextureViewDescriptor::default());\n                (view, None)\n            }\n        };"
acq_new = "        let surface_frame = match &self.target {\n            OutputTarget::Surface(surface) => {\n                let frame = surface.get_current_texture()?;\n                let _view = frame.texture.create_view(&TextureViewDescriptor::default());\n                Some(frame)\n            }\n            OutputTarget::Offscreen(_) => None,\n        };\n        let color_view = self.screen_tex.create_view(&TextureViewDescriptor::default());"
if acq_old in src: rep(acq_old, acq_new)

# 4 present -> blit + present  (current precise block)
post_old = "        // 4. Submit.\n        self.queue.submit(Some(encoder.finish()));\n\n        // 5. Present — surface only.\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }\n}"
post_new = "        // 3b. Blit screen_tex -> swapchain texture (surface path only).\n        if let Some(frame) = surface_frame {\n            encoder.copy_texture_to_texture(\n                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                self.config.width, self.config.height, 1,\n            );\n        }\n\n        // 4. Submit + present — surface only.\n        self.queue.submit(Some(encoder.finish()));\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }"
if post_old in src: rep(post_old, post_new)
else:
    # fallback: replace the two-line present core alone (impl close handled later)
    core = "        self.queue.submit(Some(encoder.finish()));\n\n        // 5. Present — surface only.\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }\n}"
    core_new = "        // blit screen_tex -> swapchain (surface only)\n        if let Some(frame) = surface_frame {\n            encoder.copy_texture_to_texture(\n                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                self.config.width, self.config.height, 1,\n            );\n        }\n        self.queue.submit(Some(encoder.finish()));\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }"
    rep(core, core_new)

# read_pixel: append inside trait impl before final close of `impl RenderEngine for TacticalRenderEngine`
# find last method register_animation (last `}` of that method) then the impl close brace.
tail_old = "    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {\n        self.instance_manager.register_animation(handle, animation);\n    }\n}\n"
read_pixel = (
"    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {\n        self.instance_manager.register_animation(handle, animation);\n    }\n\n"
"    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]> {\n"
"        if x >= self.config.width || y >= self.config.height { return None; }\n"
"        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {\n"
"            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {\n"
"                label: Some(\"Readback 1x1\"), size: 4,\n"
"                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,\n"
"                mapped_at_creation: false,\n"
"            });\n"
"            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(\"Readback\") });\n"
"            enc.copy_texture_to_buffer(\n"
"                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },\n"
"                wgpu::ImageCopyBuffer { buffer: &buf, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) } },\n"
"                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },\n"
"            );\n"
"            self.queue.submit(Some(enc.finish()));\n"
"            let slice = buf.slice(..);\n"
"            let (tx, rx) = std::sync::mpsc::channel::<bool>();\n"
"            slice.map_async(wgpu::MapMode::Read, move |res| { let _ = tx.send(res.is_ok()); });\n"
"            self.device.poll(wgpu::Maintain::Wait);\n"
"            if rx.recv_timeout(std::time::Duration::from_secs(5)).ok() != Some(true) { return None; }\n"
"            let mapped = buf.slice(..).get_mapped_range();\n"
"            let bytes: &[u8] = &mapped;\n"
"            let out = if bytes.len() >= 4 { Some([bytes[0], bytes[1], bytes[2], bytes[3]]) } else { None };\n"
"            drop(mapped); buf.unmap(); out\n"
"        }));\n"
"        match res { Ok(v) => v, Err(_) => { eprintln!(\"[TRACE_GPU] read_pixel panicked (map_async) -> None\"); None } }\n"
"    }\n}\n"
)
if tail_old in src: rep(tail_old, read_pixel)
else: sys.exit("TAIL NOT FOUND")

open(p, "w", encoding="utf-8").write(src)
# brace balance quick check
print("braces", src.count("{"), src.count("}"), "read_pixel", src.count("fn read_pixel"))