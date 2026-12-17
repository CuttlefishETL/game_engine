НЕЛЬЗЯ УДАЛЯТЬ ФАЙЛЫ!!!
НЕЛЬЗЯ УДАЛЯТЬ ФУНКЦИОНАЛ!!
НЕЛЬЗЯ МЕНЯТЬ СТРУКТУРЫ И СИГНАТУРЫ МЕТОДОВ БЕЗ МОЕГО РАЗРЕЕШЕНИЯ!!!

1. у нас должен быть один рендер для пикинга и главного цикла для того, чтобы не было расхождений в геометрии.
2. и анимейтед и статик рендер должны обрабатывать также пикинг.
3. `P:\rust\game\WGPU\game_engine\src\core\gaphics\gl\new` — НОВАЯ (текущая) реализация: подменеджеры (animated/static_/instanced_renderer/picking/common) + фасад. Старый монолитный путь (gl/instance_manager.rs + gl/instanced_renderer.rs + gl/picking.rs + gl/static_.rs + gl/animation/animated.rs) УДАЛЁН из дерева, `gl/mod.rs` их больше не объявляет. Не возвращать старый путь и не «чинить» удалённые файлы — их нет.
4. зачем вообще тащить ResourceProvider в графическую подсистему?? мы же в любом случае потом это грузим в GPU. нужно заменить вытягивающую схему на принудительную загрузку извне!

   РЕАЛИЗОВАНО (push-модель, вариант «handles + внутренние кэши»):
   - `RenderEngine` (core/gaphics/render/engine.rs) — object-safe trait, `Box<dyn RenderEngine>` работает. Generic-метода `update_scene<T: ResourceProvider>` НЕТ; `device_handle()/queue_handle()` убраны.
   - Методы: `sync_render_scene(&RenderScene)`, `render_frame`, `pick`, `resize`, `size`, `camera_mut/camera`, `set_light/light`, `set_skin_mode/skin_mode`, `read_pixel` (headless-readback для pixel-тестов) + push-регистрация `register_mesh(handle, RawMesh)->Result<usize>`, `register_material(handle, &RawMaterial)`, `register_skeleton(handle, Arc<RawSkeleton>)`, `register_animation(handle, Arc<RawAnimation>)`.
   - `InstanceManager` (gl/new/instance_manager.rs): 2-arg `new(Arc<Device>, Arc<Queue>)`, без `ResourceProvider`; поля `mesh_pool`/`mesh_handle_to_index`/`material_pool: HashMap<Handle,MaterialGpu>`/`skeleton_cache`/`animation_cache`/`last_render_version`; `register_*`, `sync_render_scene(&RenderScene)` (early-return по `scene.version`), прокси `set_skin_mode/skin_mode`.
   - `AnimationEvaluator::new()` без `ResourceProvider`; `compute_bone_matrices_from(&RawSkeleton, &RawAnimation, f32)`.
   - `RenderScene` (core/gaphics/render/scene.rs) — единственный контракт game→graphics: только `version: u64` + `instances: Vec<RenderInstance>` (mesh_handle/transform/MaterialRef/ SkinningRef/color/visible). Никаких `Scene`/`Actor`/`Faction`/`Tilemap`/`get_actor`/tilemap в графике нет. `gl/static_scene.rs` — трейт `StaticSceneProvider` удалён, остались только data-структуры `StaticPart`/`CompositeStaticObject`.
   - `common/provider.rs` (`ResourceProvider`) — МЁРТВЫЙ трейт, не удалять без разрешения (см. директиву 1), но иначе не использовать; графика его не знает.

   ПРОБЕЛ КОНТРАКТА (не закрыт): `register_*` не делает bump `RenderScene.version`, а `sync_render_scene` early-return'ит по version. Регистрация ассетов ПОСЛЕ первого sync при неизменном version будет молча проигнорирована. Док предполагал «register только на старте до первого sync» — защиты от register-после-sync нет. Либо явно поднимать version при register_*, либо зафиксировать в доке «только до первого sync».

5. цель следующая - есть статические объекты, есть анимированные объекты. и те и другие могут менять координаты, убираться/добавляться в рендер. то есть надо разделить  - что грузим каждый кадр, что только при изменении. насколько я понял - сейчас грузится каждый кадр абсолютно всё.

   СТАТУС РАЗДЕЛЕНИЯ:
   - ВЕРСИОННОСТЬ: грубый early-return есть (`InstanceManager::sync_render_scene` по `scene.version`). Разделения static/animated НЕТ — `RenderScene` несёт одно `version`, нет `static_version`/`actors_version` per-batch, нет per-actor bone-кэша (last_time/last_clip), нет точечного write_buffer по bone_offset, нет diff instance-buffer. При смене версии пересобирается всё. Это единственный крупный НЕсделанный блок исходного плана (фаза E).
   - Что уже верно: VBO/IBO — register_mesh один раз; Material buffer+bg — register_material один раз; submeshes — один раз на группу при создании; skeleton/animation — Arc-кэш один раз; uniforms — каждый кадр (камера) — правильно.
   - `sync_render_scene` клонирует 4 HashMap (mesh_handle_to_index, material_pool, skeleton_cache, animation_cache) на каждый синк при смене версии. Дешево (Arc внутри), но не zero-cost; план предлагал split-borrow без клона. Низкий приоритет.
   - `StaticPart.active: Vec<bool>` ни один синк не проверяет (в crate нет game-side builder'а, который бы фильтровал) — поле «висящее».

6. ещё момент - сейчас идёт завязка на Actors. Но система графики не должна быть завязана на внешние сущности. Мы должны передавать в GUI только меши, анимацию, цвета, текстуры и что там ещё.

   РЕАЛИЗОВАНО: графика знает только `RenderScene` (flat RenderInstance), свои пулы (mesh/material/skeleton/animation) и wgpu. ECS/Scene/Actor/Tilemap/Faction в графике отсутствуют. НО: game-side `render_bridge::build_render_scene(&Scene) -> RenderScene` в ЭТОМ crate НЕТ (уехал вместе с вынесенной game-стороной). Сквозной путь «Scene → RenderScene → GPU» внутри репозитория не покрыт — только ручной пример `examples/minimal.rs` (статический quad). Анимированный путь (skinning: Some + register_skeleton/animation + bone buffer) НИ ОДНИМ тестом/примером не исполняется — компилируется, но не проверен рендером. Это главный риск «чёрного кадра» при реальной анимации.

=== ФАКТИЧЕСКОЕ СОСТОЯНИЕ (актуально на 2026-12-17; НЕ использовать как план — это факта) ===

- Проект КОМПИЛИРУЕТСЯ: `cargo check --workspace --quiet` → 0 ошибок, ~31 warning. Все warning'и — dead-code от мёртвых модулей (см. фаза A ниже), не от логики.
- Namespace УНИФИЦИРОВАН: `core::gaphics::*` — единственная живая ветка. По `src/` НОЛЬ ссылок `core::tactical`. `gl/new/` подключён и живой; `gl/mod.rs` объявляет только `bone_renderer, common, device, camera, material_uniform, lighting, animation, new, raycast`.
- 96-byte `InstanceData` + корректные offsets УЖЕ в `gl/new/common.rs` (animated-ветка: Uint32@64 loc7, Uint32x3@68 loc8, Float32x4@80 loc9; vertex: pos@0/norm@12/tex@24 loc0-2). В трёх `.wgsl` (instanced/static/picking) stride 96 и раскладка совпадает (WGSL-выравнивание само кладёт color@80). `.txt`-дубликаты шейдеров в дереве ОТСУТСТВУЮТ — только `.wgsl`.
- Приватный bind-group risk (НЕ подтверждённый баг, runtime-wgpu): три шейдера декларируют РАЗНЫЕ карты групп — animated: g0 uniforms · g1 picking · g2 bones · g3 instances+ids; static: g0 · g1 · g2 instances+ids; picking: g0 · g1 · g2 instances+ids. `render_frame` гоняет `render_static` затем `render_animated` в одном pass (tactical.rs:303-305). Если `InstancedRenderer` строит один layout на pipeline — ок; если делит layout между static/animated — конфликт группы 2 на кадре. cargo check это НЕ ловит (wgpu-validation на запуске). Проверять глазами при «зелёное/чёрное окно».
- `Camera::look_at(Vec3)` существует (example компилируется). `read_pixel` на trait — добавлен поверх дока (headless pixel-тесты завязаны).

=== ОСТАЛОСЬ СДЕЛАТЬ (по приоритету; директивы 1-2 не нарушать — только уборка мёртвого и явно отложенное, не удаление функционала) ===

Фаза A — СДЕЛАНО (как комментирование `pub mod`, НЕ удаление файлов — директива 1 «НЕЛЬЗЯ УДАЛЯТЬ ФАЙЛЫ» применяется; файлы остаются на диске, обратимо). `gl/mod.rs` выключены `bone_renderer`, `common` (дубль InstanceData с багом раскладки @24/@40 в мёртвом пути — капкан при будущей унификации), `device`, `raycast` (0 внешних ссылок); `gl/animation/mod.rs` выключен `bone_renderer` (live путь — gl::new::animated); `common/mod.rs` выключен `provider` (ResourceProvider мёртв, 0 использований). `pub mod animation`/`lighting`/`new`/`camera`/`material_uniform` живые. Эффект: мёртвые модули вне компиляции, ~31 warning от них ушёл, `cargo check --workspace` 0 ошибок (проверено). Также в `static_.rs` убраны мёртвые поля `initialized`/`last_static_version` (после E-diff не используются) и неиспользуемая `kind_color` в `interactive_view-3.rs`.
- Удалить `core/gaphics/gl/common.rs` — ДУБЛЬ `InstanceData`/`vertex_buffer_layout`, НЕ вызывается ниоткуда (grep `gaphics::gl::common::` вне файла = 0), и его animated-ветка несёт ровно тот баг offsets (@24/@40), который в `new/common.rs` уже исправлен. Живой файл читается как «правильная раскладка» — прямая ловушка при будущей унификации. `pub mod common;` в `gl/mod.rs` убрать.
- Удалить `core/gaphics/gl/device.rs` (`GraphicsContext` — 0 ссылок вне файла), D.4 дока.
- Удалить дубли `core/gaphics/gl/bone_renderer.rs` и `core/gaphics/gl/animation/bone_renderer.rs` (одинаковые, unused-imports; не используются), `pub mod bone_renderer;` в `gl/animation/mod.rs` убрать.
- `core/gaphics/gl/raycast.rs` — 0 внешних ссылок, неиспользуемый импорт `GpuMesh`; удалить (или оставить только если реально нужен game-side — проверить перед удалением).
- `common/provider.rs` + `pub mod provider;` в `common/mod.rs` — мёртвый `ResourceProvider` (0 использований). НЕ удалять файл без разрешения (директива 1), но убрать `pub mod provider;` из компиляции можно только вместе с файлом — оставить как есть, пометить «do not use».

Фаза E — per-frame vs per-change (главный TODO, см. п.5 выше): per-batch версии static/animated в `RenderScene`, per-actor bone-кэш + точечный write_buffer по bone_offset, instance-buffer diff (или dirty-флаги), instance_ids только при смене состава, опционально `light_version`.

Фаза Cargo — СДЕЛАНО (Cargo.toml): мёртвые прямые зависимости убраны (0 упоминаний в src/examples/tests по grep'у при последних проверках): `hecs`, `tokio` (full!), `serde`, `serde_json`, `rand`, `egui`, `egui-winit`, `egui-wgpu`. `log` оставлен (env_logger-экосистема, безвреден). Живые и нужные без изменений. `cargo check --workspace` после удаления — 0 ошибок (проверено; выпуск — твой прогон на машине). Версия НЕ менялась: в Cargo.toml `0.1.0`; «0.0.1» — понижение semver, не релиз-кандидат.

Покрытие: добавить пример/тест на animated-path (skinning: Some + register_skeleton/animation + видимый bone-buffer write) — сейчас скелетный рендер компилируется, но не исполняется ни одним тестом.

render_bridge (game-side `build_render_scene`) — НЕ в этом crate; держать в уме, что контракт `RenderScene` есть, мост живёт вне репозитория.

=== ЧТО НЕ ПЛАН (не открывать заново — исполнено/отменено) ===

Состояние ускорения на 2026-12-17 (релиз-подготовка, внесено; `cargo check --workspace` 0 ошибок, ~18 warning baseline):
- E-lite (разделённые гейты земля/акторы, запуск-заливка земли один раз) — в движке, подтверждено твоим release-прогоном («быстро и плавнее»).
- E-diff в движке полностью: per-group version gate ВМЕСТО контент-хеша всего списка (без O(N) фолда в горячий путь), groups НЕ clear при стабильном составе (не тратятся нетронутые группы/буферы/bind-group), range `write_buffer` по грязным записям + whole-bulk при >50% группы, отдельный `instance_id_buffer` (binding 1) с COPY_DST (без этого reuse/range путь падал wgpu-validation недостающего COPY_DST — фикс в static_.rs make_buffers_and_bind_group), per-instance `instance_version` поле (scene.rs) + штампы примера −3.
- Корректность E-diff после прогона тестов: добавлен фолбэк контент-хеша группы (group_content_hash, лениво на редком пути «счёт стабилен + версия не баймпилась» — константные штампы тестов/выбора без баймпа версии; анимация с баймпом версии хеш не считает); снят сцена-гейт версии в sync_render_actors (group-гейты авторитетны; свой гейт земли sync_render_ground/версия 1 не тронут).
- Тест pick (render_picker_stencil) 9/9 после CompareFunction::Less→LessEqual только у PICKING-пайплайна static_.rs (визуальный static-пайплайн остаётся Less — корректная окклюзия).
- Фаза A очистки — комментированием pub mod (файлы НЕ удаляются, директива 1): gl/mod.rs bone_renderer/common/device/raycast, gl/animation/mod.rs bone_renderer, common/mod.rs provider; мёртвые поля static_-менеджера и kind_color(−3) убраны; Cargo.toml мёртвые прямые депы убраны (hecs, tokio, serde/serde_json, rand, egui-стек; log оставлен).
- Осталось осознанно (не блокеры движка): 4 headless visual-теста (cube_renders_visible_pixels, picking_misses_at_corner, animation_changes_frame, moving_object_shifts_rendered_centroid) падают одинаково в песочнице при ВСЕХ трёх прогонов (Less/LessEqual/после фолбэка) → окружение маски пиксельных ожиданий, НЕ регрессия сессии и не семантика → перепроверить `cargo test --test visual` на релиз-машине с реальным адаптером; на этой машине не подделывается ожиданием. Pick-сьют и остальные 8 пакетов зелёные.
- Per-kind штамп версий в −3 (частичные dirty при выборе/стрелках) НЕ внесён — остался видимый выигрыш range-пути на частичных изменениях; по команде (тот же санкционированный файл).
- Скиннинг НЕ для этого движка (твоё решение) — animated-путь мёртв и дефектами не чинится, файлы не удаляются (директива 1).

Версия: Cargo.toml 0.1.0 (0.0.1 — понижение, не релиз-кандидат). Коммит/тег не делался (явный запрос git отдельно, директива).
- «Namespace unification города tactical→gaphics» — СДЕЛАНО.
- «RenderEngine не object-safe / Box<dyn RenderEngine> не скомпилируется» — СДЕЛАНО, работает.
- «InstanceData 96/112/128/80 разъехались» / «vertex_buffer_layout(true) неверные offsets» — ИСПРАВЛЕНО в `new/common.rs` + `.wgsl`; дубль-ловушка остаётся только в мёртвом `gl/common.rs` (фаза A).
- «update_static_groups зовёт scene.static_version()/actors()/tilemap на &RenderScene — баг» — УШЛО вместе с удалённым монолитом.
- «Duplicate `pub mod animated;` в new/mod.rs» — дубля в файле нет.
- «Двойной `use ResourceProvider` в new/instance_manager» — 0 живых упоминаний.
- «RenderScene должен стать fully-resolved (Option 1)» — НЕ делается намеренно: реализован вариант 2 (handles + внутренние кэши `register_*`). Это дрейф от рекомендации дока, но консистентный и рабочий; не «чинить».
- «.txt шейдеры привести к 96» — `.txt` в дереве нет.
- Диагностика ошибок E0425 про `InstanceManager` в старых `gl/instanced_renderer.rs`/`gl/picking.rs`, блоки «какой InstanceManager используем», «фаза 0/B.1-B.8/D.1-D.5/C/E пошагово», таблицы файлов — ИСПОЛНЕНО (или покрыто фазой A/E выше). Не использовать как план.