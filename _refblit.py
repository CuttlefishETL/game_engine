p = r"P:\rust\game\WGPU\game_engine\src\core\gaphics\render\tactical.rs"
src = open(p, encoding="utf-8").read()
anchor = "        if let Some(frame) = surface_frame {\n            encoder.copy_texture_to_texture("
repl = "        if let Some(ref frame) = surface_frame {\n            encoder.copy_texture_to_texture("
n = src.count(anchor)
src = src.replace(anchor, repl, 1)
open(p, "w", encoding="utf-8").write(src)
print("first blit guard ref:", n)