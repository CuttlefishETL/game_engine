p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()

old_blit = "            encoder.copy_texture_to_texture(\n                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                self.config.width, self.config.height, 1,\n            );"
new_blit = "            encoder.copy_texture_to_texture(\n                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },\n            );"
if old_blit in src:
    src = src.replace(old_blit, new_blit, 1); print("blit-signature fixed")
else:
    # maybe already 3-arg or different style? find copy_texture_to_texture count
    print("blit-anchor-miss; occurrences:", src.count("copy_texture_to_texture"))

# append read_pixel before final impl close (last "\n}\n" is impl close at EOF)
rp = (
"\n    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]> {\n"
"        if x >= self.config.width || y >= self.config.height { return None; }\n"
"        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {\n"
"            let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(\"Readback 1x1\"), size: 4, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });\n"
"            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(\"Readback\") });\n"
"            enc.copy_texture_to_buffer(\n"
"                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },\n"
"                wgpu::ImageCopyBuffer { buffer: &buf, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) } },\n"
"                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });\n"
"            self.queue.submit(Some(enc.finish()));\n"
"            let slice = buf.slice(..);\n"
"            let (tx, rx) = std::sync::mpsc::channel::<bool>();\n"
"            slice.map_async(wgpu::MapMode::Read, move |res| { let _ = tx.send(res.is_ok()); });\n"
"            self.device.poll(wgpu::Maintain::Wait);\n"
"            if rx.recv_timeout(std::time::Duration::from_secs(5)).ok() != Some(true) { return None; }\n"
"            let mapped = buf.slice(..).get_mapped_range();\n"
"            let bytes: &[u8] = &mapped;\n"
"            let out = if bytes.len() >= 4 { Some([bytes[0], bytes[1], bytes[2], bytes[3]]) } else { None };\n"
"            drop(mapped);\n"
"            buf.unmap();\n"
"            out\n"
"        }));\n"
"        match res {\n"
"            Ok(v) => v,\n"
"            Err(_) => { eprintln!(\"[TRACE_GPU] read_pixel panicked (map_async) -> None\"); None }\n"
"        }\n"
"    }\n}\n")
tail_marker = "\n}\n"
import sys
i = src.rfind(tail_marker)
if i >= 0:
    src = src[:i] + rp
    print("read_pixel appended before impl close")
else:
    sys.exit("no-close")
open(p, "w", encoding="utf-8").write(src)
print("written")