p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()

bad_start = src.find("    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]> {")
impl_open = bad_start  # inside trait impl already

# find the trailing broken region: from bad_start to next occurrence of "\n}\n}\n" or "\n}    }\n"
import re
# locate the end: find "\n}\n}\n" after bad_start
m = re.search(r"\n\}\n\}\n", src[bad_start:])
if not m:
    m = re.search(r"\n\}\s*\}\n", src[bad_start:])
end = bad_start + m.start() + 1
good = (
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
"            let (tx, rx) = std::sync::mpsc::channel();\n"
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
"    }\n"
"}\n"
)
src = src[:bad_start] + good + src[end + m.end():]
open(p, "w", encoding="utf-8").write(src)
i = src.find("fn read_pixel"); j = src.find("fn read_pixel", i + 1)
print("read_pixel count:", src.count("fn read_pixel"), "| body_len:", len(good))