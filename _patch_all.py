import sys
p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()
misses = []

def rep(old, new):
    global src
    if old not in src:
        misses.append(old[:44]); return False
    src = src.replace(old, new, 1); return True

rep("    instance_manager: InstanceManager,\n    renderer: InstancedRenderer,\n    picking: PickingManager,\n\n    camera: Camera,\n    light: DirectionalLightUniform,\n}",
    "    instance_manager: InstanceManager,\n    renderer: InstancedRenderer,\n    picking: PickingManager,\n\n    camera: Camera,\n    light: DirectionalLightUniform,\n    screen_tex: Texture,\n    traced_frame: std::sync::atomic::AtomicBool,\n}")

rep("        surface.configure(&device, &config);\n\n        let (instance_manager, renderer, picking, camera, light) =\n            Self::build_subsystems(&device, &queue, &config)?;\n\n        Ok(Self {\n            device,\n            queue,\n            target: OutputTarget::Surface(surface),\n            config,\n            instance_manager,\n            renderer,\n            picking,\n            camera,\n            light,\n        })\n    }",
"        surface.configure(&device, &config);\n        let screen_tex = Self::make_screen_tex(&device, config.width, config.height, config.format);\n\n        let (instance_manager, renderer, picking, camera, light) =\n            Self::build_subsystems(&device, &queue, &config)?;\n\n        Ok(Self {\n            device,\n            queue,\n            target: OutputTarget::Surface(surface),\n            config,\n            screen_tex,\n            traced_frame: std::sync::atomic::AtomicBool::new(false),\n            instance_manager,\n            renderer,\n            picking,\n            camera,\n            light,\n        })\n    }\n\n    fn make_screen_tex(device: &Device, width: u32, height: u32, format: TextureFormat) -> Texture {\n        device.create_texture(&TextureDescriptor {\n            label: Some(\"Screen Readback\"),\n            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },\n            mip_level_count: 1,\n            sample_count: 1,\n            dimension: TextureDimension::D2,\n            format,\n            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,\n            view_formats: &[],\n        })\n    }")

rep("        let color_texture = Self::create_offscreen_texture(&device, width, height, format);\n\n        let (instance_manager, renderer, picking, camera, light) =\n            Self::build_subsystems(&device, &queue, &config)?;\n\n        Ok(Self {\n            device,\n            queue,\n            target: OutputTarget::Offscreen(color_texture),\n            config,\n            instance_manager,\n            renderer,\n            picking,\n            camera,\n            light,\n        })\n    }",
"        let color_texture = Self::create_offscreen_texture(&device, width, height, format);\n        let screen_tex = Self::make_screen_tex(&device, width, height, format);\n\n        let (instance_manager, renderer, picking, camera, light) =\n            Self::build_subsystems(&device, &queue, &config)?;\n\n        Ok(Self {\n            device,\n            queue,\n            target: OutputTarget::Offscreen(color_texture),\n            config,\n            screen_tex,\n            traced_frame: std::sync::atomic::AtomicBool::new(false),\n            instance_manager,\n            renderer,\n            picking,\n            camera,\n            light,\n        })\n    }")

src = src.replace("            usage: TextureUsages::RENDER_ATTACHMENT,\n            format: surface.get_capabilities(&adapter).formats[0],",
                  "            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,\n            format: surface.get_capabilities(&adapter).formats[0],")
src = src.replace("            usage: TextureUsages::RENDER_ATTACHMENT,\n            format,\n            width,",
                  "            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,\n            format,\n            width,")

rep("        // 2. Acquire color view (and, for surfaces, the frame to present).\n        let (color_view, surface_frame) = match &self.target {\n            OutputTarget::Surface(surface) => {\n                let frame = surface.get_current_texture()?;\n                let view = frame.texture.create_view(&TextureViewDescriptor::default());\n                (view, Some(frame))\n            }\n            OutputTarget::Offscreen(texture) => {\n                let view = texture.create_view(&TextureViewDescriptor::default());\n                (view, None)\n            }\n        };",
"        // 2. Acquire surface frame (present only); drawing always goes to screen_tex view.\n        let surface_frame = match &self.target {\n            OutputTarget::Surface(surface) => {\n                let frame = surface.get_current_texture()?;\n                let _view = frame.texture.create_view(&TextureViewDescriptor::default());\n                Some(frame)\n            }\n            OutputTarget::Offscreen(_) => None,\n        };\n        let color_view = self.screen_tex.create_view(&TextureViewDescriptor::default());")

rep("        // 4. Submit.\n        self.queue.submit(Some(encoder.finish()));\n\n        // 5. Present — surface only.\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }",
"        // 3b. Blit screen_tex -> swapchain texture (surface path).\n        if let Some(frame) = surface_frame {\n            encoder.copy_texture_to_texture(\n                wgpu::ImageCopyTexture { texture: &self.screen_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                wgpu::ImageCopyTexture { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },\n                self.config.width, self.config.height, 1,\n            );\n        }\n        // 4. Submit + present — surface only.\n        self.queue.submit(Some(encoder.finish()));\n        if let Some(frame) = surface_frame {\n            frame.present();\n        }\n        Ok(())\n    }")

tail = "    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {\n        self.instance_manager.register_animation(handle, animation);\n    }\n}\n"
read_pixel = (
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
if tail in src:
    src = src.replace(tail, "    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {\n        self.instance_manager.register_animation(handle, animation);\n    }\n" + read_pixel, 1)
else:
    misses.append("TAIL-pair")

open(p, "w", encoding="utf-8").write(src)
print("misses:", misses)
print("counts screen_tex=%d blit=%d read_pixel=%d" % (src.count("screen_tex"), src.count("copy_texture_to_texture"), src.count("fn read_pixel")))