p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()
method = (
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
"            drop(mapped); buf.unmap();\n"
"            out\n"
"        }));\n"
"        match res {\n"
"            Ok(v) => v,\n"
"            Err(_) => { eprintln!(\"[TRACE_GPU] read_pixel panicked (map_async) -> None\"); None }\n"
"        }\n"
"    }\n"
"}\n")

# module file ends with trait impl close `}` as FINAL char-block. Replace the LAST occurrence of "\n}\n}\n" (method close + impl close) OR final "\n}\n" with method + nothing extra.
tail_marker = "\n}\n}\n"
i = src.rfind(tail_marker)
if i >= 0:
    src = src[:i] + method + "\n"
else:
    # final single impl close: insert method before final }
    i = src.rfind("\n}\n")
    if i < 0: i = src.rfind("\n}")
    if i < 0: raise SystemExit("no close")
    src = src[:i] + method + "\n"

open(p, "w", encoding="utf-8").write(src)
print("inserted read_pixel; tail ok")