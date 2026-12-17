import re
p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()
start = src.index("    fn read_pixel(")
# find end of fn: the line "    }" right before the final impl close "}\n" at EOF
close = src.rindex("    }\n}\n")
body = src[start:close]
wrapped_body = body.replace("        buf.unmap();\n        out\n", "        buf.unmap();\n        out\n", 1)
newfn = "    fn read_pixel(&mut self, x: u32, y: u32) -> Option<[u8; 4]> {\n" \
    "        if x >= self.config.width || y >= self.config.height { return None; }\n" \
    "        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {\n" \
    + body + "\n" \
    "        }));\n" \
    "        match res {\n" \
    "            Ok(v) => v,\n" \
    "            Err(_) => { eprintln!(\"[TRACE_GPU] read_pixel panicked (map_async) -> None\"); None }\n" \
    "        }\n" \
    "    }\n" \
    "}"
src = src[:start] + newfn + src[close:]
open(p, "w", encoding="utf-8").write(src)
print("wrapped read_pixel; catch impl present:", "[TRACE_GPU] read_pixel panicked" in src)