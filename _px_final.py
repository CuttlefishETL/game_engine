# fix blit 5->3 args on current COMMITTED+edited file (5-arg present from edit-tool insert)
# and append read_pixel impl before impl close, WITHOUT double close-brace.
p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
s = open(p, encoding="utf-8").read()

old5 = ("                encoder.copy_texture_to_texture(\n"
        "                    wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n"
        "                    wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n"
        "                    self.config.width, self.config.height, 1,\n"
        "                );")
new3 = ("                encoder.copy_texture_to_texture(\n"
        "                    wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n"
        "                    wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n"
        "                    wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },\n"
        "                );")
if old5 in s:
    s = s.replace(old5, new3, 1); print("blit-5to3 ok")
elif "copy_texture_to_texture(" in s:
    # generic: any 5-arg call (self.config.width, self.config.height, 1) -> Extent3d form
    import re
    pat = re.compile(r"copy_texture_to_texture\(\s*wgpu::ImageCopyTexture \{ texture: &self\.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All \},\s*wgpu::ImageCopyTexture \{ texture: &frame\.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All \},\s*self\.config\.width, self\.config\.height, 1,\s*\);")
    s2, n = pat.subn("copy_texture_to_texture(\n                    wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                    wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                    wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },\n                );", s, 1)
    s = s2; print("blit-regex subs:", n)
else:
    print("blit already 3-arg?", s.count("copy_texture_to_texture("))

method_imp = (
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
"            drop(mapped);\n            buf.unmap();\n"
"            out\n"
"        }));\n"
"        match res {\n            Ok(v) => v,\n            Err(_) => { eprintln!(\"[TRACE_GPU] read_pixel panicked (map_async) -> None\"); None }\n        }\n    }\n}\n")

# find impl block close: last occurrence of "\n}\n" that is impl close (file ends `... }\n}` likely). Approach:
# locate last method `fn register_animation` body end then replace following "\n    }\n" (method close) + "\n}\n"(impl close) with method+method-close+read_pixel text.
# simpler robust: replace the ENTIRE tail from last "fn register_animation(" to EOF with method block + impl close.
a = s.find("    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {")
if a >= 0:
    # cut everything from a to EOF, rebuild from method forward
    keep = s[:a]
    recon = ("    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {\n"
             "        self.instance_manager.register_animation(handle, animation);\n"
             "    }\n" + method_imp.lstrip("\n"))
    s = keep + recon
    open(p, "w", encoding="utf-8").write(s)
    print("read_pixel impl rebuilt at tail")
else:
    print("no register_animation anchor")
print("done braces:", s.count("{"), s.count("}"), "screen_tex:", s.count("screen_tex"))