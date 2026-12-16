# План изменений — пост-B.3 (5 ошибок, new/* чистый)

Состояние (после хода «поехали»: tactical 4 фикса + C.1 bind-map + D.2 re-export + P1 импорт-чистка, 2026-12-16T14:1x):
- `game_engine` **lib: 0 ошибок, 21 предупреждение** (было 30 — P1 убрал 9: animated/types/Vertex, static_ DeviceExt-дубль/BufferDescriptor/Vertex, instance_manager MaterialOverride, animation Handle/ResourceId/Arc/stm-синхронизация). Workspace: 25 error-строк — **все в tests/* и examples/minimal (пользовательские файлы, вне хода — «кроме тестов»)**:
  - E0422×4 (MaterialRef/RenderInstance/RenderScene/SkinningRef bare names): файлы тестов не имеют `use game_engine::...` (тесты писаны под prelude/glue, которого нет) — корень экспорт-поверхности D.2 уже готов (lib.rs:9 строка на месте; lib собирается, `game_engine::RenderEngine` и 5 имён на корне резолвятся из lib-стороны) — осталось добавить import-строки в сами тесты (твои файлы);
  - E0425 `make_engine`/`setup_basic_assets`/`simple_animation`/`simple_skeleton` + `anim_handle`/`skel_handle` — тестовый glue, функций нет нигде (твои файлы, фаза D.3/glue);
  - E0433 `common`/`pollock` + E0599 Arena::alloc (examples/minimal) — workspace-deps/crate-names примера (твой Cargo.toml/example);
  - E0433 `Arc`/`Mat4` в tests — те же отсутствующие import-строки тестов.
- new/* (instance_manager/animated/static_/common/picking/instanced_renderer + shaders + gl::animation re-export) — **0 ошибок**, bind-map C.1 применён (pipeline_layouts: static 5-слот [uniform,picking,material,instance,id]; animated 6-слот [uniform,picking,bone,material,instance,id] на обеих pipelines; set_bind_group вызовы уже совпадают с map'ом static {0,1,2,3,4}/animated {0,1,2,3,4,5}; wgsl-группы выровнены). C.1 компилируемо; **runtime-верификация (headless pick) осталась вне cargo** (гейт 4 плана) — единственный незакрытый пункт цели «один путь рендера».
- `cargo check --lib` = 0 — инвариант держался весь ход.

## Инвентаризация оставшихся ошибок (25 = всё тесты/примеры, вне хода)
- `game_engine` lib/lib test: **4 ошибки, 24 предупреждения**. Остальные крейты workspace собираются.
- `src/core/gaphics/gl/new/*` (instance_manager/animated/static_/common/picking/instanced_renderer + shaders + gl::animation::animation + common/mod.rs re-export) — **ошибок нет** (только предупреждения неиспользуемых импортов). Пакет B.3 применён и скомпилирован.
- Пользователь с прошлого хода переименовал `gl/picking.rs`→`picking.txt` и закомментировал `gl/mod.rs:5 //pub mod picking;` (строки 8/12 уже были `//`) → старая E0432 `gl/picking.rs:15` **ушла** (5→4).
- Прогресс с начала сессии: 39 → 4.

## Инвентаризация оставшихся ошибок (4 = всё пользовательские файлы)

| # | file:line | код | причина | фикс (конкретно) | класс по правилам |
|---|---|---|---|---|---|
| 1 | `src/core/gaphics/render/tactical.rs:74:19` | E0277 | `adapter = instance.request_adapter(...).await?` — `request_adapter` → `Option<Adapter>` внутри `async fn new(...) -> Result<Self>` | `.await.ok_or_else(|| anyhow::anyhow!("No suitable adapter"))?` (или `.expect` в тесте) | файл твоего фасада (фаза D). Правка → разрешение |
| 2 | `src/core/gaphics/render/tactical.rs:128:19` | E0277 | то же в `new_headless` | то же | то же |
| 3 | `src/core/gaphics/render/tactical.rs:207:72` | E0308 | `InstancedRenderer::new(device.as_ref(), config, &instance_manager)` — `&instance_manager` имеет тип `&Arc<InstanceManager>`, сигнатура ждёт `&InstanceManager` | `instance_manager.as_ref()` (deref Arc → &InstanceManager) | твой файл; разрешение |
| 4 | `src/core/gaphics/render/tactical.rs:215:13` | E0308 | кортеж возврата `(instance_manager, renderer, ...)` — `instance_manager` остался `Result<...>` (нет `?` на `InstanceManager::new(Arc,Arc)` — B.3 new возвращает `Result`) | добавить `?` к `InstanceManager::new(...)` в build_subsystems (превращает Result в InstanceManager для кортежа) | твой файл; разрешение |

Всё остальное из 39→5 — закрыто в одобренном пакете (namespace unify, re-export Vertex, shaders ×3, InstanceData::new/E0515, статический sync, Arc-цепочка, удаление ResourceProvider из new/*, InstanceData/GpuMesh-поля).

## Предупреждения (24) — не блокируют; почистить после 5→0
- `gl/bone_renderer.rs:2:5,3:5` + `gl/animation/bone_renderer.rs:2:5,3:5` — неиспользуемые `glam::Mat4`/`DeviceExt` (фазы A: дубликат bone_renderer — удаление файла твоё, правило 1);
- `gl/raycast.rs:130:9,123:5,125:5` — E0515/неиспользуемые (старый файл, delete-план B.4+A);
- `gl/new/static_.rs:10/16` — неиспользуемые импорты `GpuMesh`/`Vertex` в статик-пути (после B.3 тело не обращается к Vertex напрямую) — удалить 2 import-строки (аддитивно, одобрено «импорты» — можно без нового разрешения);
- `gl/new/animated.rs:2,14` — неиспользуемые импорты (glam/AnimationEvaluator?) — проверить: `AnimationEvaluator` используется полем; glam не используется (body через InstanceData::new) — удалить `use glam::Mat4;` если body не ссылается (в sync body `Mat4::from_cols_array_2d` ЕСТЬ — не удалять) — проверить grep `Mat4` в файле перед удалением;
- `gl/new/instanced_renderer.rs:3:53` — возможно неиспользуемый wgpu bind (не трогать до фазы C — он нужен pipeline-пути).

## Порядок работ (зависимости)
1. **P0 — 5→0 (только user-file правки, требуется разрешение правило 2):**
   1.a `gl/mod.rs:5` → `//pub mod picking;` (вариант-b без удаления файла; альтернатива — ты удаляешь `gl/picking.rs` сам, тогда строку можно не комментировать).
   1.b tactical.rs:74/128 — `.ok_or_else(...)`.
   1.c tactical.rs:207 — `.as_ref()`; tactical.rs:215 — `?` на `InstanceManager::new`.
   → gate: `cargo check --workspace --all-targets` = 0 ошибок (предупреждения не считаем), `cargo check --lib` зелёный.
2. **P1 — warnings (аддитивные import-чистки, правило 2: запросить, это изменения файлов):**
   - `new/static_.rs` убрать неиспользуемые `use ... types::GpuMesh` / `common::Vertex` (grep-Verify: тело не использует).
   - `new/animated.rs` glam: НЕ удалять (используется в sync body); проверить `GpuMesh` неиспользуемый.
   - старые gl/* warning — НЕ трогать (файлы твоего delete-набора, правило 1).
   → gate: warnings 24 → небольшой остаток (шум старого монолита уходит с твоим удалением файлов).
3. **P2 — твоя часть правила 1 (файлы, НЕ я):**
   - rename→фактически удалить: `gl/instance_manager.rs`(→.txt), `gl/instanced_renderer.rs`(→.txt), затем `gl/picking.rs`, `gl/static_.rs`, `gl/common.rs`, `gl/device.rs`, `gl/bone_renderer.rs`, `gl/animation/animated.rs`, `common/provider.rs` (план B.4/D.4/A фаз документа).
   - После каждого удаления: `pub mod …;` строки в `gl/mod.rs` (уже закомментированы instance_manager/instanced_renderer — держать в синхроне с файлами).
   - gate: grep `src/core/gaphics/gl/*.rs` — только живые модули + `gl/mod.rs` без мёртвых строк.
4. **P3 — фаза C (шейдеры/InstanceData, требуется разрешение на сигнатурно-зависимые шаги, правило 3):**
   - CONTENS wgsl уже создан с 96-байтной раскладкой (model_matrix@0, bone_offset@64, _pad1@68, color@80, stride 96) — согласовать с Rust `common::InstanceData` (уже совпадает) и `vertex_buffer_layout` offsets (0/16/32/48/64/68/80, stride 96) — совпадает; проверка линтером один раз.
   - `gl/new/instanced_renderer.rs` include_paths уже `../shaders/*.wgsl` (созданы 3 файла) — докрыто.
   - не сделано: запуск рендера на тестовой сцене (визуальная проверка фрейма) — вне cargo.
5. **P4 — фаза E (перфоманс, разрешение правило 3 на структуры/поля):**
   - `animated.rs`: per-actor bone cache (last_time/last_clip) + `queue.write_buffer` по bone_offset вместо полной перезаливки every-frame; instance buffer diff (instances != old_group.instances → write, иначе skip);
   - `static_.rs`: instance buffer diff по `self.groups` content-hash (Cheap: compare Vec len + first/last matrix hash) — опционально;
   - `instance_manager.rs`: `last_render_version` уже early-return по version; опц. разделить static_version/actors_version (RenderScene сейчас flat version) — отдельный шаг, требует изменения поля RenderScene (структура — правило 3).
6. **P5 — фаза A-мелочи (после p2 удалений, разрешение правило 3 если трогать сигнатуры; аддитивно без):**
   - `gl/raycast.rs` — если не используется: оставить (файл не удалять, правило 1) + импорт-чистка либо `#[cfg(feature = "raycast")]` guard (сигнатура обёртки — разрешение).
   - `.txt`-дубликаты шейдеров: НЕ удалять (правило 1 — ты сам; они не мешают компиляции).

## Правило-разметка (что требует твоего «разрешаю» перед правкой)
- [x] уже разрешено (этот ход — выполнено): namespace unify new/*; re-export Vertex/Aabb/GpuMesh в common/mod.rs; 3 шейдера .wgsl (новые файлы); InstanceData::new (аддитивный метод) + E0515 box-leak fix (тело ф-и, не сигнатура); B.3 пакет (сигнатуры/структуры new/*: 2-arg new, Arc-поля, sync_render_scene, register_*, MaterialGpu, удаление update_from_scene); откат дубля accessor (моя ошибка); правка пути GpuMesh-полей (6 полей).
- [ ] НОВОЕ разрешение нужно на: 1.a (gl/mod.rs строка:5, модуль-дерево), 1.b/1.c (tactical.rs 4 строки — файл твоего фасада), P2 (правило 1 — файлы удаляешь ты; я не трогаю), P3 (после-проверка без изменений кода — не требуется), P4 (поля структур/кэш — правило 3), P5 (cfg-guard — правило 3), любые правки старых gl/* (правило 1+3: не трогаю до твоего слова; у тебя delete-набор).

## Верификация (гейты, читать-only)
- `cargo check --workspace --all-targets --quiet` → 0 error-lines (цель после P0).
- `cargo check --lib --quiet` отдельно (тесты не мешают счёту).
- grep `src/core/gaphics/gl/new` в ошибках → пусто (держать весь ход).
- `static_sync` компилируется (уже нет ошибок файла) + задуманный `tests/animated_pick.rs` — в плане B.3 добавил бы; создавать только с разрешением (новый файл = изменение, правило 2).
- Из INSTRUCTIONS docгейты: `grep -r "core::tactical::gl" src/` — проверить после namespace (ожидаемо: пусто в new/*; старый picking.rs бьётся до P2).

## Что НЕ делаю этим ходом
- Ни одной правки .rs-файлов (запрет «код не генерируй»).
- Никаких удалений (правило 1 — твой домен).
- Тактical.rs/gl/* — вне правок до разрешения.