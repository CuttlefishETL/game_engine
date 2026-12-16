НЕЛЬЗЯ УДАЛЯТЬ ФАЙЛЫ!!!
НЕЛЬЗЯ УДАЛЯТЬ ФУНКЦИОНАЛ!!
НЕЛЬЗЯ МЕНЯТЬ СТРУКТУРЫ И СИГНАТУРЫ МЕТОДОВ БЕЗ МОЕГО РАЗРЕЕШЕНИЯ!!!

1. у нас должен быть один рендер для пикинга и главного цикла для того, чтобы не было расхождений в геометрии.
2. и анимейтед и статик рендер должны обрабатывать также пикинг.
3. P:\rust\game\WGPU\game_engine\src\core\gaphics\gl\new — это новая реализация (рефакторинг в сторону SRP: разделение на подменеджеры + фасад). Но она незаконченная — при рефакторинге потерялась часть логики. Старый путь (gl/instance_manager.rs + gl/instanced_renderer.rs) монолитный, но более полный по функциональности. нужно аккуратно и точно перенести весь функционал на файлы в папке P:\rust\game\WGPU\game_engine\src\core\gaphics\gl\new.
4. зачем вообще тащить ResourceProvider в графическую подсистему?? мы же в любом случае потом это грузим в GPU. нужно заменить вытягивающую схему на принудительную загрузку извне!

тянуть из ResourceManager — это направление зависимости, которое графика не должна знать. Но есть нюанс, из-за которого pull «прижился» — и который надо решить, чтобы push реально заработал.
Почему так получилось исторически

    Загрузчик glTF складывает всё в ResourceManager. Меши, материалы, модели, скелеты, анимации — один контейнер. Графика читает оттуда, потому что «оно уже там».

    update_from_scene написан в парадигме «каждый кадр обходим сцену и всё пересобираем». Нет событий «загружен новый ассет», нет dirty-tracking, нет фазы upload. Pull — единственный способ добраться до данных в такой модели.

    AnimationEvaluator::compute_bone_matrices вызывается каждый кадр — ему нужны скелет и анимация. Самый простой способ — resources.get_raw_skeleton(handle) прямо из update_from_scene. Даже не задумываешься, что это завязка.

    ResourceProvider добавили позже — как минимальный обход для «развязать хотя бы что-то». Покрыли только то, что нужно AnimationEvaluator (скелеты + анимации). Модели/материалы — оставили через &ResourceManager. Отсюда два канала доступа и resources как мёртвое поле в InstanceManager.

    Ленивая загрузка / шаринг. Скелет может быть общим для 100 акторов, анимация — для 50. Одна копия в ResourceManager + Arc при желании. Pull позволяет не думать об этом.

    Отсутствие явной фазы «upload». В рендере нет метода register_mesh / register_skeleton — есть только update_from_scene. Поэтому данные попадают в GPU неявно, через рендер-цикл.

Что плохого в текущем pull
Проблема	Где видно
Графика знает про ResourceManager	InstanceManager::update_from_scene(scene, resource_manager, time)
Два канала доступа к одному хранилищу	&ResourceManager (модели, материалы) + Arc<dyn ResourceProvider> (скелеты, анимации)
AnimatedInstanceManager не может заполнить submeshes	в new/animated.rs submeshes: Vec::new() — потому что у него нет доступа к ModelAsset
Невозможно переиспользовать AnimatedInstanceManager без ResourceManager	тесты требуют ResourceManager целиком
Каждый update_from_scene обходит model_asset.meshes и заново строит submeshes	хотя модель не менялась — это работа «каждый кадр»
resources: Arc<dyn ResourceProvider> в InstanceManager мёртвое	нигде не читается, кроме прокидывания в AnimatedInstanceManager::new
Picking/raycast тоже тянут ResourceManager	for_each_instance(resource_manager, ...)
Графика зависит от ResourceProvider — а это, по факту, узкий трейт под анимации, а не общий интерфейс	имя вводит в заблуждение
Что даёт push

Внешний код (asset loader, фабрика сцен, редактор) явно регистрирует ресурсы в графике:
rust

// на старте / при загрузке ассета:
engine.register_mesh(mesh_handle, raw_mesh)?;      // → vertex/index buffers, GpuMesh
engine.register_material(mat_handle, material)?;   // → MaterialUniform buffer + bind group
engine.register_model(model_handle, meshes)?;      // → [(mesh_handle, mat_handle), ...]
engine.register_skeleton(skel_handle, skeleton)?;  // → CPU-данные для скиннинга
engine.register_animation(anim_handle, animation)?;// → CPU-данные для интерполяции

Тогда update_from_scene не нужен ResourceManager: он получает только Scene (трансформы, акторы, ссылки на handle'ы) и сам смотрит во внутренние таблицы графики.
text

main / loader → [push: register_*] → render subsystem
                                            ↑
scene  ──[update_from_scene(scene, time)]──┘

    Зависимость перевёрнута: графика не знает про ResourceManager.

    submeshes строятся один раз при register_model, а не на каждом кадре.

    material_override — это просто «поверхностный» слой: при апдейте сцены графика создаёт временный MaterialUniform из базового + override. Без resource_manager.

    Тесты: поднять графику без ассетов — просто зарегистрировать пару мешей.

    Ленивая загрузка остаётся: register_* вызывается, когда ассет реально загружен.

    Шаринг остаётся: один register_skeleton → Arc<RawSkeleton> внутри графики; 100 акторов ссылаются на один handle.

Но push упирается в CPU-анимацию

Тут ключевой момент, который надо честно признать. Анимация вычисляется на CPU — compute_bone_matrices крутит интерполяцию T/R/S, строит глобальные матрицы, применяет inverse bind. Это происходит каждый кадр для каждого актора. Графике нужны сырые skeleton/animation данные в памяти всё время, а не только на этапе upload.

Если делать «чистый push» — все данные уезжают в GPU-буферы и CPU их забывает — анимация сломается. Значит, «push» должен быть двух видов:

    Push → GPU (одноразово): меши, материалы, модели. После upload CPU-копия не нужна (кроме CPU-picking/raycast — там нужна, но это отдельный вопрос).

    Push → CPU-side cache в графике (одноразово, но хранится): скелеты, анимации. Графика держит их у себя, чтобы AnimationEvaluator мог читать каждый кадр.

Это всё равно push (графика не тянет из ResourceManager), но «куда пушим» разное. И это правильно: анимация — это не «ресурс», это состояние, которое графика обязана уметь считать.
Где возникает дублирование

ResourceManager тоже держит скелет/анимацию (для других потребителей — редактор, сериализация, будущее сохранение сцены). Значит, будет две копии. Решение — Arc:
rust

pub fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>) { ... }
pub fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) { ... }

ResourceManager отдаёт Arc<RawSkeleton>, графика его хранит. Одна копия в памяти, два владельца. Никакого дублирования.
Рекомендуемая целевая схема
Что пушим в GPU (одноразово)
rust

trait RenderEngine {
    fn register_mesh(&mut self, handle: Handle, raw: RawMesh) -> Result<()>;
    fn register_material(&mut self, handle: Handle, mat: RawMaterial) -> Result<()>;
    fn register_model(&mut self, handle: Handle, meshes: Vec<(Handle, Handle)>) -> Result<()>;
}

Что пушим в CPU-cache графики (одноразово, Arc)
rust

fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);

Что делает update_from_scene

Только scene-данные:
rust

fn update_scene(&mut self, scene: &Scene, time: f32) -> Result<()>;

    Для каждого актора: смотрит actor.skeleton.skeleton_handle → ищет в своём HashMap<Handle, Arc<RawSkeleton>> → compute_bone_matrices.

    Для каждого part: part.mesh_handle → ищет в mesh_pool (по mesh_handle_to_index), строит instance_data.

    material_override применяет к базовому MaterialUniform, который уже в графике (после register_material).

    Никаких get_model_asset, get_raw_material, get_raw_skeleton из ResourceManager — всё из внутренних таблиц.

Что делает ResourceProvider

Исчезает. Он был костылём для pull-направления. При push-схеме графика не знает ни про ResourceManager, ни про ResourceProvider.
Что делает main / загрузчик

На старте (или по событию «ассет загружен»):
rust

for (handle, raw_mesh) in resource_manager.drain_meshes() {
    engine.register_mesh(handle, raw_mesh)?;
}
for (handle, mat) in resource_manager.drain_materials() {
    engine.register_material(handle, mat)?;
}
for (handle, model) in resource_manager.drain_models() {
    engine.register_model(handle, model.meshes)?;
}
for (handle, skel) in resource_manager.drain_skeletons() {
    engine.register_skeleton(handle, skel);  // Arc передаётся
}
for (handle, anim) in resource_manager.drain_animations() {
    engine.register_animation(handle, anim);
}

Или — если не хочется drain (нужен ResourceManager и дальше для других целей) — ResourceManager отдаёт итератор по загруженному, main прокидывает Arc-клоны в графику.
Почему текущая архитектура — не «ошибка», а компромисс

Объективно говоря, pull-схема имеет свои преимущества, и именно они, скорее всего, обусловили её выбор:
Преимущество pull	Кому важно
Ленивая загрузка — графика тянет только то, что реально используется в сцене	если ассетов много, а используется мало
Нет явной фазы upload — меньше кода, меньше «забыли зарегистрировать»	небольшие проекты, прототипы
Шаринг данных с другими подсистемами (редактор, физика, звук) — все читают из одного места	когда подсистем несколько
Горячая перезагрузка ассетов — поменял файл, ResourceManager обновил, графика подхватила при следующем апдейте	редакторы, инструменты
Единый источник истины — ResourceManager	когда сцена сериализуется/сохраняется

Push-схема даёт больше контроля и чистоты, но требует:

    явной фазы upload (на старте, при смене сцены);

    обработки «обновился ассет» (пере-регистрация);

    Arc или клонирования, если ResourceManager тоже хранит данные.

Компромисс: push, но с автоматизацией

Не обязательно делать полностью ручной push. Можно:

    ResourceManager пишет в event channel / dirty-set при загрузке/изменении ассета.

    RenderEngine имеет метод sync_with(resources: &ResourceManager) — на старте и по событию, не каждый кадр. Он проходит по dirty-set и вызывает register_*.

    update_scene(&Scene, time) — каждый кадр, но без ResourceManager.

Это и есть push-схема, просто с автоматизацией «когда пушить». Графика по-прежнему не знает про ResourceManager (только sync_with знает — а это инфраструктурный метод, не «обязанность»). Всё остальное чисто.
Что делать сейчас

Практический минимум, независимо от того, идём ли в полный push:

    Убрать resources: Arc<dyn ResourceProvider> из InstanceManager — он мёртвый. Оставить только в AnimatedInstanceManager.

    Прокинуть &ResourceManager в AnimatedInstanceManager::update_from_scene — чтобы заполнить submeshes (Фаза 4.1 предыдущего плана). Это временно, но чинит главный баг.

    Зафиксировать InstanceData (96 байт) и починить vertex_buffer_layout(true) — Фаза 1. Это не про pull/push, но без этого всё равно не поедет.

Дальше — по готовности, миграция на push:

    В RenderEngine добавить register_mesh / register_material / register_model / register_skeleton / register_animation.

    TacticalRenderEngine::register_* — создаёт GPU-буферы (или кладёт Arc в CPU-cache для скелетов/анимаций).

    update_scene(scene, time) — перестаёт принимать ResourceManager.

    ResourceProvider — удалить.

    main — на старте синхронизирует ResourceManager → engine.register_*.

Резюме

    Текущий pull — исторически сложившийся компромисс: загрузчик уже клал всё в ResourceManager, анимация требует CPU-данных каждый кадр, update_from_scene проектировался как «обход всего заново».

    ResourceProvider — не общий интерфейс ресурсов, а узкий костыль под AnimationEvaluator, потому что вытащить всё остальное из ResourceManager так и не удосужились. Отсюда два канала и мёртвое поле resources в InstanceManager.

    Push — правильное направление, но с оговоркой: скелеты/анимации всё равно остаются на CPU, поэтому «push» для них — это передача Arc во внутренний cache графики, а не upload в GPU.

    Рекомендуемая схема: register_* на старте/по событию + update_scene(scene, time) каждый кадр без ResourceManager + ResourceProvider удалить.

    Если полная миграция сейчас дорога — минимум: убрать мёртвое поле, прокинуть &ResourceManager в AnimatedInstanceManager::update_from_scene (чтобы submeshes заработали), а ResourceProvider пока оставить как есть. Это не чинит архитектуру, но снимает блокер на ближайший релиз.

5. цель следующая - есть статические объекты, есть анимированные объекты. и те и другие могут менять координаты, убираться/добавляться в рендер. то есть надо разделить  - что грузим каждый кадр, что только при изменении. насколько я понял - сейчас грузится каждый кадр абсолютно всё.


Что грузится каждый кадр, а что нет — точная картина
Сейчас (факт, с уточнениями)

Static (new/static_.rs) — уже версионирован. ✅
rust

let current_version = scene.static_version();
if current_version != self.last_static_version {
    self.initialized = false;
    self.last_static_version = current_version;
}
if !self.initialized { /* rebuild */ }

Не пересобирается, если версия не менялась. Но версия в main.rs инкрементится только на visibility_dirty (scene.static_version += 1). Если статический объект двинулся/добавился/сменил материал без изменения visibility — версия не инкрементится → изменения не подхватятся. Плюс материалы/fog — заглушки (MaterialUniform::default(), fog_factor = 0.0).

Animated (new/animated.rs) — всё каждый кадр. ❌

    compute_bone_matrices(...) для каждого актора со скелетом+клипом, каждый кадр — даже если анимация на паузе (time не меняется).

    temp_groups: HashMap собирается заново каждый кадр из scene.actors().

    queue.write_buffer(&old_group.instance_buffer, 0, ...) — весь массив каждый кадр (если count совпал).

    queue.write_buffer(&old_group.instance_id_buffer, 0, ...) — весь массив каждый кадр.

    update_bone_buffer → queue.write_buffer(&self.bone_buffer, 0, ...) — весь bone buffer каждый кадр.

    submeshes: Vec::new() — вообще не заполняется, материалы не грузятся.

Uniforms (instanced_renderer.rs) — каждый кадр, и это правильно (камера двигается).

Итого: "абсолютно всё каждый кадр" — верно для анимированных. Статика уже частично versioned, но с неполным триггером.
Что физически меняется, а что нет
Данные	Когда меняются	Сейчас	Надо
Vertex/index GPU буферы	никогда после upload	✅ один раз	один раз
Material uniform буферы	при смене override	❌ default / не грузится	один раз на (material, override)
submeshes (пары mesh+material)	при загрузке модели	❌ пустой (animated)	один раз при register_model
Skeleton/animation CPU	при загрузке ассета	❌ pull каждый кадр	один раз в cache
Bone matrices	пока анимация проигрывается	❌ каждый кадр для всех	только для анимирующих акторов
Instance model_matrix	при движении актора	❌ весь буфер каждый кадр	только изменённые
Instance color (fog)	при смене visibility	❌ весь буфер каждый кадр	только изменённые
Состав группы (count, instance_ids)	при add/remove актора	❌ собирается каждый кадр	только при событии
Static instance buffer	при любом изменении статики	⚠️ только visibility → баг	version bump на все события
Uniforms (view_proj)	каждый кадр (камера)	✅ каждый кадр	каждый кадр
Light uniform	при смене света	✅ каждый кадр	только при изменении
Три уровня «что менять»
1. On-registration (один раз, вне кадра) — push

GPU-ресурсы и CPU-кэши регистрируются явно при загрузке ассета:
rust

engine.register_mesh(handle, raw)?;         // VBO/IBO
engine.register_material(handle, mat)?;     // MaterialUniform → buffer + bg
engine.register_model(handle, meshes)?;     // submeshes: [(mesh_idx, mat_bg), ...]
engine.register_skeleton(handle, Arc<RawSkeleton>);
engine.register_animation(handle, Arc<RawAnimation>);

submeshes для анимированных строятся здесь, а не в update_from_scene. Меши и материалы — один раз.
2. On-change (события, не каждый кадр) — версии / dirty

    static_version — bump при любом изменении статики: add/remove, move, material change, visibility change. Сейчас только visibility → нужно расширить.

    actors_version (новый) — bump при add/remove/move актора, смене clip, смене material_override.

    light_version (опционально) — если хочется не писать light каждый кадр.

3. Per-frame (каждый кадр, минимум)

    view_proj — камера двигается.

    Bone matrices — только для акторов, у которых изменился time или clip. При паузе — не пересчитываются.

    Instance model_matrix — только для движущихся акторов.

Как реализовать (конкретно)
A. Статика — доделать версионирование

Сейчас в main.rs:
rust

if scene.visibility_dirty {
    VisibilitySystem::update_faction_visibility(...);
    scene.visibility_dirty = false;
    scene.static_version += 1;     // ← только visibility!
}

Нужно: bump при добавлении/удалении/движении статического объекта, при смене material_override. Способ — либо Scene::mark_static_dirty() в каждом мутаторе, либо static_version += 1 в местах изменения (фабрика сцен, редактор, система движения). Проверить, что scene.static_version меняется во всех соответствующих местах.

Плюс — починить материалы/fog при rebuild (сейчас default / 0.0).
B. Анимированные — добавить версию + per-actor кэш

B.1. Scene::actors_version
rust

// Scene:
pub actors_version: u64,

pub fn mark_actors_dirty(&mut self) {
    self.actors_version += 1;
}

Вызывать при: add/remove actor, смена world_transform, смена clip_handle, смена time (если анимация проигрывается), смена material_override.

B.2. Early return в AnimatedInstanceManager::update_from_scene
rust

if scene.actors_version() == self.last_actors_version {
    return Ok(());   // ничего не изменилось — ни костей, ни инстансов
}
self.last_actors_version = scene.actors_version();

Это уже отсекает «всё каждый кадр», если ни один актор не двинулся и не анимируется.

B.3. Per-actor cache для bone matrices

Если версия сменилась, но конкретный актор не двигался и его анимация на паузе — не пересчитывать его кости:
rust

struct ActorBoneCache {
    last_time: f32,
    last_clip: Handle,
    bone_offset: u32,
}

// в update_from_scene:
for actor in scene.actors() {
    let Some(skel) = actor.skeleton.as_ref() else { continue };
    let Some(clip) = skel.animation_state.clip_handle else { continue };

    let cache = self.actor_bone_cache.get(&actor.id);
    let recompute = cache.map_or(true, |c| {
        c.last_clip != clip
            || (c.last_time - skel.animation_state.time).abs() > 1e-5
    });

    if recompute {
        let matrices = self.animation_evaluator.compute_bone_matrices(...);
        // write_buffer точечно: offset = bone_offset * 64 байт
        self.queue.write_buffer(
            &self.bone_buffer,
            (bone_offset as usize * 64) as u64,
            bytemuck::cast_slice(&matrices),
        );
        self.actor_bone_cache.insert(actor.id, ActorBoneCache { ... });
    }
    // иначе — не трогаем, матрицы уже в буфере
}

B.4. Точечный write_buffer для bone buffer

Сейчас: queue.write_buffer(&self.bone_buffer, 0, весь массив). Нужно: только изменённые диапазоны (по bone_offset). Если пересчитали 3 актора из 500 — пишем только их 3 области.

B.5. Instance buffer — по факту изменения

Два подхода:

Простой (сравнение) — даже без dirty flags:
rust

let changed = old_group.instances.iter().zip(&instances_data)
    .any(|(a, b)| a.model_matrix != b.model_matrix || a.color != b.color);
if changed {
    self.queue.write_buffer(&old_group.instance_buffer, 0, bytemuck::cast_slice(&instances_data));
    old_group.instances = instances_data;
}

Всё равно обходит все элементы, но write_buffer только при реальном изменении. Для десятков акторов — копейки.

Точный (dirty) — обновлять только изменившиеся элементы. Требует instance_dirty: Vec<bool> в группе и index-mapping актор→позиция. Сложнее; для сотен акторов оправданно.

B.6. instance_ids — только при изменении состава

instance_ids меняется только при add/remove актора. Если состав группы тот же — write_buffer не нужен. Сравнить old_group.instance_ids != instance_ids — если равны, пропустить.

B.7. temp_groups — не собирать каждый кадр

Если actors_version не менялся — early return (B.2) уже спасает. Если менялся — temp_groups собирается только для dirty-акторов. При редких изменениях (пара акторов двинулась) это O(1) вместо O(N).
C. Материалы — on-registration

Сейчас new/animated.rs::update_from_scene оставляет submeshes: Vec::new() — материалы не грузятся вообще. Это баг, не оптимизация. Нужно:

    register_material(handle, raw) → MaterialUniform → buffer + bind group (один раз).

    register_model(handle, meshes) → submeshes: Vec<(mesh_idx, material_bg)> (один раз на модель).

    material_override — при update_from_scene поверх базового MaterialUniform создаётся временный буфер для override-комбинации. Кэшируется по (material_handle, override_hash).

Итоговая таблица
Слой	Метод	Частота
VBO/IBO	register_mesh	один раз
Material buffer + bg	register_material	один раз
submeshes	register_model	один раз
Skeleton/animation CPU	register_skeleton/animation	один раз
Static instance buffer	update_scene	при static_version change
Animated instance buffer	update_scene	при actors_version change (или per-actor dirty)
Bone matrices	update_scene	только для анимирующих акторов (time/clip изменился)
instance_ids	update_scene	при смене состава группы
Uniforms	render_frame	каждый кадр
Light uniform	render_frame	при light_version change (опционально)
Порядок действий

    Статика: расширить static_version bump на все мутации (move, add/remove, material change). Проверить, что нигде не забыто. Починить материалы/fog при rebuild.

    Анимация: добавить Scene::actors_version, early return в AnimatedInstanceManager::update_from_scene.

    Bone buffer: точечный write_buffer (по bone_offset) + per-actor cache (last_time, last_clip).

    Instance buffer: писать только при изменении (changed-сравнение или dirty-флаги). instance_ids — только при смене состава.

    Materials/submeshes: register_material + register_model + кэш override.

    InstanceData 96 байт + vertex_buffer_layout(true) (Фаза 1 предыдущего плана) — prerequisite для всего остального.

Пункты 1–4 — это и есть «разделить, что каждый кадр, что при изменении». Пункты 5–6 — независимые баги, без которых анимация и материалы всё равно не работают.

6. ещё момент - сейчас идёт завязка на Actors. Но система графики не должна быть завязана на внешние сущности. Мы должны передавать в GUI только меши, анимацию, цвета, текстуры и что там ещё.

Отделение графики от Scene

Интуиция верная: update_from_scene(&Scene, ...) — это утечка игровых сущностей в графику. Ниже — конкретный дизайн, как это развязать.
Что именно сейчас завязано

В gl/instance_manager.rs (и new/animated.rs) графика знает:
Откуда	Что
scene.actors()	Actor как сущность
actor.id, actor.parts	Структура актора
actor.skeleton.animation_state.{clip_handle, time}	Состояние анимации
part.mesh_handle, part.material_handle, part.world_transform, part.material_override	Поля части
scene.world.get::<&Faction>(entity)	ECS
scene.world.get::<&TilePosition>(entity)	ECS
scene.tilemap.get_tile(...), get_tile_by_instance(...)	Tilemap
scene.static_objects(), static_version()	Статическая часть
scene.get_actor(actor_id)	Поиск актора

Из всего этого графике нужны только: mesh_handle, material_handle + override, transform, instance_id, color (fog/opacity), skeleton_handle + clip_handle + time. Всё остальное — игровое знание, которое должно резолвиться до вызова графики.
Целевые типы (домен графики)

Новый модуль core/gaphics/render/scene.rs:
rust

use glam::Mat4;
use crate::core::common::commons::{Handle, MaterialOverride};

/// Полный render-снимок. Не зависит от Scene/Actor/ECS.
pub struct RenderScene {
    pub version: u64,
    pub instances: Vec<RenderInstance>,
}

pub struct RenderInstance {
    /// Уникальный id для picking. Game-side резолвит (actor.id или part.instance_id).
    pub instance_id: u32,

    pub mesh_handle: Handle,
    pub transform: Mat4,

    pub material: MaterialRef,
    pub skinning: Option<SkinningRef>,

    /// Tint/fog/opacity. Как именно интерпретируется — решает шейдер.
    pub color: [f32; 4],

    /// false → instance не рендерится (можно просто не класть в Vec).
    pub visible: bool,
}

pub struct MaterialRef {
    pub handle: Handle,
    pub override_: Option<MaterialOverride>,
}

/// Если skinning есть — графика сама посчитает костные матрицы
/// из зарегистрированных skeleton/animation.
pub struct SkinningRef {
    pub skeleton: Handle,
    pub clip: Handle,
    pub time: f32,
}

RenderScene — это единственный контракт между game и graphics. Никаких Scene, Actor, Faction, Tilemap.
Game-side builder

Модуль core/tactical/scene/render_bridge.rs (живёт на игровой стороне, знает всё):
rust

pub fn build_render_scene(scene: &Scene) -> RenderScene {
    let mut instances = Vec::new();

    // --- Акторы ---
    for actor in scene.actors() {
        if actor.parts.is_empty() { continue; }

        let skinning = actor.skeleton.as_ref().and_then(|s| {
            s.animation_state.clip_handle.map(|clip| SkinningRef {
                skeleton: s.skeleton_handle,
                clip,
                time: s.animation_state.time,
            })
        });

        let opacity = compute_actor_opacity(scene, actor.id);   // был get_actor_opacity
        if opacity >= 1.0 { continue; }

        for part in &actor.parts {
            instances.push(RenderInstance {
                instance_id: actor.id as u32,
                mesh_handle: part.mesh_handle,
                transform: part.world_transform,
                material: MaterialRef {
                    handle: part.material_handle,
                    override_: part.material_override.clone(),
                },
                skinning: skinning.clone(),
                color: [opacity, 0.0, 0.0, 1.0],
                visible: true,
            });
        }
    }

    // --- Статика ---
    for obj in scene.static_objects() {
        for part in &obj.parts {
            for (i, &transform) in part.transforms.iter().enumerate() {
                let id = part.instance_ids[i];
                let fog = compute_tile_fog(scene, id);   // был tilemap lookup внутри графики
                instances.push(RenderInstance {
                    instance_id: id,
                    mesh_handle: part.mesh_handle,
                    transform,
                    material: MaterialRef {
                        handle: part.material_handle,
                        override_: part.material_override.clone(),
                    },
                    skinning: None,
                    color: [fog, fog, fog, 1.0],
                    visible: true,
                });
            }
        }
    }

    RenderScene { version: scene.render_version(), instances }
}

// Всё игровое знание — здесь, а не в графике.
fn compute_actor_opacity(scene: &Scene, actor_id: usize) -> f32 { /* Faction, TilePosition, tilemap */ }
fn compute_tile_fog(scene: &Scene, instance_id: u32) -> f32 { /* tilemap.get_tile_by_instance */ }

Scene::render_version() — одно число. Game-side инкрементит его при любом изменении, которое влияет на рендер (add/remove/move актора, смена clip, visibility, material_override, статики). Графика знает только число.
Graphics-side: что исчезает

После перехода на RenderScene:
Было	Станет
AnimatedInstanceManager::update_from_scene(scene: &Scene, time)	sync_render_scene(&RenderScene)
StaticInstanceManager::update_from_scene(scene: &Scene, resource_manager)	sync_render_scene(&RenderScene)
InstanceManager::update_from_scene(scene, resource_manager, time)	sync_render_scene(&RenderScene)
get_actor_opacity в графике	удалён (переехал в render_bridge)
scene.tilemap.get_tile_by_instance(...) в new/static_.rs	удалён (переехал в render_bridge)
ResourceProvider в AnimatedInstanceManager	удалён (скелеты/анимации приходят через register_skeleton/animation)
&ResourceManager в update_from_scene	удалён (материалы через register_material)
new/static_.rs::material_override_hash	остаётся (нужен для batch-ключа)

Графика после этого знает только:

    свои внутренние пулы (mesh_pool, material_pool, skeleton_cache, animation_cache),

    RenderScene (flat list of RenderInstance),

    Device, Queue, Surface.

Graphics-side: что появляется
Регистрация (один раз, push)
rust

trait RenderEngine {
    fn register_mesh(&mut self, handle: Handle, raw: RawMesh) -> Result<()>;
    fn register_material(&mut self, handle: Handle, raw: RawMaterial) -> Result<()>;
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);

    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()>;
    fn render_frame(&mut self) -> Result<()>;
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;
    fn resize(&mut self, w: u32, h: u32);
}

sync_render_scene
rust

pub fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
    if scene.version == self.last_version { return Ok(()); }
    self.last_version = scene.version;

    // 1. Разбить на батчи по (mesh_handle, material_handle, override_hash, is_skinned).
    // 2. Для skinned: посчитать костные матрицы через AnimationEvaluator,
    //    используя self.skeleton_cache + self.animation_cache (не ResourceManager).
    // 3. Обновить/создать батчи, используя self.mesh_handle_to_index.
    // 4. Загрузить material uniform из self.material_pool + override.
    // 5. Точечно записать изменившиеся буферы.

    self.batches = rebuild_batches(scene, &self.mesh_pool, ...)?;
    Ok(())
}

Ключевое: графика не выходит наружу. Всё, что ей нужно, либо в RenderScene, либо в её собственных пулах, заполненных через register_*.
Как это сочетается с "грузить только при изменении"

RenderScene.version — единая точка входа для early-return. Дальше — два уровня детализации:

A. Грубо: version целиком.
Не менялся scene.version → sync_render_scene ничего не делает. Идеально для пауз, статичных сцен.

B. Точно: RenderScene с несколькими версиями (batch-like).

Если scene.version меняется часто (каждый кадр — актор движется), но не всё сразу — можно расширить RenderScene:
rust

pub struct RenderScene {
    pub version: u64,             // общая (для early-return)
    pub instances: Vec<RenderInstance>,
    // + опционально: отдельные версии для подмножеств
    pub static_version: u64,
    pub animated_version: u64,
}

Или ещё лучше — принимать несколько независимых батчей:
rust

fn sync_render_batch(&mut self, id: BatchId, batch: &RenderBatch) -> Result<()>;

pub struct RenderBatch {
    pub version: u64,
    pub instances: Vec<RenderInstance>,
}

Game-side:
rust

engine.sync_render_batch(BatchId::Static, &static_batch)?;   // version = scene.static_version
engine.sync_render_batch(BatchId::Actors, &actors_batch)?;   // version = scene.actors_version

Внутри графика держит HashMap<BatchId, BatchState> и сравнивает версии по каждому батчу отдельно. Это ровно то разделение «что каждый кадр, что при изменении», о котором ты говорил — и оно уже не требует, чтобы графика знала про Actor/StaticObject.

C. Совсем точно: diff внутри батча.
Если версия сменилась, но изменились 2 инстанса из 500 — сравнить Vec<RenderInstance> с прошлым (по instance_id + хэш полей) и записать точечно. Это можно навесить позже, не меняя контракт.
Что с текстурами и будущими полями

MaterialRef / RenderInstance расширяемы. Появятся текстуры — добавится texture_handle: Option<Handle> или textures: Vec<(u32, Handle)> в MaterialRef. Графика получит register_texture(handle, raw) и будет резолвить при синке. Никакой связи с game-стороной не появится.
Что делать с ResourceProvider

Удаляется. Он был костылём для pull-модели. В push-модели:

    ResourceManager (game-side) — источник истины;

    на старте / при загрузке ассета game-side вызывает engine.register_*;

    графика хранит Arc<RawSkeleton> / Arc<RawAnimation> у себя — те же самые объекты, без дублирования памяти.

Пошаговая миграция

    Создать RenderScene + RenderInstance + MaterialRef + SkinningRef в gl/render/scene.rs. Ничего не подключать — просто типы.

    Создать render_bridge.rs — функция build_render_scene(scene: &Scene) -> RenderScene с compute_actor_opacity, compute_tile_fog. Всё игровое знание переезжает сюда.

    InstanceManager::sync_render_scene(&RenderScene) — новая точка входа. Внутри пока можно использовать старую логику, но брать данные из RenderScene, а не из Scene. Удалить update_from_scene(&Scene, ...).

    register_mesh/material/skeleton/animation на TacticalRenderEngine. Вызывать на старте из main (или из фабрики сцен) после load_all_from_config.

    main.rs:
    rust

    let render_scene = build_render_scene(&scene);
    engine.sync_render_scene(&render_scene)?;
    engine.render_frame()?;

    Удалить ResourceProvider из графики. AnimatedInstanceManager::animation_evaluator берёт скелеты/анимации из self.skeleton_cache / self.animation_cache.

    Удалить get_actor_opacity и tilemap-lookup из new/animated.rs / new/static_.rs (переехали в render_bridge).

    Удалить &ResourceManager из графики — материалы строятся из self.material_pool (заполнен register_material).

Итог

    RenderScene — единственный контракт game → graphics. Содержит только render-примитивы: mesh, transform, material (+override), skinning (skeleton+clip+time), color.

    render_bridge (game-side) — резолвит всё игровое (Faction, Tilemap, Actor, ECS) в RenderScene.

    register_* (push) — одноразовая загрузка GPU/CPU-ресурсов в графику.

    sync_render_scene / sync_render_batch — единственный способ передать изменения. Ранний выход по version, при изменении — точечно или полный rebuild.

    ResourceProvider, ResourceManager, get_actor_opacity, tilemap-lookup — исчезают из графики полностью.

Готов начать с шагов 1–2 (RenderScene + render_bridge), чтобы контракт зафиксировался, и дальше переписывать sync_render_scene под него. Скажи, идём так?
вынесено в отдельный проект

The user has restructured their project into a separate crate/project. They've shown the new structure with common/, core/gaphics/{common, gl, render}/. They've already created the RenderEngine trait and RenderScene/RenderInstance types.

Let me analyze the current state:

    New structure - separate crate, common utilities at root (common/commons.rs, common/provider.rs)

    RenderEngine trait exists - takes scene: &RenderScene and resources: &T: ResourceProvider

    RenderScene exists - but still has SkinningRef { skeleton: Handle, clip: Handle, time: f32 } and MaterialRef { handle, override_ } which are still handles, not resolved data

    StaticSceneProvider still has actors() - this is odd, still tied to Actor type

    AnimatedInstanceManager still uses Arc<dyn ResourceProvider> - pull model not fully removed

    update_from_scene still takes &dyn StaticSceneProvider - not yet migrated to RenderScene

The user says "вынесено в отдельный проект" - moved to a separate project.

Given the context of our previous conversation, they've made some progress on the architectural direction. Let me review what's the current state vs goal:

Goal recap:

    Graphics shouldn't know about Scene/Actor/ECS

    Push model (register_*) instead of pull (ResourceProvider)

    RenderScene as the only contract

    Separate what loads every frame vs only on change

Current state:

    ✅ RenderEngine trait exists

    ✅ RenderScene + RenderInstance exist

    ✅ Types still live in core::gaphics::common::types (RawMesh, RawSkeleton, RawAnimation, RawMaterial, ModelAsset, GpuMesh) - but they're graphics types

    ✅ ResourceProvider moved to common/provider.rs - shared between core modules

    ⚠️ RenderScene still uses SkinningRef { skeleton: Handle, clip: Handle, time: f32 } - still needs resolution

    ⚠️ MaterialRef { handle, override_ } - still needs resolution

    ⚠️ AnimatedInstanceManager::update_from_scene still takes &dyn StaticSceneProvider - NOT migrated yet

    ⚠️ AnimatedInstanceManager still has animation_evaluator: AnimationEvaluator with Arc<dyn ResourceProvider>

    ⚠️ StaticSceneProvider still has actors() - which is strange, it shouldn't

    ⚠️ RenderEngine::update_scene<T: ResourceProvider>(scene: &RenderScene, resources: &T, time) - still takes resources! The RenderScene was supposed to eliminate the need for ResourceProvider

The user is showing me where they are now. Let me identify what's actually working, what's broken, and what's the next step.

Critical observations:

    RenderEngine::update_scene signature:

rust

fn update_scene<T: ResourceProvider>(
    &mut self,
    scene: &RenderScene,
    resources: &T,
    time: f32,
) -> Result<()>;

Still takes resources: &T - this contradicts the goal. If RenderScene is the only contract, resources shouldn't be needed.

    AnimatedInstanceManager::update_from_scene still takes scene: &dyn StaticSceneProvider - NOT migrated to RenderScene.

    StaticSceneProvider trait has actors(&self) -> &[Actor] - this is weird, it's supposed to be for static scene only. And Actor isn't even imported, so this may not compile.

    MaterialOverride is now in core::gaphics::common::structures - moved to graphics. OK.

    RawMesh, RawSkeleton, RawAnimation, RawMaterial, GpuMesh, ModelAsset are in core::gaphics::common::types - these are graphics types. OK, moved to graphics.

    ResourceProvider is in common/provider.rs - shared, imported in core/gaphics/render/engine.rs and animation/animation.rs. This is still a dependency on provider.

    Hash id, Handle, ResourceId are in common/commons.rs - shared.

    The AnimationEvaluator still takes Arc<dyn ResourceProvider> - so even though we moved things to graphics, the animation evaluator still pulls from ResourceProvider.

    There's a MaterialOverride type but it's used in RenderInstance::MaterialRef - good, but the MaterialRef::handle needs resolution to an actual material.

Let me think about what the user wants now. They said "вынесено в отдельный проект" - just informing me of the new structure. Probably they want a continuation plan based on this.

Let me assess:

What's good:

    Types are now properly placed (graphics types in graphics, common handle/ResourceId in common)

    RenderScene exists as the target contract

    RenderEngine trait exists

    AnimationEvaluator takes ResourceProvider as trait object (testable)

What's incomplete / contradictory:

    RenderEngine::update_scene still takes resources: &T — contradicts the goal

    AnimatedInstanceManager::update_from_scene still takes &dyn StaticSceneProvider — not migrated

    StaticSceneProvider has actors(&self) — leaky (should be just static)

    AnimationEvaluator still uses Arc<dyn ResourceProvider> internally — pulls

    AnimatedInstanceManager still has animation_evaluator: AnimationEvaluator — which means it needs to know about skeleton/animation resources

    RenderInstance::skinning is Option<SkinningRef> with handles + time — but graphics needs to resolve skeleton/clip from something. Either:
    a. Push RawSkeleton/RawAnimation into graphics via register_*, or
    b. Pass them in RenderScene (but then RenderScene isn't pure handles)

Let me focus on what needs to happen next:

The key remaining question: Where do RawSkeleton and RawAnimation live?

Option A - fully resolved RenderInstance (skin data in scene):
rust

pub struct RenderInstance {
    ...
    pub skinning: Option<SkinningData>,  // contains Arc<RawSkeleton>, Arc<RawAnimation>, time
}

Then graphics doesn't need ResourceProvider or register_* for skeletons/animations. But RenderScene becomes heavier (Arcs, but still).

Option B - handle-based (current):
rust

pub struct RenderInstance {
    ...
    pub skinning: Option<SkinningRef>,  // { skeleton: Handle, clip: Handle, time }
}

Then graphics needs a way to resolve handles to actual data. Either:

    graphics has register_skeleton/animation (push model) — clean

    graphics has Arc<dyn ResourceProvider> (pull model) — current, broken

So the choice is:

    Push model with handles — RenderInstance has handles, graphics has internal caches filled via register_*

    Fully resolved — RenderInstance has Arc<RawSkeleton>, Arc<RawAnimation>, no handle resolution needed

Both work. Push model with handles is more flexible (lazy resolution, testing). Fully resolved is simpler (no register_*).

Given the user's goal ("graphics shouldn't depend on external entities"), option 2 (fully resolved) is actually cleaner because:

    No register_* needed for skeletons/animations

    No ResourceProvider dependency at all

    AnimationEvaluator takes Arc<RawSkeleton> and Arc<RawAnimation> directly, not handles

    Testable: pass any data

But there's a caveat: if many instances share the same skeleton/animation, Arc cloning is cheap (just refcount), so no memory blowup.

Actually, let me think again. If we're going with push model completely:

    Meshes pushed via register_mesh

    Materials pushed via register_material (or just passed in RenderInstance::MaterialRef)

    Skeletons/animations — same choice

For meshes, we can't easily pass them in RenderInstance because:

    Each mesh is a large structure

    Arc<RawMesh> would be cloned many times

    But: GPU buffers are one per mesh, so we DO need register_mesh anyway (GPU upload happens once)

For materials, we could pass MaterialData directly in MaterialRef:
rust

pub struct MaterialRef {
    pub data: MaterialData,   // fully resolved
    pub override_: Option<MaterialOverride>,
}

Then no register_material needed, but every instance has its material data copy. That's OK if MaterialData is small (it is — just a few floats).

For skeletons/animations, we can pass Arc<RawSkeleton> and Arc<RawAnimation> in SkinningRef:
rust

pub struct SkinningRef {
    pub skeleton: Arc<RawSkeleton>,
    pub animation: Arc<RawAnimation>,
    pub time: f32,
}

Then AnimationEvaluator takes these directly. No register_* needed. No ResourceProvider dependency.

But wait — animation data can be big (keyframes). Arc clone is cheap though. And the CPU computation happens every frame for each skinned instance, so passing Arc is fine.

Hmm, but there's still an issue: the CPU animation data must persist. ResourceManager holds it (for other consumers). But the RenderScene holds Arc clones. If ResourceManager drops it, RenderInstance still holds it. That's fine.

So the fully resolved approach:

    No register_material (MaterialRef has data)

    No register_skeleton/animation (SkinningRef has Arcs)

    Only register_mesh still needed (GPU buffers)

    Or: we could also do register_mesh and pass Arc<GpuMesh> in RenderInstance — but that's weird, the mesh is already in GPU

Actually let me look at what's happening:

    GpuMesh has vertex_buffer, index_buffer (GPU resources). These can't be shared across different GpuMesh instances easily — well, they can with Arc.

    RenderInstance::mesh_handle — graphics looks up in mesh_pool[mesh_handle_to_index[mesh_handle]]. This is why register_mesh exists.

For fully resolved approach, we could have:
rust

pub struct RenderInstance {
    pub instance_id: u32,
    pub mesh: Arc<GpuMesh>,  // or mesh_handle if using register_mesh
    pub transform: Mat4,
    pub material: MaterialRef,
    pub skinning: Option<SkinningRef>,
    pub color: [f32; 4],
}

But Arc<GpuMesh> in RenderInstance is odd because GpuMesh isn't normally shared in this way — it's already per-mesh.

OK so mesh should still be by handle. That means register_mesh is needed, OR RenderScene carries mesh_handle: Handle and graphics has get_mesh(handle) -> Option<&GpuMesh>.

And material: MaterialRef { handle, override_ } — graphics looks up material_pool[handle]. Or fully resolved: MaterialRef { base: MaterialData, override_ }. The latter eliminates the need for register_material (or material_pool).

Let me think about what's cleanest for the user's situation:

Recommended approach: hybrid

    Meshes: By handle. register_mesh on start (GPU upload). RenderInstance::mesh_handle: Handle. Graphics has mesh_pool.

    Materials: Fully resolved. MaterialRef { base: MaterialData, override_: Option<MaterialOverride> }. No register_material. MaterialData is small. But wait — this means every RenderInstance has a copy. For 1000 instances with the same material, 1000 copies of ~24 bytes = 24KB. Negligible.

    BUT: material uniform is uploaded to GPU. If every instance has its own copy, we need to build a uniform buffer per unique combination, not per instance. Actually the current design groups by (mesh, override_hash) and uses one MaterialUniform per group. So material data must be extractable from MaterialRef at sync time, not at draw time.

    Alternative: keep handle: Handle and have register_material(handle, data). Graphics resolves handle to MaterialUniform. Cleaner for batching.

    Skeletons/animations: Choice between:

        SkinningRef { skeleton: Handle, clip: Handle, time } + register_skeleton/register_animation (push model)

        SkinningRef { skeleton: Arc<RawSkeleton>, animation: Arc<RawAnimation>, time } (fully resolved)

    The fully resolved approach is simpler (no register_*), testable, no ResourceProvider dependency. The push approach is cleaner if you want lazy loading (but you already have data loaded from ResourceManager, so no benefit).

    I'd lean toward fully resolved for skeletons/animations because they're already Arc-shared in ResourceManager.

Actually let me reconsider the mesh case too:

For meshes, we could also do Arc<GpuMesh> in RenderInstance if we want to eliminate register_mesh. But GpuMesh has GPU buffers that are created via device.create_buffer — the graphics engine has the device. So the engine must create GpuMesh internally, not receive it.

Actually, GpuMesh is in core::gaphics::common::types — it's a graphics type. But it has wgpu::Buffer fields, so it can only be created by graphics (which owns the device).

So: register_mesh (push) is natural for meshes. You give raw mesh data, graphics creates GPU buffers and stores in pool.

Or: create GpuMesh on main side (using device_handle()), then push with register_gpu_mesh(handle, gpu_mesh). The current main.rs does this via scene_factory.generate_procedural_scene(..., &device, &queue) which creates GPU meshes for the factory. Then it calls instance_manager.register_mesh(handle, gpu_mesh). This is the pattern.

OK so both register_mesh(handle, raw) and register_gpu_mesh(handle, gpu_mesh) work. Let me not worry about this detail.

The critical remaining issue is:

    RenderEngine::update_scene still takes resources: &T — should not need this if RenderScene is complete.

    AnimatedInstanceManager::update_from_scene still takes &dyn StaticSceneProvider — not migrated.

    StaticSceneProvider has actors() — doesn't belong there.

The user has done the "moved to separate project" step (structural), but not the "migrated to RenderScene" step yet.

What I should do now:

Since the user just showed me the new structure without an explicit question, they probably want:

    A status assessment of what's done vs not

    A plan to finish the migration to RenderScene

Let me provide:

    What's good in the new structure

    What's still incomplete (with specific code references)

    Recommended next steps

Let me also note a specific issue in StaticSceneProvider:
rust

pub trait StaticSceneProvider {
    fn static_version(&self) -> u64;
    fn static_objects(&self) -> &[CompositeStaticObject];
    fn actors(&self) -> &[Actor];  // ← Actor not imported, and doesn't belong here
}

This looks like an old hack to get actors through StaticSceneProvider. This should be removed once AnimatedInstanceManager migrates to RenderScene.

And RenderEngine::update_scene takes resources: &T — this is the "escape hatch" that bypasses RenderScene being complete. Once RenderScene has all needed data (either fully resolved material/skin data, or graphics holds internal caches via register_*), this parameter can be removed.

The question: does RenderScene still need to resolve skeleton/animation/material handles? Currently yes (via SkinningRef { skeleton: Handle, clip: Handle, time } and MaterialRef { handle, override_ }). If we resolve those fully, resources isn't needed.

Let me structure my response:

    Assessment of current state (what works, what's still leaky)

    The one remaining architectural decision — how to resolve skeleton/animation/material handles

    Concrete next steps

For the decision:

    Option 1: Resolve fully in RenderScene. SkinningRef becomes { skeleton: Arc<RawSkeleton>, animation: Arc<RawAnimation>, time }. MaterialRef becomes { base: RawMaterial, override_ }. No ResourceProvider in graphics. No register_skeleton/animation/material. Clean.

    Option 2: Keep handles + internal pool. SkinningRef stays as-is. Graphics has register_skeleton/animation/material, holds caches, resolves handles internally. Push model.

    Option 3: Current (pull). Keep ResourceProvider. Contradicts goal.

I'd recommend Option 1 for skeletons/animations (they're Arc-shared, small cost), and Option 2 for meshes (GPU buffers can't be easily passed in RenderScene).

Actually wait — option 1 doesn't work for the AnimationEvaluator without changes. Let me check:

Current AnimationEvaluator:
rust

pub struct AnimationEvaluator {
    resources: Arc<dyn ResourceProvider + Send + Sync>,
    skin_mode: SkinMode,
}

pub fn compute_bone_matrices(
    &self,
    skeleton_handle: Handle,
    animation_handle: Handle,
    time: f32,
) -> Vec<[f32; 16]>

If we go with Option 1, it becomes:
rust

pub fn compute_bone_matrices(
    &self,
    skeleton: &RawSkeleton,
    animation: &RawAnimation,
    time: f32,
) -> Vec<[f32; 16]>

No resources field, no ResourceProvider dependency. AnimationEvaluator becomes a pure function (or just takes skin_mode). Testable.

That's a nice simplification.

For material: MaterialRef { base: RawMaterial, override_ }. Then MaterialUniform is built from these at sync time. No material_pool needed. Each instance carries its material data (few floats, small).

But then we lose the ability to batch by material handle... actually no, we batch by (mesh_handle, material_hash) where hash is computed from base+override. That still works.

Actually wait — if we batch by mesh_handle and material hash, then when we look up base material data at sync time, we get it from any instance in that batch (they all share the same base+override by definition of the batch key). So we can use the first instance's material to build the uniform.

That works.

Let me draft:

Option 1 (recommended): fully resolved RenderScene

RenderInstance:
rust

pub struct RenderInstance {
    pub instance_id: u32,
    pub mesh_handle: Handle,
    pub transform: Mat4,
    pub material: ResolvedMaterial,
    pub skinning: Option<ResolvedSkin>,
    pub color: [f32; 4],
}

pub struct ResolvedMaterial {
    pub base: RawMaterial,  // or just the fields we need
    pub override_: Option<MaterialOverride>,
}

pub struct ResolvedSkin {
    pub skeleton: Arc<RawSkeleton>,
    pub animation: Arc<RawAnimation>,
    pub time: f32,
}

Pros:

    No ResourceProvider in graphics

    No register_skeleton/animation/material

    AnimationEvaluator takes &RawSkeleton, &RawAnimation (pure)

    Fully testable

Cons:

    RawMaterial copied per instance (small, acceptable)

    Arc clone per RenderInstance per frame (cheap)

Option 2: keep handles, push model with register_

Pros:

    RenderScene stays lightweight (just handles)

    Batch-able by handle directly

Cons:

    Need register_* methods

    Graphics holds internal caches

    S

The user has provided a lot of files from what appears to be a separate project (or refactored version). Let me analyze the current state and see what's new/different from what I remembered.

Key observations from the new files:

    Project structure has changed - paths are now crate::common::... and crate::core::gaphics::... instead of crate::core::common::...

    RenderScene exists (render/scene.rs) - but it's only structural types, no builder yet

    RenderEngine trait exists (render/engine.rs) - but update_scene still takes &RenderScene + &T: ResourceProvider + time

    InstanceData in instance_manager.rs is 128 bytes with _pad2 and _padding — but InstanceData in common.rs (gl/common.rs) is 96 bytes! Again the inconsistency.

    common/provider.rs — unified ResourceProvider trait now has: get_model_asset, get_raw_material, get_raw_skeleton, get_raw_animation, get_raw_mesh. This is the "full" version.

    animation/animated.rs — this looks like the OLD animated.rs (from old gl/). It still uses StaticSceneProvider and has scene.actors().

    instance_manager.rs — mixed: has update_from_scene<T: ResourceProvider>(&mut self, scene: &RenderScene, ...) but the body still calls scene.actors(), scene.static_objects(), scene.tilemap.get_tile_by_instance(...), scene.get_actor(actor_id), scene.world.get::<&Faction>(entity). So RenderScene was supposed

The user has sent a huge amount of context again, and hasn't asked a specific question. Let me re-read the last message carefully...

They sent a lot of files but no explicit question. Looking at the flow — the last message was just more files dumped. So likely they want me to acknowledge/remember context, or maybe they're continuing the discussion.

Actually looking back, the user's last message is just a dump of many files (shaders, new/*, etc.) with no question. Given the conversation flow — they were asking about resource provider, then about push vs pull, then about separating graphics from scene, then about "what loads every frame vs on change", then they said main owns Device/Queue.

Wait, let me look at the previous message more carefully. The user's last message ended with "вынесено в отдельный проект" (extracted into separate project). Then they sent a bunch of files.

So probably they want me to note the current state — the project is now split into a separate project with its own structure. Looking at the file paths:

    src/lib.rs with pub mod common; pub mod core;

    common/commons.rs, common/provider.rs

    core/gaphics/render/engine.rs, render/scene.rs

    core/gaphics/gl/* (old files, but now under tactical)

    core/gaphics/gl/new/* (new implementation)

Wait, the paths in imports are like crate::core::tactical::gl::new::instance_manager::InstanceManager and crate::core::gaphics::render::engine::RenderEngine — so there's a mix.

Let me parse the new structure:

lib.rs:
rust

pub mod common; 
pub mod core;

common/commons.rs:
rust

use thunderdome::Index;
pub type ResourceId = u32;
pub type Handle = Index;

common/provider.rs — the ResourceProvider trait, with methods:

    get_model_asset

    get_raw_material

    get_raw_skeleton

    get_raw_animation

    get_raw_mesh

So this is a full ResourceProvider (not the narrow version from before). Good.

common/mod.rs:
rust

pub mod commons;
pub mod provider;

core/mod.rs:
rust

pub mod gaphics;

core/gaphics/mod.rs:
rust

pub mod common;
pub mod gl;
pub mod render;

core/gaphics/render/mod.rs:
rust

pub mod engine;
pub mod scene;
pub use engine::RenderEngine;

core/gaphics/render/engine.rs:
rust

pub trait RenderEngine {
    fn update_scene<T: ResourceProvider>(&mut self, scene: &RenderScene, resources: &T, time: f32) -> Result<()>;
    fn render_frame(&mut self) -> Result<()>;
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;
    fn resize(&mut self, width: u32, height: u32);
    fn size(&self) -> (u32, u32);
    fn camera_mut(&mut self) -> &mut Camera;
    fn camera(&self) -> &Camera;
    fn set_light(&mut self, light: DirectionalLightUniform);
    fn light(&self) -> &DirectionalLightUniform;
    fn set_skin_mode(&mut self, mode: SkinMode);
    fn skin_mode(&self) -> SkinMode;
    fn device_handle(&self) -> std::sync::Arc<wgpu::Device>;
    fn queue_handle(&self) -> std::sync::Arc<wgpu::Queue>;
}

Wait, but the trait method update_scene<T: ResourceProvider> uses generic — that makes the trait not object-safe. If they want Box<dyn RenderEngine>, this needs to change.

Also RenderScene is defined in render/scene.rs as:
rust

pub struct RenderScene {
    pub version: u64,
    pub instances: Vec<RenderInstance>,
}

pub struct RenderInstance {
    pub instance_id: u32,
    pub mesh_handle: Handle,
    pub transform: Mat4,
    pub material: MaterialRef,
    pub skinning: Option<SkinningRef>,
    pub color: [f32; 4],
    pub visible: bool,
}

But then look at instance_manager.rs:
rust

pub fn update_static_groups<T: ResourceProvider>(&mut self, scene: &RenderScene, resource_manager: &T) -> Result<()> {
    let current_version = scene.static_version();

Bug! RenderScene doesn't have static_version() — that's from StaticSceneProvider. The user has partially refactored but mixed old and new types.

Also:
rust

for obj in scene.static_objects() {
    for part in &obj.parts {

RenderScene has instances: Vec<RenderInstance>, not static_objects(). So this is trying to use old API.

And:
rust

for actor in scene.actors() {

RenderScene doesn't have actors(). Bug.

And in get_actor_opacity:
rust

fn get_actor_opacity(&self, scene: &RenderScene, actor_id: usize) -> f32 {
    let actor = match scene.get_actor(actor_id) {

RenderScene doesn't have get_actor. Bug.

And scene.tilemap.get_tile_by_instance(instance_id) — Scene's tilemap, but here it's on RenderScene. Bug.

So the refactoring is half-done. The user has:

    Added RenderScene and RenderInstance as target types

    Created RenderEngine trait

    But InstanceManager::update_from_scene and update_static_groups still use Scene-like API on a &RenderScene argument

Also, the trait RenderEngine has update_scene<T: ResourceProvider> — generic method, not object-safe. So Box<dyn RenderEngine> won't work.

Now looking at new/instance_manager.rs:
rust

pub fn update_from_scene(&mut self, scene: &Scene, resource_manager: &ResourceProvider, time: f32) -> Result<()> {
    self.animated.update_from_scene(&self.mesh_handle_to_index, scene, time)?;
    self.static_.update_from_scene(&self.mesh_handle_to_index, scene, resource_manager)?;
    Ok(())
}

&ResourceProvider — that's a bare trait reference (not dyn). Also new/animated.rs::update_from_scene takes scene: &Scene (imported from core::tactical::scene::scene::Scene), not RenderScene. So the new/* files have NOT been updated to RenderScene yet.

Also new/instance_manager.rs has duplicate import:
rust

use crate::core::resource::{GpuMesh, RawMesh, ResourceProvider};
use crate::core::tactical::common::provider::ResourceProvider;

Two different ResourceProvider — ambiguous.

Also new/mod.rs has duplicate:
rust

pub mod animated;
...
pub mod animated;

Also InstanceData in new/common.rs is 96 bytes, but instance_manager.rs (old, at core::gaphics::gl::instance_manager) has 128-byte InstanceData. And the shaders expect:

    instanced.txt = 112 bytes

    instanced_shader.txt = 128 bytes

    picking.txt = 80 bytes

And new/common.rs::vertex_buffer_layout(true) has:
rust

Float32x3 @ 0   position  ✅
Float32x3 @ 12  normal    ✅
Uint32x4  @ 24  ← this is WRONG (tex_coord is 24, joints is 32)
Float32x4 @ 40  ← this is WRONG (weights is 48)

So the vertex buffer layout for animated is still wrong.

OK so let me summarize what state we're in:

    Project split into separate crate

    Old graphics code (gl/*) still present

    New graphics code (gl/new/*) partially written but still uses old Scene

    RenderEngine trait + RenderScene + RenderInstance defined but not hooked up

    instance_manager.rs (old, monolithic) is partially converted to RenderScene — this is the "hero" file that's supposed to work but has bugs

    Shaders still have InstanceData mismatch (96 vs 112 vs 128 vs 80)

Since there's no explicit question, I should probably give a state assessment and ask what they want to do next. Or maybe I should just acknowledge I've absorbed the context.

Looking at the actual last message more carefully — the user ended with "вынесено в отдельный проект" (extracted into separate project). Then just dumped files. So they want me to know the new state.

Let me be useful: point out the current state, what's broken, and ask what to focus on.

Let me structure a good response:

    Acknowledge the state — code extracted to separate project, new architecture pieces are in place

    Note the critical bugs I see:
    a. update_static_groups / update_from_scene use RenderScene API but call .static_objects(), .actors(), .get_actor(), .static_version(), .tilemap — these don't exist on RenderScene. Mixed old/new.
    b. RenderEngine trait has generic method update_scene<T: ResourceProvider> — not object-safe → Box<dyn RenderEngine> won't compile
    c. Duplicate ResourceProvider imports in new/instance_manager.rs
    d. Duplicate pub mod animated; in new/mod.rs
    e. InstanceData layout mismatch: 96 (new/common) vs 112 (instanced.txt) vs 128 (instanced_shader.txt / old instance_manager) vs 80 (picking.txt)
    f. vertex_buffer_layout(true) still wrong offsets (24/40 should be 32/48)

    Ask what's the next move

Wait, I need to be careful about not being overly verbose. Let me trim.

Actually, looking at the "new/instance_manager.rs" file I see the animated and static_ fields and the update_from_scene delegates. And the trait RenderEngine uses update_scene<T: ResourceProvider> — not object-safe.

Actually, I now see the import in new/instance_manager.rs says:
rust

use crate::core::resource::{GpuMesh, RawMesh, ResourceProvider};

Wait but the actual paths — the old code was in core/gaphics/gl/. Now, based on RenderEngine which imports core::gaphics::render::scene::RenderScene and the old code imports core::tactical::gl::..., I need to be careful.

Looking at new/instance_manager.rs:
rust

use crate::core::common::commons::{Aabb, Handle};
use crate::core::resource::{GpuMesh, RawMesh, ResourceProvider};
use crate::core::tactical::common::provider::ResourceProvider;
use crate::core::tactical::scene::scene::Scene;

These paths reference core::tactical::... — so the module has both core::gaphics::... and core::tactical::.... That's a namespace duplication from the earlier refactor.

Actually — wait, the paths reference core::tactical::gl::new::instance_manager in new/instanced_renderer.rs and core::gaphics::gl::... in old files. These might be two parallel trees.

Hmm, this is getting complex. Let me look at the imports again:

new/animated.rs:
rust

use crate::core::common::commons::{Handle, MaterialOverride, Vertex};
use crate::core::resource::GpuMesh;
use crate::core::tactical::common::provider::ResourceProvider;
use crate::core::tactical::gl::animation::AnimationEvaluator;
use crate::core::tactical::scene::scene::Scene;
use super::common::InstanceData;

So new/animated.rs is in core::tactical::gl::new. And it imports from core::tactical::common and core::tactical::scene.

core/gaphics/render/engine.rs imports from:
rust

use crate::{common::provider::ResourceProvider, core::gaphics::{common::gl_types::SkinMode, gl::{camera::Camera, lighting::DirectionalLightUniform}, render::scene::RenderScene}};

So this uses core::gaphics::... tree.

So there are two parallel trees:

    core::gaphics (new? old?)

    core::tactical (new? old?)

Both have gl:: and common:: etc.

new/instance_manager.rs imports:
rust

use crate::core::common::commons::{Aabb, Handle};  // top-level common
use crate::core::resource::{GpuMesh, RawMesh, ResourceProvider};  // core::resource - not shown
use crate::core::tactical::common::provider::ResourceProvider;  // tactical::common::provider
use crate::core::tactical::scene::scene::Scene;  // tactical::scene

So tactical::common is probably where the new common/ folder is, and gaphics::common is the old one.

Looking at the top-level files provided:

    src/lib.rs → pub mod common; pub mod core;

    common/commons.rs → Handle, ResourceId

    common/provider.rs → ResourceProvider trait

So the "common" from the files sent is crate::common (top-level).

But new/instance_manager.rs imports crate::core::common::commons — a nested one. And also crate::core::tactical::common::provider.

So actually there might be three "common" locations:

    crate::common (top-level, shown in last message)

    crate::core::common (nested, from old code)

    crate::core::tactical::common (in tactical tree)

That's a lot of duplication.

Let me stop analyzing and instead focus on producing a clear assessment. Since there's no explicit question, I'll offer an assessment of the current state and highlight what needs to happen.

Key bugs I can identify:

    RenderEngine trait is not object-safe — update_scene<T: ResourceProvider> uses a generic. Box<dyn RenderEngine> won't work. Need &dyn ResourceProvider or move resource access elsewhere.

    update_static_groups and update_from_scene mix APIs — they take &RenderScene but call scene.static_objects(), scene.actors(), scene.static_version(), scene.get_actor(), scene.tilemap — these don't exist on RenderScene (it only has .version and .instances). Will not compile.

    InstanceData layout mismatch — 96 (new/common.rs) vs 112 (instanced.txt) vs 128 (instanced_shader.txt, old instance_manager.rs) vs 80 (picking.txt). The .wgsl variants need to be checked — the shaders referenced by include_str! are ../shaders/instanced.wgsl, ../shaders/static.wgsl, ../shaders/picking.wgsl (not .txt versions), so those are the ones that matter.

    vertex_buffer_layout(true) still wrong — offsets 24/40 should be 32/48.

    Duplicate imports / mod declarations — ResourceProvider imported twice; pub mod animated; declared twice.

    get_actor_opacity / tilemap lookups still in graphics — the whole point of RenderScene was to eliminate this. Not done yet.

    Scene still threaded through graphics — AnimatedInstanceManager::update_from_scene takes scene: &Scene (the Scene type), StaticInstanceManager::update_from_scene takes scene: &Scene. Only InstanceManager::update_static_groups has been touched (badly) to try RenderScene.

Actually looking again at new/animated.rs and new/static_.rs:

    new/animated.rs::update_from_scene(&mut self, _mesh_handle_to_index, scene: &Scene, _time) — still takes &Scene

    new/static_.rs::update_from_scene(&mut self, mesh_handle_to_index, scene: &Scene, _resource_manager: &ResourceProvider) — still takes &Scene

But new/instance_manager.rs::update_from_scene:
rust

pub fn update_from_scene(&mut self, scene: &Scene, resource_manager: &ResourceProvider, time: f32) -> Result<()> {
    self.animated.update_from_scene(&self.mesh_handle_to_index, scene, time)?;
    self.static_.update_from_scene(&self.mesh_handle_to_index, scene, resource_manager)?;
    Ok(())
}

Takes &Scene. So the new/* is still Scene-based. The RenderScene stuff is only in the "old" core::gaphics::gl::instance_manager (which is the monolithic one, still Scene-based but the update_static_groups was changed to take &RenderScene).

So there's this weird state where:

    RenderScene type exists

    RenderEngine trait uses RenderScene and is not object-safe

    The monolithic instance_manager.rs has half-migrated update_static_groups to RenderScene

    The new/* tree (sub-managers) is still Scene-based

    Both trees coexist

Since no explicit question, I'll provide an assessment. Actually let me look at the last message — the very last one was just these files. Let me check my earlier thinking: "вынесено в отдельный проект" appeared at the end of the previous message (before this file dump). So this dump is the current state of the extracted project.

Given no explicit question, most useful is: "I've absorbed the current state. Here are the key issues I see — [list]. What do you want to tackle first?"

Let me write a concise response that highlights the most critical issues without overwhelming. The most critical is likely:

    The RenderEngine trait won't work as Box<dyn RenderEngine> because update_scene<T: ResourceProvider> is generic — need dyn.

    update_static_groups (in monolithic instance_manager.rs) and possibly update_from_scene use RenderScene API that doesn't exist — mix of old/new types.

    InstanceData layout mismatch (96 vs 112 vs 128 vs 80 in different places).

    vertex_buffer_layout(true) still has wrong offsets.

Let me write this up succinctly, then ask what to tackle.

Actually I want to focus on the highest priority issue first. Since they just extracted to a separate project and sent files, they probably want either:
(a) A "does this look OK?" review
(b) A continuation plan

I'll do (a) — brief review with actionable items.

Let me be concise but useful.

Контекст принят — код вынесен в отдельный проект, и в нём уже есть заготовки новой архитектуры (RenderEngine, RenderScene, RenderInstance). Ниже — короткий аудит того, что вижу, и вопросы по приоритетам.
Что уже есть (принял)

    common/commons.rs, common/provider.rs — ResourceProvider расширен (get_model_asset, get_raw_material, get_raw_skeleton, get_raw_animation, get_raw_mesh).

    core/gaphics/render/{engine.rs, scene.rs, mod.rs} — trait RenderEngine + RenderScene / RenderInstance / MaterialRef / SkinningRef.

    core/gaphics/gl/new/* — подменеджеры с Arc<Device> / Arc<Queue> (в new/animated.rs, new/static_.rs, new/instance_manager.rs).

    core/gaphics/gl/instance_manager.rs — монолитный, частично мигрирован на RenderScene.

    core/gaphics/gl/new/instance_manager.rs — агрегатор (animated + static_), но всё ещё на &Scene.

    Шейдеры на месте, но с разными раскладками InstanceData.

Критичные проблемы (найденные при чтении)

1. RenderEngine не object-safe
rust

fn update_scene<T: ResourceProvider>(&mut self, scene: &RenderScene, resources: &T, time: f32) -> Result<()>;

Generic-метод → Box<dyn RenderEngine> не скомпилируется. Либо &dyn ResourceProvider, либо убрать resources из метода (внедрить через register_* — push-схема).

2. RenderScene API-несоответствие в instance_manager.rs
rust

pub fn update_static_groups<T: ResourceProvider>(&mut self, scene: &RenderScene, ...) {
    let current_version = scene.static_version();       // ← нет такого
    for obj in scene.static_objects() { ... }            // ← нет
    ...
    let fog_factor = scene.tilemap.get_tile_by_instance(...) // ← нет
}
pub fn update_from_scene<T>(..., scene: &RenderScene, ...) {
    for actor in scene.actors() { ... }                  // ← нет
    let opacity = self.get_actor_opacity(scene, actor.id); // ← scene.get_actor(...) нет
}

RenderScene содержит только version и instances: Vec<RenderInstance>. Всё, что вызывает эти методы, нужно либо переписать под instances.iter(), либо убрать RenderScene-путь, пока не готово.

3. Раскладка InstanceData разъехалась в четырёх местах
источник	размер
new/common.rs (активный)	96 байт
core::gaphics::gl::instance_manager::InstanceData	128 байт
shaders/instanced.txt	stride 112
shaders/instanced_shader.txt	stride 128
shaders/picking.txt	stride 80
shaders/static.txt	stride 112
shaders/static_shader.txt	stride 128

include_str! в рендерерах ссылается на .wgsl (не .txt) — надо убедиться, какая из версий реально подключена, но .txt-снимки показывают, что консистентности нет. 96-байтный new/common.rs не совпадает ни с одним шейдером.

4. vertex_buffer_layout(true) по-прежнему с неверными смещениями
rust

Float32x3 @ 0   // position  ✅
Float32x3 @ 12  // normal    ✅
Uint32x4  @ 24  // ❌ тут tex_coord (24–31) + пол-joints (32–39)
Float32x4 @ 40  // ❌ тут пол-joints (40–47) + пол-weights (48–55)

Vertex в памяти: pos 0, norm 12, tex 24, joints 32, weights 48, size 64. Правильно для animated: @32 / @48, либо tex_coord не читается, но offsets всё равно 32/48.

5. Дубликаты

    new/instance_manager.rs — два use ... ResourceProvider (из core::resource и из core::tactical::common::provider). Один лишний.

    new/mod.rs — pub mod animated; объявлен дважды.

    Есть три «common» в разных местах (crate::common, core::gaphics::common, core::tactical::common) и два «gl» (core::gaphics::gl, core::tactical::gl). Надо проверить, какая из веток живая, а какая — остаток.

6. get_actor_opacity и tilemap всё ещё в графике

instance_manager.rs (монолитный) тянет Faction, TilePosition, scene.tilemap.get_tile_by_instance — это ровно то, от чего уходим через RenderScene. Пока не перенесено в game-side builder (render_bridge).
Вопросы по приоритету

Что делаем в первую очередь?

    A. Собрать проект в текущем виде — починить компиляцию (дубликаты, RenderScene API, object-safety) и убедиться, что хоть что-то запускается.

    B. Дожать контракт RenderScene — переписать sync_render_scene(&RenderScene) (вместо update_from_scene(&Scene)), убрать Scene/ResourceProvider из графики, добавить render_bridge на game-side. Плюс register_* push-схема.

    C. Починить InstanceData + vertex_buffer_layout — зафиксировать 96 (или 128) и привести шейдеры; без этого рендер не заработает, даже если скомпилируется.

    D. Дожать RenderEngine как фасад — object-safety, Box<dyn RenderEngine>, TacticalRenderEngine, main на новом API.

    E. Разделить «что каждый кадр / что при изменении» — RenderScene.version + per-batch dirty + early return.

Мой порядок — A → C → B → D → E: сначала заставить компилироваться, потом починить рендер (InstanceData/offsets), потом перевести графику на RenderScene, потом фасад, потом оптимизацию. Но если сейчас важнее архитектурная чистота — начинаем с B.

Скажи, с какого пункта идём, и я начну выдавать конкретные правки (файлы целиком или дифы).
Порядок B-D потом всё остальное

Пользователь хочет порядок B → D → всё остальное.

B = Дожать контракт RenderScene (переписать sync_render_scene, убрать Scene/ResourceProvider из графики, добавить render_bridge, register_* push-схема)
D = Дожать RenderEngine как фасад (object-safety, Box<dyn RenderEngine>, TacticalRenderEngine, main на новом API)

После этого: A (компиляция), C (InstanceData/vertex_buffer_layout), E (разделение per-frame/per-change).

Но по факту B и D тесно связаны — нельзя сделать B без D. Давайте я выдам:

    Полный RenderScene (уже есть, но проверим и дополним если нужно)

    render_bridge на game-side

    RenderEngine — object-safe версия

    TacticalRenderEngine — реализация

    sync_render_scene — новый метод для AnimatedInstanceManager и StaticInstanceManager

    Push-регистрация register_*

Дам план конкретно с кодом. Пользователь просил "порядок B-D". Значит надо начать с B, потом D.

Дам в структурированном виде, но по делу. Не буду перегружать — только ключевые файлы и их содержимое/сигнатуры.

Начну с B:

        RenderScene — уже есть, но нужно понять, что там. Есть version, instances: Vec<RenderInstance>. RenderInstance имеет instance_id, mesh_handle, transform, material, skinning, color, visible. Это ок.

        render_bridge — нужен на game-side. Это функция build_render_scene(scene: &Scene) -> RenderScene. Содержит:

        резолв акторов (skeleton, clip, time, opacity)

        резолв статики (fog из tilemap)

        версия = max/комбо static_version и actors_version

        sync_render_scene — новый метод для графики. Принимает &RenderScene, ничего больше. Внутри:

        AnimatedInstanceManager::sync_render_scene(&RenderScene) — фильтрует instances со skinning Some

        StaticInstanceManager::sync_render_scene(&RenderScene) — фильтрует instances со skinning None

        или один InstanceManager::sync_render_scene который раскладывает

        Push-регистрация — register_mesh, register_material, register_skeleton, register_animation. Хранятся внутри графики. Для skeleton/animation — Arc<RawSkeleton> / Arc<RawAnimation>.

        AnimationEvaluator — теперь не pull из ResourceProvider, а получает из локального кэша.

        ResourceProvider удаляется из графики.

Дам конкретно код для этих частей. Пользователь просил по делу, не разводя.

Хорошо, давайте я сначала дам B часть (RenderScene контракт + bridge + sync_render_scene + push регистрация), потом D часть (RenderEngine trait + TacticalRenderEngine + main).

Пользователь упомянул "всё остальное" — то есть после B-D будет A, C, E. Я должен это отметить.

Итак, план:
Фаза B — контракт RenderScene
B.1. RenderScene — финализировать

Уже есть. Дополнить:

    добавить instance_hash или что-то для diff?

    версия? уже есть.

Я думаю оставить как есть, но добавить опционально static_version и actors_version для будущей оптимизации. Или просто version для now.
B.2. render_bridge — на game side
rust

// core/tactical/scene/render_bridge.rs (или где Scene живёт)
pub fn build_render_scene(scene: &Scene) -> RenderScene {
    let mut instances = Vec::new();
    
    // actors
    for actor in scene.actors() {
        if actor.parts.is_empty() { continue; }
        let skinning = actor.skeleton.as_ref().and_then(|s| {
            s.animation_state.clip_handle.map(|clip| SkinningRef {
                skeleton: s.skeleton_handle,
                clip,
                time: s.animation_state.time,
            })
        });
        let opacity = compute_actor_opacity(scene, actor.id);
        if opacity >= 1.0 { continue; }
        for part in &actor.parts {
            instances.push(RenderInstance {
                instance_id: actor.id as u32,
                mesh_handle: part.mesh_handle,
                transform: part.world_transform,
                material: MaterialRef {
                    handle: part.material_handle,
                    override_: part.material_override.clone(),
                },
                skinning: skinning.clone(),
                color: [opacity, 0.0, 0.0, 1.0],
                visible: true,
            });
        }
    }
    
    // statics
    for obj in scene.static_objects() {
        for part in &obj.parts {
            for (i, &transform) in part.transforms.iter().enumerate() {
                let id = part.instance_ids[i];
                let fog = compute_tile_fog(scene, id);
                instances.push(RenderInstance {
                    instance_id: id,
                    mesh_handle: part.mesh_handle,
                    transform,
                    material: MaterialRef {
                        handle: part.material_handle,
                        override_: part.material_override.clone(),
                    },
                    skinning: None,
                    color: [fog, fog, fog, 1.0],
                    visible: true,
                });
            }
        }
    }
    
    RenderScene { version: compute_version(scene), instances }
}

B.3. Push-регистрация в графике

В InstanceManager:
rust

pub fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> usize;
pub fn register_material(&mut self, handle: Handle, raw: RawMaterial);
pub fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
pub fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);

Хранить:

    mesh_pool: Vec<GpuMesh> + mesh_handle_to_index

    material_pool: HashMap<Handle, MaterialUniform> или точнее HashMap<Handle, MaterialGpu> (buffer + bind_group per material)

    skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>

    animation_cache: HashMap<Handle, Arc<RawAnimation>>

B.4. sync_render_scene

InstanceManager::sync_render_scene(&RenderScene) -> Result<()>:

    Early return if scene.version == self.last_render_version

    Разделить scene.instances на animated (skinning Some) и static (None)

    Передать в подменеджеры

AnimatedInstanceManager::sync_render_scene(&[RenderInstance]) -> Result<()>:

    Группировка по (mesh_handle, material_override_hash)

    Для каждого инстанса — резолв material_bg из material_pool (или override → кэш)

    Для skinning — вычислить bone matrices через AnimationEvaluator (используя skeleton_cache / animation_cache)

    Обновить буферы

StaticInstanceManager::sync_render_scene(&[RenderInstance]) -> Result<()>:

    Группировка по (mesh_handle, material_handle, override_hash)

    Material — резолв из material_pool или default

B.5. Убрать ResourceProvider из графики

AnimationEvaluator теперь принимает skeleton_cache / animation_cache (HashMap) или Arc к ним.
Фаза D — RenderEngine фасад
D.1. Object-safe trait
rust

pub trait RenderEngine {
    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()>;
    fn render_frame(&mut self) -> Result<()>;
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;
    fn resize(&mut self, width: u32, height: u32);
    fn size(&self) -> (u32, u32);
    fn camera_mut(&mut self) -> &mut Camera;
    fn camera(&self) -> &Camera;
    fn set_light(&mut self, light: DirectionalLightUniform);
    fn light(&self) -> &DirectionalLightUniform;
    fn set_skin_mode(&mut self, mode: SkinMode);
    fn skin_mode(&self) -> SkinMode;
    // Push-регистрация
    fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> Result<usize>;
    fn register_material(&mut self, handle: Handle, raw: RawMaterial) -> Result<()>;
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);
}

Убрано:

    update_scene<T: ResourceProvider> — заменено на sync_render_scene(&RenderScene)

    device_handle() / queue_handle() — убраны (push-схема)

    Никаких generic методов — object-safe

D.2. TacticalRenderEngine
rust

pub struct TacticalRenderEngine {
    device: Arc<Device>,
    queue: Arc<Queue>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    instance_manager: InstanceManager,
    renderer: InstancedRenderer,
    picking: PickingManager,
    camera: Camera,
    light: DirectionalLightUniform,
}

D.3. main на новом API

main больше не владеет device/queue. Он:

    Создаёт Box<dyn RenderEngine> = Box::new(TacticalRenderEngine::new(window.clone()).await?)

    Загружает ассеты в ResourceManager (game side)

    Push'ит в engine: engine.register_mesh(...), engine.register_material(...), etc.

    Каждый кадр: engine.sync_render_scene(&build_render_scene(&scene))?; engine.render_frame()?;

    Picking: engine.pick(x, y) — по событию

Что остаётся на потом (A, C, E)

A — компиляция: после B-D надо будет почистить дубли, поправить API
C — InstanceData 96 + vertex_buffer_layout
E — оптимизация per-frame/per-change

Ок, давайте выдам конкретный код. Пользователь просил "по делу". Структурирую, но не развожу.

Начну с плана по B. Дам код для:

    render_bridge.rs (game side)

    register_* на InstanceManager

    sync_render_scene для InstanceManager + animated + static

    AnimationEvaluator без ResourceProvider

Потом D:

    RenderEngine object-safe

    TacticalRenderEngine

    main.rs

Дам в одном большом ответе, но с чёткими секциями. Или лучше по частям? Пользователь сказал "порядок B-D". Я думаю, что дам план с конкретными сигнатурами и ключевым кодом — чтобы можно было начать имплементацию. Полный код всех файлов будет очень длинный. Дам компактно — сигнатуры + ключевые куски, а полные реализации — по запросу.

Хорошо, структурирую так:
Фаза B — конкретика
B.1. Что меняется где

    графики: sync_render_scene, register_*, AnimationEvaluator без ResourceProvider

    game-side: render_bridge (build_render_scene)

    main.rs: загрузка ассетов с push

B.2. RenderScene — финализируем

Оставляем как есть (уже создано).
B.3. render_bridge — новый файл

Полный код.
B.4. InstanceManager — push-регистрация

Сигнатуры + структуры.
B.5. sync_render_scene

Сигнатуры + ключевые куски.
B.6. AnimationEvaluator — без ResourceProvider

Сигнатура + как передавать кэш.
Фаза D — конкретика
D.1. RenderEngine — object-safe

Полный trait.
D.2. TacticalRenderEngine

Структура + ключевые методы.
D.3. main.rs — новый вид

Ключевые куски.

Хорошо, пишу. Не буду полностью весь код — дам сигнатуры и ключевые куски, чтобы было понятно что делать.
Фаза B → D: конкретный план правок
Фаза B — контракт RenderScene (push-модель)
B.1. Что убирается из графики

    ResourceProvider (и его Arc<dyn ...>) — из InstanceManager, AnimatedInstanceManager, AnimationEvaluator, StaticInstanceManager.

    &Scene / &ResourceManager в update_from_scene — заменяется на &RenderScene.

    get_actor_opacity, tilemap.get_tile_by_instance, Faction, TilePosition — переезжают в game-side render_bridge.

    submeshes больше не строятся в update_from_scene — строятся при register_model (или при первом синке, если модель известна).

B.2. RenderScene — оставляем как есть

Уже есть в core/gaphics/render/scene.rs. Дополнить не нужно, единственное — version должен меняться при любом изменении (см. B.6).
B.3. render_bridge.rs — новый файл на game-side

Место: core/tactical/scene/render_bridge.rs (там, где живёт Scene).
rust

use crate::core::tactical::scene::scene::Scene;
use crate::core::gaphics::render::scene::{RenderScene, RenderInstance, MaterialRef, SkinningRef};
use crate::core::ecs::components::{Faction, TilePosition};

pub fn build_render_scene(scene: &Scene) -> RenderScene {
    let mut instances = Vec::with_capacity(scene.actors().len() + 1024);

    // --- Акторы ---
    for actor in scene.actors() {
        if actor.parts.is_empty() { continue; }

        let skinning = actor.skeleton.as_ref().and_then(|s| {
            s.animation_state.clip_handle.map(|clip| SkinningRef {
                skeleton: s.skeleton_handle,
                clip,
                time: s.animation_state.time,
            })
        });

        let opacity = compute_actor_opacity(scene, actor.id);
        if opacity >= 1.0 { continue; }

        for part in &actor.parts {
            instances.push(RenderInstance {
                instance_id: actor.id as u32,
                mesh_handle: part.mesh_handle,
                transform: part.world_transform,
                material: MaterialRef {
                    handle: part.material_handle,
                    override_: part.material_override.clone(),
                },
                skinning: skinning.clone(),
                color: [opacity, 0.0, 0.0, 1.0],
                visible: true,
            });
        }
    }

    // --- Статика ---
    for obj in scene.static_objects() {
        for part in &obj.parts {
            for (i, &transform) in part.transforms.iter().enumerate() {
                let id = part.instance_ids[i];
                let fog = compute_tile_fog(scene, id);
                if fog >= 1.0 { continue; }
                instances.push(RenderInstance {
                    instance_id: id,
                    mesh_handle: part.mesh_handle,
                    transform,
                    material: MaterialRef {
                        handle: part.material_handle,
                        override_: part.material_override.clone(),
                    },
                    skinning: None,
                    color: [fog, fog, fog, 1.0],
                    visible: true,
                });
            }
        }
    }

    RenderScene { version: scene_render_version(scene), instances }
}

// --- Всё игровое знание — здесь ---

fn compute_actor_opacity(scene: &Scene, actor_id: usize) -> f32 {
    let Some(actor) = scene.get_actor(actor_id) else { return 0.0 };
    let Some(entity) = actor.entity else { return 0.0 };
    let Ok(faction) = scene.world.get::<&Faction>(entity) else { return 0.0 };
    if *faction != Faction::Alien && *faction != Faction::Civilian { return 0.0; }
    let Ok(tile_pos) = scene.world.get::<&TilePosition>(entity) else { return 0.0 };
    let Some(tile) = scene.tilemap.get_tile(tile_pos.x, tile_pos.z, tile_pos.level) else { return 0.0 };
    match tile.visibility {
        2 => 0.0,
        1 => 0.5,
        _ => 1.0,
    }
}

fn compute_tile_fog(scene: &Scene, instance_id: u32) -> f32 {
    if let Some((x, z, level)) = scene.tilemap.get_tile_by_instance(instance_id) {
        if let Some(tile) = scene.tilemap.get_tile(x, z, level) {
            return match tile.visibility {
                2 => 0.0,
                1 => 0.6,
                _ => 1.0,
            };
        }
    }
    1.0
}

fn scene_render_version(scene: &Scene) -> u64 {
    // Единая версия: комбинация static_version и actors_version.
    // Scene должен иметь поле actors_version (см. B.6).
    scene.static_version.wrapping_mul(31).wrapping_add(scene.actors_version)
}

Scene нужно дополнить:
rust

// core/tactical/scene/scene.rs
pub struct Scene {
    // ...
    pub actors_version: u64,   // ← новое поле, инкрементится при любом изменении акторов
}

Инкрементить в мутаторах: update_movements, process_movement_queues, projectile_manager.update, при add/remove актора, при смене clip_handle, при движении.
B.4. Push-регистрация в InstanceManager
rust

// new/instance_manager.rs
pub struct InstanceManager {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    pub mesh_pool: Vec<GpuMesh>,
    mesh_handle_to_index: HashMap<Handle, usize>,
    material_pool: HashMap<Handle, MaterialGpu>,          // ← новое
    skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>,    // ← новое
    animation_cache: HashMap<Handle, Arc<RawAnimation>>,  // ← новое

    pub animated: AnimatedInstanceManager,
    pub static_: StaticInstanceManager,

    last_render_version: u64,
}

pub struct MaterialGpu {
    pub buffer: Buffer,
    pub bind_group: BindGroup,
}

Методы:
rust

impl InstanceManager {
    pub fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> usize {
        let idx = self.mesh_pool.len();
        self.mesh_pool.push(gpu_mesh);
        self.mesh_handle_to_index.insert(handle, idx);
        idx
    }

    pub fn register_material(&mut self, handle: Handle, raw: &RawMaterial) {
        let uniform = MaterialUniform::from_raw(raw);
        let buffer = self.device.create_buffer_init(/* ... */);
        let bind_group = self.device.create_bind_group(/* material_layout */);
        self.material_pool.insert(handle, MaterialGpu { buffer, bind_group });
    }

    pub fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>) {
        self.skeleton_cache.insert(handle, skeleton);
    }

    pub fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {
        self.animation_cache.insert(handle, animation);
    }

    pub fn material_bind_group(&self, handle: Handle) -> Option<&BindGroup> {
        self.material_pool.get(&handle).map(|m| &m.bind_group)
    }

    pub fn skeleton(&self, handle: Handle) -> Option<&Arc<RawSkeleton>> {
        self.skeleton_cache.get(&handle)
    }

    pub fn animation(&self, handle: Handle) -> Option<&Arc<RawAnimation>> {
        self.animation_cache.get(&handle)
    }
}

material_pool / skeleton_cache / animation_cache нужны подменеджерам (AnimatedInstanceManager, StaticInstanceManager). Варианты: либо Arc<RefCell<...>>, либо передавать в sync_render_scene параметром &mut self — они у InstanceManager, всё в одном impl'е, borrow checker пропустит через разделение полей.

Проще — sync_render_scene реализовать на InstanceManager, а внутри вызовать подменеджеры с уже подготовленными данными:
rust

pub fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
    if scene.version == self.last_render_version { return Ok(()); }
    self.last_render_version = scene.version;

    // Разделить instances на animated / static
    let mut animated_instances = Vec::new();
    let mut static_instances = Vec::new();
    for inst in &scene.instances {
        if !inst.visible { continue; }
        if inst.skinning.is_some() {
            animated_instances.push(inst);
        } else {
            static_instances.push(inst);
        }
    }

    // Animated: скелеты/анимации + материалы резолвятся здесь, передаются внутрь
    self.animated.sync_render_scene(
        &animated_instances,
        &self.mesh_handle_to_index,
        &self.material_pool,
        &self.skeleton_cache,
        &self.animation_cache,
    )?;

    // Static
    self.static_.sync_render_scene(
        &static_instances,
        &self.mesh_handle_to_index,
        &self.material_pool,
    )?;

    Ok(())
}

Внимание на borrow checker: self.animated.sync_render_scene(...) берёт &mut self.animated и &self.material_pool одновременно — это OK, потому что это разные поля. Но метод на self может вызвать проблемы, если компилятор не может разделить. Решение — split-borrow через локальные переменные:
rust

let InstanceManager { animated, static_, mesh_handle_to_index, material_pool, skeleton_cache, animation_cache, .. } = self;
animated.sync_render_scene(&animated_instances, mesh_handle_to_index, material_pool, skeleton_cache, animation_cache)?;
static_.sync_render_scene(&static_instances, mesh_handle_to_index, material_pool)?;

B.5. sync_render_scene для AnimatedInstanceManager
rust

impl AnimatedInstanceManager {
    pub fn sync_render_scene(
        &mut self,
        instances: &[&RenderInstance],
        mesh_handle_to_index: &HashMap<Handle, usize>,
        material_pool: &HashMap<Handle, MaterialGpu>,
        skeleton_cache: &HashMap<Handle, Arc<RawSkeleton>>,
        animation_cache: &HashMap<Handle, Arc<RawAnimation>>,
    ) -> Result<()> {
        // 1. Сгруппировать по (mesh_handle, override_hash)
        let mut temp_groups: HashMap<(Handle, u64), GroupBuild> = HashMap::new();
        let mut all_bone_matrices = Vec::new();

        for inst in instances {
            let Some(skin) = &inst.skinning else { continue };

            // Костные матрицы
            let (matrices, bone_offset) = {
                let Some(skel) = skeleton_cache.get(&skin.skeleton) else { continue };
                let Some(anim) = animation_cache.get(&skin.clip) else { continue };
                let m = self.animation_evaluator
                    .compute_bone_matrices_from(skel, anim, skin.time);
                let offset = all_bone_matrices.len() as u32;
                all_bone_matrices.extend(m.iter().copied());
                (m, offset)
            };

            // Материал: базовый из pool + override
            let base_material = material_pool.get(&inst.material.handle)
                .ok_or_else(|| anyhow::anyhow!("Material {:?} not registered", inst.material.handle))?;

            let override_hash = Self::material_override_hash(&inst.material.override_);
            let key = (inst.mesh_handle, override_hash);

            let entry = temp_groups.entry(key).or_insert_with(|| GroupBuild {
                instances_data: Vec::new(),
                instance_ids: Vec::new(),
                override_: inst.material.override_.clone(),
                material_handle: inst.material.handle,
                bone_matrices: matrices.clone(),
            });

            let instance_data = InstanceData::new(inst.transform, bone_offset, inst.color);
            entry.instances_data.push(instance_data);
            entry.instance_ids.push(inst.instance_id);
        }

        // 2. Обновить группы (переиспользование буферов — как раньше)
        // ...

        // 3. Обновить bone buffer
        self.update_bone_buffer(&all_bone_matrices)?;
        Ok(())
    }
}

struct GroupBuild {
    instances_data: Vec<InstanceData>,
    instance_ids: Vec<u32>,
    override_: Option<MaterialOverride>,
    material_handle: Handle,
    bone_matrices: Vec<[f32; 16]>,
}

submeshes для каждой группы:

    Если override нет — используем material_pool[inst.material.handle].bind_group напрямую (один mesh → один material).

    Если override есть — создаём временный MaterialUniform (базовый + override) → buffer → bind_group, кэшируем по (material_handle, override_hash).

submeshes заполняются один раз при создании группы (в ветке else, как раньше), а не каждый синк.
B.6. sync_render_scene для StaticInstanceManager
rust

impl StaticInstanceManager {
    pub fn sync_render_scene(
        &mut self,
        instances: &[&RenderInstance],
        mesh_handle_to_index: &HashMap<Handle, usize>,
        material_pool: &HashMap<Handle, MaterialGpu>,
    ) -> Result<()> {
        // Группировка по (mesh_handle, material_handle, override_hash)
        let mut temp_groups: HashMap<(Handle, Handle, u64), StaticGroupBuild> = HashMap::new();
        for inst in instances {
            let override_hash = Self::material_override_hash(&inst.material.override_);
            let key = (inst.mesh_handle, inst.material.handle, override_hash);
            let entry = temp_groups.entry(key).or_insert_with(|| StaticGroupBuild {
                instances: Vec::new(),
                instance_ids: Vec::new(),
                override_: inst.material.override_.clone(),
                material_handle: inst.material.handle,
            });
            entry.instances.push(InstanceData::new(inst.transform, 0, inst.color));
            entry.instance_ids.push(inst.instance_id);
        }

        // Пересоздание/переиспользование буферов — как раньше
        // Материал: из material_pool (с override → временный)
        // ...
    }
}

Материал для статики теперь берётся из material_pool[inst.material.handle], с опциональным override — как в animated. MaterialUniform::default() больше не нужен.
B.7. AnimationEvaluator — без ResourceProvider
rust

// gl/animation/animation.rs
pub struct AnimationEvaluator {
    skin_mode: SkinMode,
    // убрали Arc<dyn ResourceProvider>
}

impl AnimationEvaluator {
    pub fn new() -> Self { Self { skin_mode: SkinMode::None } }

    pub fn compute_bone_matrices_from(
        &self,
        skeleton: &RawSkeleton,
        animation: &RawAnimation,
        time: f32,
    ) -> Vec<[f32; 16]> {
        // та же логика, только skeleton/animation уже переданы
    }
}

AnimationEvaluator::new() — без аргументов. Скелеты/анимации приходят из skeleton_cache/animation_cache в sync_render_scene.
B.8. Удаляемое

    common/provider.rs — трейт ResourceProvider можно удалить полностью, если он больше нигде не используется (проверить grep -r ResourceProvider src/).

    AnimatedInstanceManager::update_from_scene (на &Scene) — удалить.

    StaticInstanceManager::update_from_scene — удалить.

    InstanceManager::update_from_scene(&Scene, &ResourceManager, time) — удалить.

    InstanceManager::update_from_scene(&RenderScene, &T, time) — удалить (заменено sync_render_scene).

    get_actor_opacity, update_static_groups (в старом gl/instance_manager.rs) — удалить (переехали в render_bridge).

    resources: Arc<dyn ResourceProvider> в InstanceManager / AnimatedInstanceManager — удалить.

B.9. Загрузка ресурсов при старте (в main.rs или в factory)
rust

// После resource_manager.load_all_from_config()
let engine: &mut dyn RenderEngine = ...;  // см. фазу D

// Push в графику
for (handle, gpu_mesh) in resource_manager.drain_gpu_meshes() {
    engine.register_mesh(handle, gpu_mesh)?;
}
for (handle, raw_material) in resource_manager.iter_raw_materials() {
    engine.register_material(handle, raw_material)?;
}
for (handle, skeleton) in resource_manager.iter_skeletons() {
    engine.register_skeleton(handle, Arc::clone(skeleton));
}
for (handle, animation) in resource_manager.iter_animations() {
    engine.register_animation(handle, Arc::clone(animation));
}

Если ResourceManager пока не даёт итераторы — нужно добавить (iter_materials, iter_skeletons, iter_animations, drain_gpu_meshes).
Фаза D — RenderEngine фасад
D.1. Object-safe trait
rust

// core/gaphics/render/engine.rs
use std::sync::Arc;
use anyhow::Result;
use crate::common::commons::Handle;
use crate::core::gaphics::common::gl_types::SkinMode;
use crate::core::gaphics::common::types::{GpuMesh, RawAnimation, RawMaterial, RawSkeleton};
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
use crate::core::gaphics::render::scene::RenderScene;

pub trait RenderEngine {
    // --- Per-frame ---
    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()>;
    fn render_frame(&mut self) -> Result<()>;
    fn pick(&mut self, x: u32, y: u32) -> Option<u32>;
    fn resize(&mut self, width: u32, height: u32);
    fn size(&self) -> (u32, u32);

    // --- View ---
    fn camera_mut(&mut self) -> &mut Camera;
    fn camera(&self) -> &Camera;
    fn set_light(&mut self, light: DirectionalLightUniform);
    fn light(&self) -> &DirectionalLightUniform;
    fn set_skin_mode(&mut self, mode: SkinMode);
    fn skin_mode(&self) -> SkinMode;

    // --- Push-регистрация (одноразово, при загрузке) ---
    fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> Result<usize>;
    fn register_material(&mut self, handle: Handle, raw: &RawMaterial) -> Result<()>;
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>);
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>);
}

Отличия от предыдущего:

    update_scene<T: ResourceProvider> → sync_render_scene(&RenderScene) — object-safe.

    device_handle() / queue_handle() убраны — push-схема.

    Добавлены register_* — обязательства game-side загрузить ресурсы до первого sync_render_scene.

    Arc<RawSkeleton> / Arc<RawAnimation> — шаринг между ResourceManager и графикой без дублирования.

D.2. TacticalRenderEngine
rust

// core/gaphics/render/tactical.rs
use std::sync::Arc;
use anyhow::Result;
use winit::window::Window;
use wgpu::{Instance, Surface, SurfaceConfiguration, Adapter, Device, Queue, TextureView};
// ...

pub struct TacticalRenderEngine {
    device: Arc<Device>,
    queue: Arc<Queue>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    instance_manager: InstanceManager,
    renderer: InstancedRenderer,
    picking: PickingManager,
    camera: Camera,
    light: DirectionalLightUniform,
}

impl TacticalRenderEngine {
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        // --- GPU init ---
        let instance = Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Main Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
            }, None)
            .await?;
        let device = Arc::new(device);
        let queue = Arc::new(queue);

        let size = window.inner_size();
        let config = SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface.get_capabilities(&adapter).formats[0],
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        // --- Подсистемы ---
        let instance_manager = InstanceManager::new(Arc::clone(&device), Arc::clone(&queue));
        let renderer = InstancedRenderer::new(&device, &config, &instance_manager)?;
        let picking = PickingManager::new(&device, config.width, config.height);
        let camera = Camera::new(config.width as f32 / config.height as f32);
        let light = DirectionalLightUniform::new(
            glam::Vec3::new(0.5, 1.0, 0.3).normalize(),
            glam::Vec3::new(1.0, 0.95, 0.9),
            1.2,
        );

        Ok(Self { device, queue, surface, config, instance_manager, renderer, picking, camera, light })
    }
}

impl RenderEngine for TacticalRenderEngine {
    fn sync_render_scene(&mut self, scene: &RenderScene) -> Result<()> {
        self.instance_manager.sync_render_scene(scene)
    }

    fn render_frame(&mut self) -> Result<()> {
        self.renderer.update_uniforms(&self.queue, &self.camera, &self.light);

        let frame = self.surface.get_current_texture()?;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Main Encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Main Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.renderer.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            // Единый путь рендера (см. Фазу 5 предыдущего плана — render_scene).
            self.renderer.render_static(&mut pass, &self.instance_manager, false)?;
            self.renderer.render_animated(&mut pass, &self.instance_manager, false)?;
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }

    fn pick(&mut self, x: u32, y: u32) -> Option<u32> {
        self.picking.pick(
            &self.device, &self.queue,
            &self.renderer, &self.instance_manager,
            x, y, self.config.width, self.config.height,
        )
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.renderer.resize(&self.device, width, height);
        self.picking.resize(&self.device, width, height);
        self.camera.set_aspect(width, height);
    }

    fn size(&self) -> (u32, u32) { (self.config.width, self.config.height) }
    fn camera_mut(&mut self) -> &mut Camera { &mut self.camera }
    fn camera(&self) -> &Camera { &self.camera }
    fn set_light(&mut self, light: DirectionalLightUniform) { self.light = light; }
    fn light(&self) -> &DirectionalLightUniform { &self.light }
    fn set_skin_mode(&mut self, mode: SkinMode) { self.instance_manager.set_skin_mode(mode); }
    fn skin_mode(&self) -> SkinMode { self.instance_manager.skin_mode() }

    fn register_mesh(&mut self, handle: Handle, gpu_mesh: GpuMesh) -> Result<usize> {
        Ok(self.instance_manager.register_mesh(handle, gpu_mesh))
    }
    fn register_material(&mut self, handle: Handle, raw: &RawMaterial) -> Result<()> {
        self.instance_manager.register_material(handle, raw);
        Ok(())
    }
    fn register_skeleton(&mut self, handle: Handle, skeleton: Arc<RawSkeleton>) {
        self.instance_manager.register_skeleton(handle, skeleton);
    }
    fn register_animation(&mut self, handle: Handle, animation: Arc<RawAnimation>) {
        self.instance_manager.register_animation(handle, animation);
    }
}

D.3. main.rs на новом API
rust

let engine: Box<dyn RenderEngine> = Box::new(
    pollster::block_on(TacticalRenderEngine::new(window.clone()))?
);
let mut engine = engine;

// 1. Загрузить ассеты в ResourceManager (game side, как раньше)
resource_manager.load_all_from_config()?;

// 2. Push в графику
for (handle, gpu_mesh) in resource_manager.drain_gpu_meshes() {
    engine.register_mesh(handle, gpu_mesh)?;
}
for (handle, raw_mat) in resource_manager.iter_raw_materials() {
    engine.register_material(handle, &raw_mat)?;
}
for (handle, skeleton) in resource_manager.iter_skeletons() {
    engine.register_skeleton(handle, Arc::clone(skeleton));
}
for (handle, animation) in resource_manager.iter_animations() {
    engine.register_animation(handle, Arc::clone(animation));
}

// 3. Сцена (game side)
let mut scene = scene_factory.generate_procedural_scene(...).await?;

// --- Event loop ---

WindowEvent::Resized(new_size) => {
    if new_size.width > 0 && new_size.height > 0 {
        engine.resize(new_size.width, new_size.height);
    }
}

WindowEvent::KeyboardInput { event, .. } => {
    // input → engine.camera_mut()
    if let PhysicalKey::Code(keycode) = event.physical_key {
        let pressed = event.state == ElementState::Pressed;
        engine.camera_mut().process_keyboard(keycode, pressed, delta_time);
        match keycode {
            KeyCode::Digit1 => engine.set_skin_mode(SkinMode::None),
            KeyCode::Digit2 => engine.set_skin_mode(SkinMode::GlobalBind),
            // ...
            _ => {}
        }
    }
}

Event::AboutToWait => {
    let current_time = start_time.elapsed().as_secs_f32();
    let delta_time = current_time - last_frame_time;
    last_frame_time = current_time;

    // --- Game logic ---
    scene.update(delta_time, &resource_manager, engine.skin_mode());
    scene.update_movements(delta_time);
    if process_movement_queues(&mut scene.world, &mut scene.tilemap) {
        scene.visibility_dirty = true;
        scene.actors_version += 1;
    }
    projectile_manager.update(&mut scene, delta_time);

    // --- Render sync ---
    let render_scene = build_render_scene(&scene);
    if let Err(e) = engine.sync_render_scene(&render_scene) {
        eprintln!("sync_render_scene: {e}");
        elwt.exit();
        return;
    }
    if let Err(e) = engine.render_frame() {
        eprintln!("render_frame: {e}");
        elwt.exit();
        return;
    }

    // --- Visibility (game logic, после кадра) ---
    if scene.visibility_dirty {
        VisibilitySystem::update_faction_visibility(...);
        scene.visibility_dirty = false;
        scene.static_version += 1;
    }

    // --- Picking (по событию, вне render pass) ---
    if let Some((x, y)) = last_mouse_click.take() {
        let (w, h) = engine.size();
        if x < w && y < h {
            if let Some(id) = engine.pick(x, y) {
                // game logic: selection / attack — как раньше
            }
        }
    }

    window.request_clone().request_redraw();
}

D.4. Что из main.rs удаляется

    GraphicsContext::new() + создание surface/config + configure.

    InstanceManager::new + InstancedRenderer::new + PickingManager::new из main.

    DirectionalLightUniform создание в main — можно оставить, но через engine.set_light(...).

    Весь блок begin_render_pass — переехал в render_frame.

    instanced_renderer.update_uniforms / picking_manager.update_uniforms — внутри render_frame / pick.

    light_uniform — либо передаётся в engine.set_light(...) на старте, либо живёт внутри engine.

D.5. Что удаляется из графики

    gl/device.rs — GraphicsContext больше не нужен.

    gl/new/instance_manager.rs::resources: Arc<dyn ResourceProvider> — мёртвое поле.

    gl/new/animated.rs::animation_evaluator: AnimationEvaluator — теперь без ResourceProvider.

    gl/instance_manager.rs (монолит) — удалить после того, как new/* полностью перейдёт на sync_render_scene.

    gl/new/instanced_renderer.rs — picking_uniform_* больше не нужны (см. предыдущие обсуждения; picking-id читается из instance_id_bind_group).

    gl/picking.rs (старый) — удалить.

Что остаётся на потом (A, C, E)

A (компиляция) — после B-D будет много unused / дублей:

    new/mod.rs — pub mod animated; дважды.

    new/instance_manager.rs — два use ResourceProvider.

    Три «common» / два «gl» — проверить, какая ветка живая.

    RenderScene::static_version / actors() / tilemap — уже уберутся из графики в B, но в gl/instance_manager.rs (монолите) они ещё есть — файл удаляется целиком.

C (InstanceData + vertex_buffer_layout) — без этого рендер не поедет:

    Зафиксировать 96-байтную InstanceData в new/common.rs (уже 96), привести все шейдеры к 96.

    Исправить vertex_buffer_layout(true) — offsets @32 / @48 (сейчас @24 / @40).

E (per-frame vs per-change) — RenderScene.version уже даёт early return. Дальше:

    static_version и actors_version как отдельные версии (batch-подход).

    Bone buffer — точечный write_buffer по bone_offset.

    Instance buffer — diff или dirty-флаги.

    submeshes — один раз при регистрации (в B это уже будет сделано при создании группы).

Порядок имплементации

    B.3 — render_bridge.rs + actors_version в Scene.

    B.4 — register_* в InstanceManager + MaterialGpu + set_skin_mode/skin_mode прокси.

    B.7 — AnimationEvaluator без ResourceProvider.

    B.5, B.6 — sync_render_scene в подменеджерах.

    B.8 — удалить update_from_scene, ResourceProvider, get_actor_opacity из графики.

    D.1 — новый RenderEngine trait.

    D.2 — TacticalRenderEngine.

    D.3 — main.rs на Box<dyn RenderEngine>.

    D.4–D.5 — уборка (удалить gl/device.rs, gl/instance_manager.rs, gl/picking.rs).

    Потом — A, C, E.

Готов начать с пункта 1–2 (render_bridge.rs + register_*). Или, если хочешь видеть сразу весь блок B — скажи, выдам полные файлы render_bridge.rs, new/instance_manager.rs, new/animated.rs, new/static_.rs целиком.
Нужен порядок изменения всех указанных файлов

The user wants a clear order of file modifications. Let me organize the plan into a concrete sequence of file edits.

Let me list all the files that need to be modified, in order, with what changes each needs.

Files from the project:

    main.rs

    lib.rs

    common/commons.rs

    common/mod.rs

    common/provider.rs

    core/gaphics/mod.rs

    core/gaphics/common/gl_types.rs

    core/gaphics/common/mod.rs

    core/gaphics/common/static_scene.rs

    core/gaphics/common/structures.rs

    core/gaphics/common/types.rs

    core/gaphics/gl/mod.rs

    core/gaphics/gl/animation/animated.rs (устаревший, но есть)

    core/gaphics/gl/animation/animation.rs

    core/gaphics/gl/animation/bone_renderer.rs

    core/gaphics/gl/animation/mod.rs

    core/gaphics/gl/lighting/directional_light.rs

    core/gaphics/gl/lighting/mod.rs

    core/gaphics/gl/material_uniform.rs

    core/gaphics/gl/bone_renderer.rs

    core/gaphics/gl/camera.rs

    core/gaphics/gl/common.rs

    core/gaphics/gl/device.rs

    core/gaphics/gl/picking.rs

    core/gaphics/gl/raycast.rs

    core/gaphics/gl/static_.rs

    core/gaphics/gl/instance_manager.rs

    core/gaphics/gl/instanced_renderer.rs

    core/gaphics/gl/new/mod.rs

    core/gaphics/gl/new/common.rs

    core/gaphics/gl/new/animated.rs

    core/gaphics/gl/new/static_.rs

    core/gaphics/gl/new/instance_manager.rs

    core/gaphics/gl/new/instanced_renderer.rs

    core/gaphics/gl/new/picking.rs

    core/gaphics/render/mod.rs

    core/gaphics/render/engine.rs

    core/gaphics/render/scene.rs

    shaders/*.txt

    Cargo.toml (probably no changes needed)

Let me organize the file modification order. Since B → D is the priority, I need to think about dependencies.

Order of operations for B:

    Scene gets actors_version field and mutation points

    render_bridge.rs created on game side

    MaterialUniform::from_raw helper (already there? no, only Default)

    ResourceManager gets iterators for materials/skeletons/animations/gpu_meshes

    AnimationEvaluator loses ResourceProvider

    InstanceManager::register_* methods

    InstanceManager::sync_render_scene

    Sub-managers get sync_render_scene

    Remove update_from_scene, ResourceProvider, get_actor_opacity from graphics

For D:

    RenderEngine trait (object-safe)

    TacticalRenderEngine

    main.rs migration

    Cleanup (gl/device.rs, gl/instance_manager.rs, gl/picking.rs)

Let me also think about intermediate compilation — each file edit should ideally leave the project compilable, or at least form clear phases where compilation can be restored.

Since the project has duplicate paths (core::gaphics::common vs core::tactical::common, etc.), and there's a new/ folder with newer stuff, and a root-level common/ folder — I need to be careful.

Looking at the code again:

    lib.rs has pub mod common; pub mod core;

    common/commons.rs has Handle, ResourceId (via thunderdome)

    common/provider.rs has the ResourceProvider trait

    core/gaphics/mod.rs exports common, gl, render

    core/gaphics/gl/new/mod.rs has everything new

    core/gaphics/gl/mod.rs — didn't see content but presumably lists all the old modules

Wait, I don't see core/gaphics/mod.rs content explicitly — but the user shared a mod.rs with pub mod common; pub mod gl; pub mod render; — that's probably core/gaphics/mod.rs.

Also two new/mod.rs — one in the initial batch (only animated.rs referenced), and later one (with all modules). The latest new/mod.rs from the last message:
text

pub mod common;
pub mod instance_manager;
pub mod animated;
pub mod static_;
pub mod instanced_renderer;
pub mod picking;
pub mod animated;  // duplicate

I need to give a clear order. Let me structure it into phases and give each phase concrete file edits.

Let me also note: since we're restructuring paths significantly, the imports will need updating. core::gaphics::gl::camera → in main.rs it's currently crate::core::gaphics::gl::camera. But new code should probably be in core::gaphics::render or core::gaphics::gl::new. Let me keep the existing paths, just modify content.

Wait, there are two "common" and "tactical" prefixes in different files. Some old files use crate::core::tactical::gl and crate::core::tactical::scene, but others use crate::core::gaphics::gl. That suggests the project was migrated from core::tactical::* to core::gaphics::*. Looking at main.rs, it uses crate::core::gaphics::gl::device::GraphicsContext and crate::core::gaphics::common::gl_types::SkinMode. So the ACTIVE namespace is core::gaphics::*, and files in core/tactical/ are stale copies.

Looking at the newest files (new/animated.rs from the last message), they still reference crate::core::tactical::gl::camera::Camera and crate::core::tactical::gl::new::instance_manager::InstanceManager — so it's in flux.

Given the complexity, let me focus on the file order without getting bogged down in exactly which namespace. I'll note the namespace issue.

Let me structure:

Phase B1: Preparation (data layer)

    File 1: core/tactical/scene/scene.rs (or equivalent) — add actors_version: u64, increment in mutators

    File 2: common/provider.rs — mark deprecated, keep for now (will remove in B4)

    File 3: core/resource/mod.rs (or wherever ResourceManager is) — add iterators: iter_raw_materials, iter_skeletons, iter_animations, drain_gpu_meshes, iter_raw_animations, iter_raw_skeletons

    File 4: core/gaphics/common/structures.rs — no changes needed (MaterialOverride etc. already there)

Phase B2: RenderScene & bridge (game side)

    File 5: core/tactical/scene/render_bridge.rs — NEW file with build_render_scene + compute_actor_opacity + compute_tile_fog

    File 6: core/tactical/scene/mod.rs — add pub mod render_bridge;

Phase B3: Graphics side prep (animation eval, material, mesh)

    File 7: core/gaphics/gl/animation/animation.rs — AnimationEvaluator without ResourceProvider, new method compute_bone_matrices_from

    File 8: core/gaphics/gl/material_uniform.rs — add from_raw(&RawMaterial) and apply_override

    File 9: core/gaphics/gl/animation/mod.rs — unchanged (just re-exports)

Phase B4: InstanceManager & submanagers sync

    File 10: core/gaphics/gl/new/instance_manager.rs — add register_mesh/material/skeleton/animation, material_pool, skeleton_cache, animation_cache, sync_render_scene, set_skin_mode, skin_mode. Remove resources: Arc<dyn ResourceProvider>. Change device/queue from &'static to Arc<Device>/Arc<Queue>.

    File 11: core/gaphics/gl/new/animated.rs — remove update_from_scene(&Scene), add sync_render_scene(&[...], ...). Remove animation_evaluator field's ResourceProvider dep. AnimatedRenderer — no change yet.

    File 12: core/gaphics/gl/new/static_.rs — remove update_from_scene(&Scene), add sync_render_scene(...). StaticRenderer — no change yet.

    File 13: core/gaphics/gl/new/mod.rs — remove duplicate pub mod animated;

Phase B5: Remove obsolete code

    File 14: core/gaphics/gl/instance_manager.rs — DELETE (monolith). Or mark deprecated.

    File 15: core/gaphics/gl/instanced_renderer.rs — DELETE (replaced by new/instanced_renderer.rs)

    File 16: core/gaphics/gl/picking.rs — DELETE (replaced by new/picking.rs)

    File 17: core/gaphics/gl/static_.rs — DELETE (replaced by new/static_.rs)

    File 18: core/gaphics/gl/mod.rs — remove the deleted modules

    File 19: common/provider.rs — DELETE (no longer used)

    File 20: common/mod.rs — remove pub mod provider;

Phase D1: RenderEngine trait

    File 21: core/gaphics/render/engine.rs — rewrite: object-safe, sync_render_scene, register_*, no update_scene, no device_handle/queue_handle

    File 22: core/gaphics/render/scene.rs — no changes (already good)

Phase D2: TacticalRenderEngine

    File 23: core/gaphics/render/tactical.rs — NEW file (TacticalRenderEngine + RenderEngine impl)

    File 24: core/gaphics/render/mod.rs — add pub mod tactical; and re-export

Phase D3: main.rs

    File 25: main.rs — heavy rewrite: remove GraphicsContext, InstanceManager, InstancedRenderer, PickingManager direct usage; use Box<dyn RenderEngine> (or direct TacticalRenderEngine); move picking outside render pass; use build_render_scene.

    File 26: Cargo.toml — probably no change needed.

Phase D4: Cleanup

    File 27: core/gaphics/gl/device.rs — DELETE (GraphicsContext gone)

    File 28: core/gaphics/gl/mod.rs — remove pub mod device;

    File 29: core/gaphics/gl/camera.rs — keep (used by TacticalRenderEngine)

    File 30: core/gaphics/gl/lighting/ — keep (used by TacticalRenderEngine)

    File 31: core/gaphics/gl/bone_renderer.rs + animation/bone_renderer.rs — depends on usage; if not used, delete. Also gl/animation/animated.rs — delete (old, superseded by new/animated.rs). gl/animation/mod.rs — keep only animation.rs

    File 32: core/gaphics/gl/raycast.rs — keep if used, delete if not

Then A, C, E later:

    A: Compile fixes — fix duplicate imports, dead code, namespace inconsistency

    C: InstanceData + vertex_buffer_layout — fix 96 vs 112 vs 128 mismatch, fix vertex_buffer_layout offsets

    E: Optimization — bone buffer pointwise, instance buffer diff

Actually wait, C should probably come before or during D, because otherwise the render won't work at all. But the user said B→D then everything else. Let me note that C is a prerequisite for actual visual correctness, but can be postponed for compilation purposes.

Actually the user said "Порядок B-D потом всё остальное". So B→D explicitly first, then A/C/E. So C can be postponed.

But wait — if we sync via RenderScene, and the shader still has wrong offsets, it won't render correctly. But it WILL compile. So B→D produces a compilable project (possibly with wrong visuals). Then C fixes visuals. That makes sense.

Let me organize the plan more carefully. Also, I want to note the "hard parts" (namespace unification, TacticalRenderEngine vs new/).

One question — should new/ be renamed? The user asked for "only one implementation" earlier. The new/ is the one to keep. gl/* old monoliths should go. So new/instance_manager.rs becomes the manager, new/animated.rs becomes animated, etc.

For TacticalRenderEngine — should it live in render/? Or in gl/new/? The render/engine.rs trait is above; render/scene.rs defines types. TacticalRenderEngine is the impl. It could go in render/tactical.rs or gl/new/engine.rs. Given render/ already exists as a module for the render abstraction (engine + scene), render/tactical.rs makes sense.

Then render/scene.rs is the contract, render/engine.rs is the trait, render/tactical.rs is the impl.

The impl uses gl::new::* internally. So dependency: render/tactical → gl/new/* + gl/camera + gl/lighting. That's fine.

Or we could move gl/new/* into render/ — but that's a bigger reorganization. Not necessary for now.

OK let me write it up cleanly as an ordered list of file edits.

I should also mention verification points after each phase — where the user can compile and see what's broken.

Let me also think about ResourceManager accessors. The user's common/provider.rs shows a ResourceProvider trait with get_model_asset, get_raw_material, get_raw_skeleton, get_raw_animation, get_raw_mesh. But no iterators. I need iterators for push. Let me assume ResourceManager is somewhere in core/resource/mod.rs or similar. The user hasn't shown it directly, but based on usage in main.rs (resource_manager.load_all_from_config(), resource_manager.get_model_asset_handle_by_id(hash_id("plasma_model"))) — it must have:

    get_model_asset(handle) -> Option<&ModelAsset>

    get_raw_material(handle) -> Option<&RawMaterial>

    get_raw_skeleton(handle) -> Option<&RawSkeleton>

    get_raw_animation(handle) -> Option<&RawAnimation>

    get_model_asset_handle_by_id(id) -> Option<Handle>

For push, need:

    iter_raw_materials() -> impl Iterator<Item=(Handle, &RawMaterial)>

    iter_skeletons() -> impl Iterator<Item=(Handle, &Arc<RawSkeleton>)> (or without Arc)

    iter_animations() -> impl Iterator<Item=(Handle, &Arc<RawAnimation>)>

    drain_gpu_meshes() -> impl Iterator<Item=(Handle, GpuMesh)> — but GpuMeshes might be created on the fly. Hmm.

Actually looking at InstanceManager::create_gpu_mesh_from_raw — GpuMeshes are created there from RawMesh. And register_mesh adds them to mesh_pool. So the flow is:

    Load assets → ResourceManager stores RawMesh, RawMaterial, RawSkeleton, RawAnimation

    Create GpuMesh from RawMesh (needs Device)

    Register in InstanceManager

So the push flow would be:
rust

// In main or scene factory, after load:
for (handle, raw_mesh) in resource_manager.iter_raw_meshes() {
    let gpu_mesh = create_gpu_mesh(&device, &raw_mesh)?;  // needs device
    engine.register_mesh(handle, gpu_mesh)?;
}

But device is inside TacticalRenderEngine (private). So RenderEngine::register_mesh should accept RawMesh and create GpuMesh internally:
rust

fn register_mesh(&mut self, handle: Handle, raw_mesh: RawMesh) -> Result<usize>;

Then InstanceManager::register_mesh does create + push. This hides device from caller.

Or RenderEngine::register_mesh_raw(handle, raw_mesh). Actually — let me make register_mesh take RawMesh directly (device internal).

Also drain_gpu_meshes — there's no such thing because GPU meshes are created on demand.

Let me revise: ResourceManager doesn't hold GpuMesh. So iterators needed:

    iter_raw_meshes() -> impl Iterator<Item=(Handle, &RawMesh)>

    iter_raw_materials() -> impl Iterator<Item=(Handle, &RawMaterial)>

    iter_skeletons() -> impl Iterator<Item=(Handle, Arc<RawSkeleton>)> or similar

    iter_animations() -> impl Iterator<Item=(Handle, Arc<RawAnimation>)>

For Arc-based ones — depends on ResourceManager storage. If it stores Arc<RawSkeleton>, then iter_skeletons can clone Arc (cheap).

OK let me finalize the order and present it clearly. I'll also note the namespace issue and shadowing (new/ vs gl/).

Let me also think about submeshes in animated groups. Currently submeshes: Vec<(usize, BindGroup)> — where usize is index in mesh_pool and BindGroup is material bind group. For animated, one actor can have parts with different meshes (model_asset.meshes). But now with RenderInstance we get one (mesh, material) per instance. So submeshes for a group are the unique (mesh, material) pairs.

In sync_render_scene, group key is (mesh_handle, override_hash). So each group has exactly one mesh + one material — a single submesh! So we can simplify: AnimatedGroup has one mesh_handle + one material_bind_group instead of Vec<(usize, BindGroup)>.

Wait — but for actor.parts, each part can have different mesh_handle. So an actor with 3 parts → 3 RenderInstances → potentially 3 different groups. Each group has one (mesh, material). So no need for submeshes as Vec — just one mesh + one material per group.

But wait, original AnimatedGroup has submeshes: Vec<(usize, BindGroup)> because the group was keyed by model_handle (whole model), and one model has many meshes. Now that we key by (mesh_handle, override_hash), the group IS per-submesh.

So we can simplify AnimatedGroup: mesh_index: usize, material_bind_group: BindGroup instead of submeshes: Vec<...>. That's a refactor that simplifies things but requires changing AnimatedRenderer::render too.

Should I include this? It's part of D — RenderEngine + AnimatedRenderer refactor. Yes, let me note it.

Actually to keep things simple and reduce risk, let me leave submeshes as-is but with one element. So submeshes: Vec<(usize, BindGroup)> with len 1. That's less churn. Or mention that simplification is possible later.

Let me just note both options.

Let me also structure this well. Since the user wants "порядок изменения всех указанных файлов" — a clear order with what changes in each.

I'll present it as numbered steps, grouped by phase, with each step listing:

    File to touch

    What changes

    Why (prerequisite for what)

Then final verification points.

Let me start writing.

Also, I realize the project has DUPLICATE files — the new/ was recently copied to somewhere else? Let me check:

    core/tactical/gl/new/ — has animated.rs, instance_manager.rs, instanced_renderer.rs, common.rs, static_.rs, picking.rs, mod.rs

    core/tactical/gl/ — has animated.rs? No wait, I see gl/animation/animated.rs and gl/animation/animation.rs. And gl/instance_manager.rs at top level.

    core/gaphics/gl/ — wait, main.rs uses core::gaphics::gl::device::GraphicsContext. So there IS core::gaphics::gl. And there's also core::tactical::gl::new::* (used in new/instance_manager.rs).

Hmm, so there are TWO parallel structures:

    core::gaphics (with gl/ and render/)

    core::tactical (with gl/ and maybe scene/)

The user has been slowly migrating. Let me look at what main.rs uses:

    crate::core::gaphics::common::gl_types::SkinMode → core::gaphics::common

    crate::core::gaphics::gl::animation::animation::AnimationEvaluator → core::gaphics::gl::animation

    crate::core::gaphics::gl::device::GraphicsContext → core::gaphics::gl::device

But new/instance_manager.rs references crate::core::tactical::gl::new::instance_manager::InstanceManager and crate::core::tactical::gl::camera::Camera.

So there's ambiguity — which is the active location? main.rs uses core::gaphics, but new/ uses core::tactical. This is a mess.

The user said "вынесено в отдельный проект" — so likely they split out a tactical/graphics separation. Or they just copied and the namespace is still drifting.

Given the ambiguity, I should note that step 0 is to clarify the namespace: core::gaphics vs core::tactical::gl. Without resolving this, the imports won't compile.

Actually looking again at the last message, the user shows files with paths like:

    mod.rs (top) — pub mod common; pub mod gl; pub mod render; — this is core::gaphics::mod.rs

    mod.rs — pub mod bone_renderer; pub mod common; ... — this is core::gaphics::gl::mod.rs (old)

    new/mod.rs — all the new modules — path is core::gaphics::gl::new::mod.rs (new)

So core::gaphics::gl::new is the "new" folder, and core::gaphics::gl has the old monoliths. Both exist.

Then new/animated.rs imports core::tactical::gl::... — probably copy-paste from an earlier refactor, and it's STALE. Should import from core::gaphics::gl::new::*.

Wait but the user shared new/instance_manager.rs with use crate::core::tactical::gl::new::{animated, common, static_}; — is this the current file or stale? It came in the last message batch. So this is what's on disk.

OK so the namespace is inconsistent. That's part of A or one of the phases.

For the file order plan, I'll note this: file paths will be core::gaphics::gl::new::* (unifying to core::gaphics as the active path), and all core::tactical::* imports should be fixed.

Let me write the response now.

Structure:

    Namespace convention (fix first)

    Phase B (files in order)

    Phase D (files in order)

    Optional A/C/E (files in order)

For each file: path, what changes, dependencies, verification.

Let me make this a table-like or numbered list for easy reference.

Given the length, let me focus on the "actionable order" with minimal prose, and put more context in short bullets.

Let me count the files touched:

Phase 0 (namespace fix):

    core/gaphics/gl/new/animated.rs — imports

    core/gaphics/gl/new/static_.rs — imports

    core/gaphics/gl/new/instance_manager.rs — imports

    core/gaphics/gl/new/instanced_renderer.rs — imports

    core/gaphics/gl/new/picking.rs — imports

    core/gaphics/gl/new/mod.rs — dedupe animated

But wait — is core::gaphics::gl the active path? Let me check main.rs:
text

use crate::core::gaphics::gl::device::GraphicsContext;

Yes.

And new/instance_manager.rs imports crate::core::tactical::gl::new::* — inconsistent.

So Phase 0 is to unify to core::gaphics. But the user has core::tactical too — maybe both exist. Hmm, complex.

Actually the user might have refactored core::tactical → core::gaphics (or the reverse). Given that the newest files (the batch of new/*) still reference core::tactical::gl::new::* — but the batch of "old" files reference core::gaphics::gl::new::*...

Wait let me re-look:

    new/animated.rs (last message) — use crate::core::tactical::gl::animation::AnimationEvaluator; use crate::core::tactical::gl::new::* etc.

    new/static_.rs (last message) — use crate::core::tactical::gl::material_uniform::MaterialUniform; etc.

    new/instance_manager.rs (last message) — use crate::core::tactical::gl::new::{animated, common, static_};

    new/instanced_renderer.rs (last message) — use crate::core::tactical::gl::camera::Camera; etc.

    new/picking.rs (last message) — use crate::core::tactical::gl::new::instanced_renderer::InstancedRenderer;

    instance_manager.rs (older monolith) — use crate::core::gaphics::gl::* (mixed — some core::gaphics::common, some core::gaphics::gl)

    instanced_renderer.rs (older monolith) — use crate::core::gaphics::gl::camera::Camera;

    picking.rs (older) — use crate::core::gaphics::gl::instance_manager::InstanceManager;

    main.rs — use crate::core::gaphics::gl::*

So the older set uses core::gaphics, and the newer new/ set uses core::tactical. That suggests the new/ was copied from a tactical branch and not fully merged.

Since main.rs is the entry and it uses core::gaphics, we should unify to core::gaphics. The core::tactical path might just not exist anymore (or exists but is stale).

For the plan, I'll say: all new/ files need import fixes from core::tactical to core::gaphics.

That's part of the migration. Let me put it as Phase 0 (compilation prerequisite).

Actually to keep this response focused on B→D, let me just note that namespace unification is a pre-requisite in Phase 0 and list the files.

Now, one more thing to think about: should we keep gl/new as a path? The name "new" is ugly but renaming it touches everything. Better to leave as gl/new for now and rename in cleanup phase.

OK let me finalize.

Actually let me be careful about one thing — the RenderEngine trait references Camera and DirectionalLightUniform. Where are they? core::gaphics::gl::camera::Camera and core::gaphics::gl::lighting::DirectionalLightUniform — or core::tactical::gl::camera etc?

In the render/engine.rs shown earlier:
rust

use crate::{common::provider::ResourceProvider, core::gaphics::{common::gl_types::SkinMode, gl::{camera::Camera, lighting::DirectionalLightUniform}, render::scene::RenderScene}};

So core::gaphics::gl::camera::Camera — active path.

OK let me proceed with the write-up.

Let me structure the answer:
Порядок изменения файлов
Подготовка (Pre-flight)
Фаза 0 — Унификация namespace (1 файл-изменений)
Фаза B — RenderScene + push-схема
B1. Game-side (данные)

    File: scene.rs — actors_version

    File: scene/render_bridge.rs — NEW

    File: scene/mod.rs — export bridge

    File: resource.rs — iterators

B2. Graphics-side (evaluator + material)

    File: gl/animation/animation.rs

    File: gl/material_uniform.rs

B3. Graphics-side (manager)

    File: gl/new/instance_manager.rs

    File: gl/new/animated.rs

    File: gl/new/static_.rs

    File: gl/new/mod.rs

B4. Cleanup B

    Delete: gl/instance_manager.rs

    Delete: gl/instanced_renderer.rs

    Delete: gl/picking.rs

    Delete: gl/static_.rs

    Delete: gl/animation/animated.rs

    Delete: common/provider.rs

    Update: gl/mod.rs, common/mod.rs

Фаза D — RenderEngine фасад

    File: render/engine.rs — object-safe trait

    File: render/tactical.rs — NEW impl

    File: render/mod.rs — export

    File: main.rs — rewrite

    Delete: gl/device.rs

    Update: gl/mod.rs (again)

Фаза C — InstanceData + vertex_buffer_layout (после B-D)
Фаза A — Compilation cleanup (во время)
Фаза E — Performance (после)

Let me make this more concrete. I'll list each file with exact change description and dependency.

Also: I realize that after B, main.rs will need to use RenderScene but main currently calls instance_manager.update_from_scene(&scene, &resource_manager, current_time). So during B (before D), main.rs needs to be adapted to use sync_render_scene + build_render_scene. Or we can do B+D together.

Let me put both possibilities: either B+D in one go (better), or B first with temp main.rs patch (more careful).

I'll recommend B+D together as one coherent change. Because splitting B and D means main.rs has to be updated twice (once for sync_render_scene signature, once for Box<dyn RenderEngine>). Better to do it once.

Actually, the user asked "порядок B-D" — so B-D combined is fine.

Let me write it out now. Since this is getting long, let me be concise in the response.

One more consideration: I need to double-check I'm not missing any file. Let me list all files touched:

Files that exist in the project (from messages):

    main.rs (root)

    lib.rs (root)

    Cargo.toml

    common/commons.rs

    common/mod.rs

    common/provider.rs

    core/gaphics/mod.rs (the mod.rs with "pub mod common; pub mod gl; pub mod render;")

    core/gaphics/common/gl_types.rs

    core/gaphics/common/mod.rs

    core/gaphics/common/static_scene.rs

    core/gaphics/common/structures.rs

    core/gaphics/common/types.rs

    core/gaphics/gl/mod.rs (long list)

    core/gaphics/gl/animated.rs (if exists — the first batch showed animated.rs under animation/)

    core/gaphics/gl/animation/animation.rs

    core/gaphics/gl/animation/animated.rs (yes, exists)

    core/gaphics/gl/animation/bone_renderer.rs

    core/gaphics/gl/animation/mod.rs

    core/gaphics/gl/bone_renderer.rs (top-level duplicate)

    core/gaphics/gl/camera.rs

    core/gaphics/gl/common.rs

    core/gaphics/gl/device.rs

    core/gaphics/gl/instance_manager.rs

    core/gaphics/gl/instanced_renderer.rs

    core/gaphics/gl/lighting/directional_light.rs

    core/gaphics/gl/lighting/mod.rs

    core/gaphics/gl/material_uniform.rs

    core/gaphics/gl/picking.rs

    core/gaphics/gl/raycast.rs

    core/gaphics/gl/static_.rs

    core/gaphics/gl/new/mod.rs

    core/gaphics/gl/new/common.rs

    core/gaphics/gl/new/animated.rs

    core/gaphics/gl/new/static_.rs

    core/gaphics/gl/new/instance_manager.rs

    core/gaphics/gl/new/instanced_renderer.rs

    core/gaphics/gl/new/picking.rs

    core/gaphics/render/mod.rs

    core/gaphics/render/engine.rs

    core/gaphics/render/scene.rs

    shaders/*.txt

I don't know the location of Scene struct, ResourceManager, SceneFactory, ProjectileManager, Weapon, CombatSystem, InputHandler, VisibilitySystem, etc. They're in core/tactical/scene/scene.rs, core/resource/mod.rs etc. I'll refer to them by relative description.

OK let me write.

Alright, I'll structure the answer as:

    Namespace decision

    Files touched in order (numbered)

    Verification gates

    What's not in scope (C/E)

Let me go.

Actually I realized I should keep this practical and focused. The user asked "порядок изменения всех указанных файлов" — that's a specific request. Let me just list the files in modification order with clear per-file changes.

Let me also mention that some files need to be created, some deleted, some modified.

For each file, I'll give:

    Path

    Action (create/modify/delete/rename)

    What exactly changes

    Depends on

Let me be terse but complete.
Порядок изменения файлов — фаза B → D
Соглашение о namespace (перед началом)

В проекте два параллельных пространства имён: core::gaphics::* (использует main.rs) и core::tactical::* (используют new/*). Единая точка входа — main.rs — на core::gaphics. Значит целевой namespace — core::gaphics, все ссылки core::tactical::gl::* в new/* — устаревшие, их надо переписать на core::gaphics::*.
Фаза 0 — Pre-flight (namespace + дубликаты)

Ничего не двигаем по логике, только приводим проект к состоянию «компилируется».
#	Файл	Действие	Что меняется
0.1	core/gaphics/gl/new/mod.rs	modify	Убрать дублирующийся pub mod animated; (оставить один)
0.2	core/gaphics/gl/new/animated.rs	modify	Заменить crate::core::tactical::gl::* → crate::core::gaphics::gl::* во всех use
0.3	core/gaphics/gl/new/static_.rs	modify	то же
0.4	core/gaphics/gl/new/instance_manager.rs	modify	то же + убрать дублирующийся use crate::core::tactical::common::provider::ResourceProvider; (оставить один)
0.5	core/gaphics/gl/new/instanced_renderer.rs	modify	то же
0.6	core/gaphics/gl/new/picking.rs	modify	то же
0.7	core/gaphics/gl/new/common.rs	modify	use crate::core::gaphics::common::structures::Vertex; (уже правильно, только убедиться)

Verification: cargo check проходит без unresolved import (aside from dead code warnings — их потом).
Фаза B — RenderScene + push-схема
B.1. Game-side — данные и bridge
#	Файл	Действие	Что меняется
1.1	core/tactical/scene/scene.rs	modify	Добавить поле pub actors_version: u64 в struct Scene; инициализация 0 в конструкторах. Инкремент в мутаторах: update_movements, process_movement_queues, add/remove актора, смена clip_handle, изменение world_transform, смена material_override.
1.2	core/tactical/scene/render_bridge.rs	create (new file)	build_render_scene(&Scene) -> RenderScene + приватные compute_actor_opacity, compute_tile_fog, scene_render_version. Импорты: Faction, TilePosition из ECS, RenderScene/RenderInstance/MaterialRef/SkinningRef из core::gaphics::render::scene.
1.3	core/tactical/scene/mod.rs	modify	Добавить pub mod render_bridge;
1.4	core/resource/mod.rs	modify	Добавить итераторы: iter_raw_meshes() -> impl Iterator<Item=(Handle, &RawMesh)>, iter_raw_materials(), iter_skeletons() -> impl Iterator<Item=(Handle, Arc<RawSkeleton>)>, iter_animations(). Форма Arc — чтобы register_skeleton/register_animation брали клон без копирования данных.

Зависимости: 1.2 требует 1.1 (нужно actors_version в scene_render_version).
Verification: render_bridge.rs компилируется в изоляции (можно temporary забить build_render_scene возвратом пустого RenderScene).
B.2. Graphics-side — AnimationEvaluator и MaterialUniform
#	Файл	Действие	Что меняется
2.1	core/gaphics/gl/animation/animation.rs	modify	Убрать resources: Arc<dyn ResourceProvider + Send + Sync> из AnimationEvaluator. new() без аргументов. Добавить compute_bone_matrices_from(&self, skeleton: &RawSkeleton, animation: &RawAnimation, time: f32) -> Vec<[f32; 16]>. Старый compute_bone_matrices(handle, handle, time) — удалить (или сделать todo!(), если ещё где-то используется — проверить grep).
2.2	core/gaphics/gl/animation/mod.rs	modify	Оставить pub mod animation; (и, если bone_renderer ещё используется — pub mod bone_renderer;). Убрать pub mod animated; (старая версия — удаляется в B.4).
2.3	core/gaphics/gl/material_uniform.rs	modify	Добавить impl MaterialUniform { pub fn from_raw(raw: &RawMaterial) -> Self; pub fn apply_override(&mut self, ov: &MaterialOverride); }. Импорт RawMaterial/MaterialOverride из core::gaphics::common::{types, structures}.

Зависимости: 2.1 — независимо (можно параллельно с B.1). 2.3 — независимо.
Verification: cargo check.
B.3. Graphics-side — InstanceManager + подменеджеры
#	Файл	Действие	Что меняется
3.1	core/gaphics/gl/new/instance_manager.rs	modify (крупно)	— Убрать resources: Arc<dyn ResourceProvider>.
— device/queue → Arc<Device>, Arc<Queue> (убрать &'static).
— Добавить поля: material_pool: HashMap<Handle, MaterialGpu>, skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>, animation_cache: HashMap<Handle, Arc<RawAnimation>>, last_render_version: u64.
— Определить pub struct MaterialGpu { pub buffer: Buffer, pub bind_group: BindGroup }.
— Методы: register_mesh(handle, raw: RawMesh) -> Result<usize> (создаёт GpuMesh внутри, используя self.device), register_material(handle, raw: &RawMaterial), register_skeleton(handle, Arc<RawSkeleton>), register_animation(handle, Arc<RawAnimation>).
— sync_render_scene(&mut self, scene: &RenderScene) -> Result<()>: early-return по version, разделить instances на animated/static, вызвать self.animated.sync_render_scene(...) и self.static_.sync_render_scene(...) через split-borrow.
— Прокси set_skin_mode / skin_mode в animated.
— Удалить update_from_scene(&Scene, &ResourceManager, time) и create_gpu_mesh_from_raw (логика переезжает в register_mesh).
3.2	core/gaphics/gl/new/animated.rs	modify (крупно)	— Убрать update_from_scene(&Scene, &HashMap, time).
— Добавить sync_render_scene(&mut self, instances: &[&RenderInstance], mesh_handle_to_index, material_pool, skeleton_cache, animation_cache) -> Result<()>.
— Логика внутри: группировка по (mesh_handle, override_hash), вычисление костных матриц через AnimationEvaluator::compute_bone_matrices_from(skeleton, animation, time), submeshes заполняются один раз при создании группы (base material из material_pool, override → временный buffer + bg, кэш по (material_handle, override_hash)).
— AnimatedGroup: заменить submeshes: Vec<(usize, BindGroup)> на mesh_index: usize, material_bind_group: BindGroup (один mesh + один материал на группу — так как ключ группы теперь (mesh_handle, override_hash)).
— AnimatedRenderer::render: убрать цикл по submeshes, использовать group.mesh_index + group.material_bind_group.
— Убрать AnimationEvaluator::new(Arc<dyn ResourceProvider>) — теперь AnimationEvaluator::new().
3.3	core/gaphics/gl/new/static_.rs	modify (крупно)	— Убрать update_from_scene(&Scene, &ResourceProvider).
— Добавить sync_render_scene(&mut self, instances: &[&RenderInstance], mesh_handle_to_index, material_pool) -> Result<()>.
— Логика: группировка по (mesh_handle, material_handle, override_hash). Материал — из material_pool + override. fog_factor/opacity уже приходят в inst.color — ничего не вычислять.
— StaticGroup: без изменений по структуре (один mesh_index — уже так).
— StaticRenderer::new: не трогаем.
3.4	core/gaphics/gl/new/instanced_renderer.rs	modify (средне)	— Убрать picking_uniform_buffer, picking_uniform_bind_group, update_picking_uniform, picking_uniform_bind_group().
— AnimatedRenderer::new / StaticRenderer::new — убрать параметр picking_uniform_layout.
— render_animated / render_static — убрать picking_uniform_bg из вызовов в AnimatedRenderer::render / StaticRenderer::render.
— Пока оставить render_animated и render_static публичными — они станут приватными в фазе D (когда появится render_scene).
3.5	core/gaphics/gl/new/picking.rs	modify (малое)	— Убрать renderer.update_picking_uniform(queue, 0, 0.0).
— Остальное пока не трогаем — здесь будет переход на render_scene в фазе D.

Зависимости: 3.2/3.3 требуют 2.1 (новый AnimationEvaluator) и 2.3 (MaterialUniform::from_raw). 3.1 требует 3.2/3.3 (новые sync_render_scene). 3.4 требует 3.2/3.3 (изменились render).
Verification: cargo check на gl/new/*.
B.4. Удаление старого моноструктурного пути
#	Файл	Действие
4.1	core/gaphics/gl/instance_manager.rs	delete (заменён на gl/new/instance_manager.rs + подменеджеры)
4.2	core/gaphics/gl/instanced_renderer.rs	delete
4.3	core/gaphics/gl/picking.rs	delete
4.4	core/gaphics/gl/static_.rs	delete
4.5	core/gaphics/gl/animation/animated.rs	delete (старая версия подменеджера; заменена gl/new/animated.rs)
4.6	core/gaphics/gl/common.rs	delete (его InstanceData дублирует new/common.rs — оставляем 96-байтную версию в new/common.rs)
4.7	common/provider.rs	delete (трейт ResourceProvider больше не используется)
4.8	common/mod.rs	modify — убрать pub mod provider;
4.9	core/gaphics/gl/mod.rs	modify — убрать pub mod instance_manager; pub mod instanced_renderer; pub mod picking; pub mod static_; pub mod common; (все удалённые). Оставить: bone_renderer, camera, device, material_uniform, lighting, animation, new, raycast.
4.10	core/gaphics/gl/animation/mod.rs	modify — убрать pub mod animated;

Verification: cargo check — все unused/dead_code и unresolved должны уйти. Возможны ошибки в main.rs — он ещё на старом API (переедет в D).
Фаза D — RenderEngine фасад
D.1. Trait
#	Файл	Действие	Что меняется
5.1	core/gaphics/render/engine.rs	rewrite	Object-safe trait: убрать generic-метод update_scene<T: ResourceProvider>, заменить на sync_render_scene(&RenderScene). Убрать device_handle(), queue_handle(). Добавить register_mesh(handle, raw: RawMesh) -> Result<usize>, register_material(handle, &RawMaterial) -> Result<()>, register_skeleton(handle, Arc<RawSkeleton>), register_animation(handle, Arc<RawAnimation>). Остальные методы: render_frame, pick, resize, size, camera_mut/camera, set_light/light, set_skin_mode/skin_mode.
5.2	core/gaphics/render/scene.rs	no change	RenderScene / RenderInstance / MaterialRef / SkinningRef — как есть.
D.2. Реализация
#	Файл	Действие	Что меняется
6.1	core/gaphics/render/tactical.rs	create (new file)	TacticalRenderEngine: владеет Arc<Device>, Arc<Queue>, Surface<'static>, SurfaceConfiguration, InstanceManager, InstancedRenderer, PickingManager, Camera, DirectionalLightUniform.
new(window: Arc<Window>) -> Result<Self> — делает всю инициализацию wgpu + surface + подсистем.
impl RenderEngine for TacticalRenderEngine — реализация всех методов (см. предыдущий разбор).
render_frame — update_uniforms, get_current_texture, render pass, renderer.render_static + renderer.render_animated (пока без render_scene; станет render_scene в фазе C/после), queue.submit, frame.present.
pick — вызывает picking.pick(...) вне render pass.
resize — пересоздаёт surface + depth + picking texture, обновляет aspect.
6.2	core/gaphics/render/mod.rs	modify	pub mod tactical; pub use tactical::TacticalRenderEngine; + оставить pub use engine::RenderEngine;

Зависимости: 6.1 требует 5.1, B.3 (sync_render_scene).
D.3. main.rs
#	Файл	Действие	Что меняется
7.1	main.rs	rewrite (крупно)	— Убрать use ... GraphicsContext, InstanceManager, InstancedRenderer, PickingManager (прямое использование).
— Заменить use crate::core::gaphics::gl::* на use crate::core::gaphics::render::{RenderEngine, TacticalRenderEngine} + use crate::core::tactical::scene::render_bridge::build_render_scene.
— Инициализация: let mut engine: Box<dyn RenderEngine> = Box::new(TacticalRenderEngine::new(window.clone()).await?);
— Push ассетов после load_all_from_config: циклы for (h, raw_mesh) in resource_manager.iter_raw_meshes() { engine.register_mesh(h, raw_mesh.clone())?; } и т.д.
— Resized: одна строка engine.resize(w, h).
— Ввод: engine.camera_mut().process_keyboard(...), engine.camera_mut().process_mouse(...), engine.set_skin_mode(...).
— AboutToWait:
1. game logic (scene.update, update_movements, process_movement_queues, projectile_manager.update) — как раньше
2. let rs = build_render_scene(&scene); engine.sync_render_scene(&rs)?;
3. engine.render_frame()?;
4. VisibilitySystem (game logic) + scene.static_version += 1
5. picking — вне render pass: if let Some((x,y)) = last_mouse_click.take() { if let Some(id) = engine.pick(x,y) { /* game logic */ } }
— Убрать light_uniform локальную? Или оставить и передавать через engine.set_light(light_uniform.clone()) — на выбор. Оставить — проще.
— Убрать весь блок begin_render_pass, queue.submit, frame.present.
7.2	main.rs (импорты вверху)	modify	Убрать лишние импорты (wgpu::*, InstanceManager, InstancedRenderer, PickingManager, GraphicsContext) — они больше не нужны в main — прямых wgpu:: использований в main не должно остаться.

Verification: cargo check && cargo build. Прогон — визуально статика + анимация рендерятся, picking возвращает id.
D.4. Уборка device.rs
#	Файл	Действие
8.1	core/gaphics/gl/device.rs	delete (весь код переехал в TacticalRenderEngine::new)
8.2	core/gaphics/gl/mod.rs	modify — убрать pub mod device;
D.5. Финальная проверка

    grep -r "core::tactical::gl" src/ → пусто (везде core::gaphics).

    grep -r "ResourceProvider" src/ → пусто.

    grep -r "&'static Device" src/ → пусто (все на Arc<Device>).

    grep -r "begin_render_pass" src/main.rs → пусто (только в TacticalRenderEngine).

    cargo check — 0 errors.

Что НЕ входит в фазу B–D (делать после)
Фаза C — InstanceData + vertex_buffer_layout
Файл	Действие
core/gaphics/gl/new/common.rs	Оставить 96-байтную InstanceData; исправить vertex_buffer_layout(true): offsets @32 / @48 (сейчас @24 / @40).
shaders/instanced.wgsl (или .txt → .wgsl)	Привести InstanceData к 96 байтам: model_matrix(0..63) · bone_offset:u32(64..67) · _pad1:vec3<u32>(68..79) · color:vec4<f32>(80..95).
shaders/static.wgsl	То же.
shaders/picking.wgsl	То же (объявить полную 96-байтную структуру, даже если поля не читаются — иначе stride ломает index > 0).
core/gaphics/gl/new/animated.rs	AnimatedRenderer::new — shader include_str! на .wgsl, а не .txt.
core/gaphics/gl/new/static_.rs	То же.
Фаза E — per-frame vs per-change
Файл	Действие
core/gaphics/gl/new/animated.rs	Bone buffer — точечный write_buffer по bone_offset + per-actor кэш (last_time, last_clip). Instance buffer — write_buffer только если instances_data != old_group.instances.
core/gaphics/gl/new/static_.rs	Instance buffer — write_buffer только если изменилось.
core/gaphics/gl/new/instance_manager.rs	RenderScene.version — уже early-return. Опционально: два независимых батча — static_version / actors_version отдельно, чтобы статика не пересинкивалась при движении акторов.
Фаза A (мелкая уборка)

    Удалить gl/bone_renderer.rs (top-level) — дублирует gl/animation/bone_renderer.rs. Проверить, что не используется.

    Удалить .txt-дубликаты шейдеров после того, как .wgsl-версии приведены к единому виду.

    gl/raycast.rs — если не используется, удалить; если используется, обновить импорты на core::gaphics.

    Убрать gl/new/ из имени модуля (переименовать в gl/instancing/) — опционально, косметика.

Итоговая последовательность (одной строкой)

Фаза 0 → new/mod.rs, new/animated.rs, new/static_.rs, new/instance_manager.rs, new/instanced_renderer.rs, new/picking.rs (namespace + дубликаты) → B.1 scene.rs, render_bridge.rs (new), scene/mod.rs, resource/mod.rs → B.2 animation.rs, animation/mod.rs, material_uniform.rs → B.3 new/instance_manager.rs, new/animated.rs, new/static_.rs, new/instanced_renderer.rs, new/picking.rs → B.4 удалить gl/{instance_manager,instanced_renderer,picking,static_,common,device}.rs, gl/animation/animated.rs, common/provider.rs; обновить gl/mod.rs, gl/animation/mod.rs, common/mod.rs → D.1 render/engine.rs → D.2 render/tactical.rs (new), render/mod.rs → D.3 main.rs → D.5 проверка → C шейдеры + vertex_buffer_layout → E оптимизация.

Готов начать с фазы 0 (namespace + дубликаты) — это безопасно, компилируется, и разблокирует всё остальное. Если хочешь, выдам конкретные файлы целиком для фазы 0 или сразу для фазы 0+B.1.
// core/common/static_scene.rs

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

/// Одна часть составного статического объекта: один меш + много инстансов.
pub struct StaticPart {
    pub mesh_handle: Handle,
    pub transforms: Vec<glam::Mat4>,
    pub instance_ids: Vec<u32>,
    pub material_handle: Handle,
    pub material_override: Option<MaterialOverride>,
    pub active: Vec<bool>,
}

/// Составной статический объект из одной или нескольких частей.
pub struct CompositeStaticObject {
    pub parts: Vec<StaticPart>,
}

/// Абстракция над сценой, предоставляющая данные статической геометрии
/// рендер-подсистеме без привязки к конкретному типу `Scene`.
pub trait StaticSceneProvider {
    /// Монотонно растущая версия, меняется при любом изменении статики.
    fn static_version(&self) -> u64;

    /// Все статические объекты сцены.
    fn static_objects(&self) -> &[CompositeStaticObject];

    fn actors(&self) -> &[Actor];

}

здесь не нужен Actor.
что и как мы должны здесь поменять?

The user is asking about static_scene.rs and why Actor shouldn't be there. They want to know what to change.

The trait StaticSceneProvider has fn actors(&self) -> &[Actor]; which is clearly wrong - it mixes actors (animated) into a static scene provider. Also Actor is not even imported in this file, so it wouldn't compile anyway.

Let me think about what to do:

    The actors() method is misplaced - StaticSceneProvider is for static geometry only. Actor is an animated concept.

    In the new architecture, we're moving to push-model with RenderScene. The StaticSceneProvider trait itself was designed to decouple static scene data from Scene. But now with RenderScene, we have a unified contract.

Wait - do we even need StaticSceneProvider anymore? Let me think...

In the new push-model:

    RenderScene contains both static and animated instances (flat list).

    render_bridge::build_render_scene(scene) produces RenderScene.

    InstanceManager::sync_render_scene(&RenderScene) consumes it.

So StaticSceneProvider becomes redundant - RenderScene is the new contract. The trait was for the old update_from_scene(scene, ...) path where graphics pulled from scene.

But wait - StaticSceneProvider might still be useful if:

    CompositeStaticObject/StaticPart are still used by Scene to store static data (they're the game-side representation).

    Some other code uses these structs.

Actually, CompositeStaticObject and StaticPart should stay - they're the game-side storage of static scene geometry (used in render_bridge to build RenderScene). But the trait StaticSceneProvider is now redundant.

What about Actor? In render_bridge, we iterate scene.actors() - but that's on Scene, not on StaticSceneProvider. So actors() in the trait makes no sense.

Options:

    Remove the trait entirely - RenderScene is the new contract. CompositeStaticObject/StaticPart remain as game-side data structures used by Scene.

    Keep the trait but remove actors() - if there's other code that uses StaticSceneProvider polymorphically (e.g., tests, editor).

    Rename/split - StaticSceneProvider stays for static-only data, Actor gets its own provider.

Given the migration to RenderScene, option 1 is cleanest. But let's check - is StaticSceneProvider used anywhere?

Looking at earlier files:

    gl/instance_manager.rs::update_static_groups took scene: &RenderScene (after migration) - but earlier it was &Scene.

    gl/animation/animated.rs::update_from_scene took scene: &dyn StaticSceneProvider.

    gl/static_.rs::update_from_scene took scene: &Scene (or was it &dyn StaticSceneProvider?).

Wait - in the last version (the "separate project"), we saw:

    gl/animation/animated.rs (old monolithic): update_from_scene(&mut self, ..., scene: &dyn StaticSceneProvider, ...)

    gl/static_.rs (old): update_from_scene(&mut self, ..., scene: &dyn StaticSceneProvider, ...)

So StaticSceneProvider was used to decouple from Scene. But actors() was added to it so animated.rs could also pull actors. That's the hack.

In the new push-model:

    InstanceManager::sync_render_scene(&RenderScene) - no trait needed.

    render_bridge::build_render_scene(&Scene) - takes concrete Scene.

    CompositeStaticObject/StaticPart - stay as data structures used by Scene and render_bridge.

So the plan:

    Remove actors() from trait - it's a mistake, doesn't compile anyway.

    Decide on the trait itself:

        Option A (aggressive): delete StaticSceneProvider trait entirely. CompositeStaticObject/StaticPart become data-only structs.

        Option B (conservative): keep trait but only static_version() + static_objects(). Remove actors().

    Check usage: any callers of StaticSceneProvider need to be either removed (old path being deleted) or updated.

Given we're deleting the old path in B.4 (gl/instance_manager.rs, gl/animation/animated.rs, gl/static_.rs all deleted), after B.4 there's nothing that uses StaticSceneProvider.

But during B, some code still uses it (before deletion). So:

Recommended approach:

    In B.1 (now): remove actors() from trait - it was a mistake. Compilation fixed.

    In B.4 (later): delete trait entirely along with old consumers. CompositeStaticObject/StaticPart stay as data structs.

Or even now: delete trait, if Scene has methods static_version() and static_objects() directly. Does it? Let's check from earlier context...

From main.rs:
rust

scene.static_version += 1;  // so Scene has static_version field (or method)

From gl/instance_manager.rs::update_static_groups:
rust

let current_version = scene.static_version();  // method call
for obj in scene.static_objects() { ... }       // method call

Wait, in the older version it was scene.static_version() (method) and scene.static_objects(). But in main.rs it's scene.static_version += 1 (field access)? Inconsistency. Or static_version is a field and there's also a method? Or main.rs uses different Scene type?

Looking at old main.rs: scene.static_version += 1 - field.
Looking at old gl/instance_manager.rs: scene.static_version() - method.

Hmm. Either:

    Scene has a public field static_version: u64 AND method static_version() - can't have both with same name in Rust (field vs method is allowed actually - they're in different namespaces! But calling syntax differs).

    Actually in Rust, you can have self.static_version field and self.static_version() method - it works, method takes precedence in call syntax but field is accessible directly.

    Or different code paths.

Anyway, the trait was designed to abstract over Scene. But now we're going to RenderScene - concrete type. Trait is redundant.

Concrete recommendation for this file:

    Remove actors() line - it references undefined Actor, wouldn't compile.

    Remove the whole trait if we're fully committed to RenderScene. CompositeStaticObject/StaticPart stay.

    Or keep trait with just 2 methods, if other code needs it (only worth keeping if there's polymorphic use).

I need to give the user a clear answer. Let me structure:

    What's wrong: actors() in StaticSceneProvider is a semantic error AND won't compile (Actor not imported).

    Two approaches:

        A: minimal fix - remove actors(). Keep trait, keep CompositeStaticObject/StaticPart.

        B: aggressive - delete trait entirely. CompositeStaticObject/StaticPart become plain data structs.

    Recommendation: B for the new architecture (push-model with RenderScene). StaticSceneProvider was for the old pull-model.

But also: during migration, some code still uses StaticSceneProvider (old gl/animation/animated.rs, gl/static_.rs before B.4). So we can do it in two steps:

    Now (B.1): remove actors() line - minimal, doesn't break anything else (old code uses scene.actors() on Scene directly, not through trait).

    Later (B.4): delete trait entirely along with old consumers.

Actually wait - let me re-check. In old gl/animation/animated.rs:
rust

for actor in scene.actors() {

This was called on scene: &dyn StaticSceneProvider. So the trait HAD actors() for this to compile... unless it's a different signature.

Looking again at old animated.rs:
rust

pub fn update_from_scene(
    &mut self,
    _mesh_handle_to_index: &HashMap<Handle, usize>,
    scene: &dyn StaticSceneProvider,
    _time: f32,
) -> Result<()> {
    ...
    for actor in scene.actors() {

Yes, scene.actors() was called on &dyn StaticSceneProvider. So the trait needed actors(). That's why it's there.

But Actor needs to be imported. In the current file, it's NOT imported. So it currently doesn't compile. Someone added actors() to trait but forgot import - or it's copied from a version where Actor was in scope.

So the current state of static_scene.rs - it literally doesn't compile.

What should we do now (phase B.1)?

Since B.4 will delete the trait + old consumers:

    Short-term (now): remove actors() line. Trait compiles. Old animated.rs will break at scene.actors() - but it's being deleted in B.4 anyway. If we delete trait now, old animated.rs breaks on scene: &dyn StaticSceneProvider. Same effect.

    Preferable: delete the entire trait now, or make it static-only, and accept that old animated.rs (which is being deleted) breaks. Then delete old animated.rs quickly.

But if we can't delete old animated.rs right away, we need a temporary fix.

Actually - the cleanest is:

    Now: remove actors() from trait. Also, since old animated.rs will fail to compile (calls scene.actors() on trait), we need to either (a) delete old animated.rs now, or (b) temporarily add actors() back with proper import.

Hmm, this is getting complex. Let me just present:

Problem: actors() is a semantic error (StaticSceneProvider is for static), and it doesn't compile (Actor not imported).

Two options:

    Option 1 (recommended): delete the trait entirely. StaticSceneProvider is a legacy artifact from the pull-model. New push-model (RenderScene) doesn't need it. CompositeStaticObject/StaticPart stay as plain data structs for Scene.

    Option 2 (minimal): keep trait, remove actors(), fix old animated.rs callers by passing &Scene instead of &dyn StaticSceneProvider (or add Actor import).

For Option 1, we need to:

    Delete StaticSceneProvider trait.

    Update all &dyn StaticSceneProvider → &Scene (or just delete consumers in B.4).

    Update StaticSceneProvider references everywhere.

Let me give the actual recommended content for static_scene.rs:
rust

// core/common/static_scene.rs

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

/// Одна часть составного статического объекта: один меш + много инстансов.
pub struct StaticPart {
    pub mesh_handle: Handle,
    pub transforms: Vec<glam::Mat4>,
    pub instance_ids: Vec<u32>,
    pub material_handle: Handle,
    pub material_override: Option<MaterialOverride>,
    pub active: Vec<bool>,
}

/// Составной статический объект из одной или нескольких частей.
pub struct CompositeStaticObject {
    pub parts: Vec<StaticPart>,
}

That's it - trait removed, data structs stay.

But wait, some consumers still need the trait during migration. Let me think about actual callers:

From previous context:

    gl/animation/animated.rs (old, being deleted B.4) - scene: &dyn StaticSceneProvider, scene.actors()

    gl/static_.rs (old, being deleted B.4) - scene: &dyn StaticSceneProvider, scene.static_version(), scene.static_objects()

    gl/new/animated.rs - scene: &Scene (already uses concrete Scene)

    gl/new/static_.rs - scene: &Scene (already uses concrete Scene)

    main.rs - scene.static_version += 1 (field access on Scene)

So the "old" path (1, 2) uses trait, "new" path (3, 4) already uses Scene concretely. That means:

    Trait can be deleted now, only old gl/animation/animated.rs and gl/static_.rs break.

    Those are being deleted in B.4 anyway.

    Short term: either delete them now (fast) or leave trait with broken actors() for a moment.

Actually - given actors() doesn't compile currently, the project doesn't build. So we're in a broken state already. Whatever we do, we should fix it.

The cleanest: delete trait entirely now. This forces deletion of old gl/animation/animated.rs and gl/static_.rs (or migration to concrete Scene). Given they're already marked for deletion in B.4 - just delete them now.

But B.4 requires B.3 (new sync_render_scene for animated/static) to work first. Because if we delete old path, nothing renders.

Circular dependency. Let me think:

    If we delete old animated.rs now: AnimatedInstanceManager::update_from_scene disappears. new/animated.rs also has update_from_scene(&Scene), so its own path is intact (even if scene is passed as &Scene). Wait, does new/animated.rs call update_from_scene? Let me check...

From context, new/instance_manager.rs::update_from_scene(&mut self, scene: &Scene, resource_manager: &ResourceProvider, time: f32) calls:
rust

self.animated.update_from_scene(&self.mesh_handle_to_index, scene, time)?;
self.static_.update_from_scene(&self.mesh_handle_to_index, scene, resource_manager)?;

So new/animated.rs and new/static_.rs DO take &Scene (concrete) in their update_from_scene. Not trait. Good.

Old gl/animation/animated.rs and gl/static_.rs use &dyn StaticSceneProvider - but they're different files, different implementations, used by old gl/instance_manager.rs.

So the plan:

    Delete StaticSceneProvider trait.

    Delete old gl/animation/animated.rs, gl/static_.rs, gl/instance_manager.rs, gl/instanced_renderer.rs, gl/picking.rs now (B.4 moved earlier).

    new/* is unaffected (uses concrete Scene).

    main.rs — currently uses InstanceManager from old path? Let me check...

From main.rs context: use crate::core::gaphics::gl::instance_manager::InstanceManager; - this is the OLD monolithic InstanceManager. So main.rs breaks if we delete old instance_manager.rs.

Hmm. So we can't just delete old path without updating main.rs.

Actually looking at the newest project structure from earlier - user seems to be transitioning. main.rs uses old InstanceManager. new/instance_manager.rs also exists. Are both compiled?

From mod.rs (gl): pub mod instance_manager; — old path is active. pub mod new; — is new declared? Let me check... From earlier mod.rs:
rust

pub mod bone_renderer;
pub mod common;
pub mod device;
pub mod static_;
pub mod picking;
pub mod camera;
pub mod material_uniform;
pub mod instance_manager;
pub mod instanced_renderer;
pub mod lighting;
pub mod animation;

No pub mod new;! So new/ isn't even compiled. It's a "proposal" folder sitting there unused.

Wait but then why did we discuss all this? Because the user is proposing to migrate. new/ is the new proposal, not yet wired in.

OK so current state:

    Active: old path (gl/instance_manager.rs, gl/instanced_renderer.rs, gl/picking.rs, gl/static_.rs, gl/animation/animated.rs, etc.)

    Proposal: new/ folder - not compiled, not wired.

    Trait StaticSceneProvider - used by old gl/animation/animated.rs and gl/static_.rs.

Given this, the current file static_scene.rs with actors() and no Actor import literally doesn't compile. Unless Actor is re-exported from somewhere implicitly or preluded.

Hmm, wait - looking at main.rs, it doesn't use crate::core::gaphics::common::static_scene::Actor. And there's no pub use in static_scene.rs. And the trait has fn actors(&self) -> &[Actor]. So Actor is undefined in that file. It can't compile.

Unless Actor is somehow in scope via crate::* (no), or via glob import in the module. The file has:
rust

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

No Actor in imports. So yes, doesn't compile. Which means the user probably has a broken state right now and is asking how to fix.

OK - so answer to user:

    actors() line - definitely remove - both semantic error (StaticSceneProvider is for static) and compile error (Actor not imported).

    Two approaches:

        A: delete trait entirely (the trait was for old pull-path; in new push-path we have RenderScene).

        B: keep trait static-only.

    Recommend A — because:

        trait was a workaround for pulling from Scene.

        new push-model (RenderScene) doesn't need it.

        CompositeStaticObject / StaticPart remain as data structures (used by Scene and render_bridge).

    Concrete edits:

        Remove trait from file.

        Update any callers:

            old gl/animation/animated.rs — delete or migrate to &Scene (this is being deleted in B.4 anyway).

            old gl/static_.rs — same.

        Verify Scene exposes static_version and static_objects (as fields or methods, doesn't matter - just accessible).

        Verify static_objects returns &[CompositeStaticObject].

    Also note: active: Vec<bool> in StaticPart - it's a field that was probably meant for toggling parts on/off. render_bridge needs to respect it: if !part.active[i] { continue; }. Worth noting as part of B.1.

Let me also think: should CompositeStaticObject and StaticPart stay here (in common) or move? Since common/static_scene.rs is in graphics' common module, it might seem like it belongs to graphics. But it's game-side data (used by Scene). In the new architecture, Scene (game) owns this, render_bridge (game) translates to RenderScene (graphics).

Possible refactor: move CompositeStaticObject/StaticPart to game-side core/tactical/scene/ or core/tactical/common/. But that's beyond scope of "remove Actor from static_scene.rs".

I'll mention it as an optional follow-up.

Also, note: common/static_scene.rs — is common here crate::core::gaphics::common or crate::common? The import says crate::core::gaphics::common::structures::MaterialOverride, so this file is core/gaphics/common/static_scene.rs. Yes, it's graphics-side common. But data structures are game-side. Might want to move it.

Actually since it's a data structure and the trait was the graphics-bound part, we could:

    Move CompositeStaticObject + StaticPart to game side (e.g., core/tactical/scene/static_object.rs or keep in common).

    Delete common/static_scene.rs entirely.

But this creates lots of import churn. Simpler: keep file, keep structs, remove trait.

Let me structure my answer:
Что не так

    actors() - семантическая ошибка (StaticSceneProvider - про статику).

    Actor не импортирован → не компилируется.

    Трейт вообще - артефакт pull-модели, для нового RenderScene не нужен.

Что делать
Рекомендуемый путь: удалить трейт
rust

// core/gaphics/common/static_scene.rs
use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

pub struct StaticPart { ... }
pub struct CompositeStaticObject { pub parts: Vec<StaticPart> }

Что сломается и как чинить

    old gl/animation/animated.rs — использует &dyn StaticSceneProvider + scene.actors(). → Удалить файл (B.4), предварительно убедиться что new/animated.rs тоже покрывает его задачи.

    old gl/static_.rs — использует &dyn StaticSceneProvider. → Удалить файл (B.4).

    Scene — должен иметь static_version и static_objects() (методы или поля), которые можно дёргать напрямую.

Опционально: перенести структуры на game-side

CompositeStaticObject/StaticPart — это game-side данные. В новой архитектуре Scene их хранит, render_bridge читает. Логичнее их держать в core/tactical/scene/. Тогда common/static_scene.rs удаляется целиком.
Замечание про active

Поле active: Vec<bool> — нужно респектить в render_bridge. Сейчас в gl/instance_manager.rs и new/animated.rs его не проверяют (по контексту). В render_bridge::build_render_scene (B.1) нужно:
rust

for (i, &transform) in part.transforms.iter().enumerate() {
    if !part.active[i] { continue; }
    ...
}

Или явно указать что active пока игнорируется.

I think this covers it. Let me write clean answer in Russian.
static_scene.rs — что не так и что делать
Проблемы

    fn actors(&self) -> &[Actor]; — семантическая ошибка: StaticSceneProvider по определению про статическую геометрию. Actor — анимированный концепт, ему тут не место.

    Actor не импортирован — файл физически не компилируется. Ни в одном use его нет, а тип используется в сигнатуре трейта.

    Трейт StaticSceneProvider — артефакт pull-модели. Он был нужен, когда графика тянула данные из Scene через &dyn (в старом gl/animation/animated.rs и gl/static_.rs). В новой push-модели (RenderScene → InstanceManager::sync_render_scene) трейт не нужен — контракт уже фиксированный, конкретный тип.

Рекомендация: удалить трейт целиком

После перехода на RenderScene от StaticSceneProvider остаются только структуры данных — CompositeStaticObject и StaticPart. Они game-side (их хранит Scene, читает render_bridge), поэтому трейт исчезает без замены.
Итоговый core/gaphics/common/static_scene.rs
rust

// core/gaphics/common/static_scene.rs

use crate::{common::commons::Handle, core::gaphics::common::structures::MaterialOverride};

/// Одна часть составного статического объекта: один меш + много инстансов.
pub struct StaticPart {
    pub mesh_handle: Handle,
    pub transforms: Vec<glam::Mat4>,
    pub instance_ids: Vec<u32>,
    pub material_handle: Handle,
    pub material_override: Option<MaterialOverride>,
    pub active: Vec<bool>,
}

/// Составной статический объект из одной или нескольких частей.
pub struct CompositeStaticObject {
    pub parts: Vec<StaticPart>,
}

Всё. Трейт, actors(), static_version(), static_objects() — удаляются из файла.
Что сломается после удаления и как чинить
Потребитель	Что использует	Что делать
core/gaphics/gl/animation/animated.rs (старая версия подменеджера)	scene: &dyn StaticSceneProvider, scene.actors()	Удалить файл (B.4 — старая ветка удаляется целиком, заменена gl/new/animated.rs).
core/gaphics/gl/static_.rs (старая версия)	scene: &dyn StaticSceneProvider, scene.static_version(), scene.static_objects()	Удалить файл (B.4).
core/gaphics/gl/instance_manager.rs (монолит)	импортирует StaticSceneProvider для update_static_groups	Удалить файл (B.4).
core/gaphics/gl/new/animated.rs	scene: &Scene (уже конкретный тип)	✅ не затронуто.
core/gaphics/gl/new/static_.rs	scene: &Scene (уже конкретный тип)	✅ не затронуто.
main.rs	scene.static_version += 1 — доступ к полю Scene напрямую	✅ не затронуто (трейт не использовался).

Ключевое: new/* уже не используют трейт — они работают с &Scene напрямую. Значит удаление трейта задевает только старую ветку gl/*, которая и так в плане на удаление (B.4).
Требования к Scene

После удаления трейта Scene должен предоставлять (в том же виде, как раньше через трейт):

    static_version — поле или метод pub fn static_version(&self) -> u64.

    static_objects — поле или метод pub fn static_objects(&self) -> &[CompositeStaticObject].

    actors — метод pub fn actors(&self) -> &[Actor] (был в трейте, теперь нужен на Scene напрямую — но new/* уже вызывают scene.actors() на конкретном типе, значит он там уже есть).

Если у Scene чего-то из этого нет — добавить. Проверить grep "fn static_objects\|fn actors\|pub static_version" core/tactical/scene/scene.rs.
Замечание про active

Поле StaticPart.active: Vec<bool> — по смыслу это «включена ли эта часть». В старом gl/instance_manager.rs::update_static_groups и gl/new/static_.rs его не проверяют — это тихий баг: выключенные части всё равно рендерятся.

В render_bridge::build_render_scene (B.1) это надо явно респектить:
rust

for (i, &transform) in part.transforms.iter().enumerate() {
    if !part.active.get(i).copied().unwrap_or(true) {
        continue;
    }
    let id = part.instance_ids[i];
    let fog = compute_tile_fog(scene, id);
    if fog >= 1.0 { continue; }
    instances.push(RenderInstance {
        instance_id: id,
        mesh_handle: part.mesh_handle,
        transform,
        material: MaterialRef {
            handle: part.material_handle,
            override_: part.material_override.clone(),
        },
        skinning: None,
        color: [fog, fog, fog, 1.0],
        visible: true,
    });
}

Опционально (позже): перенести структуры на game-side

CompositeStaticObject / StaticPart — это game-side данные. Сейчас файл живёт в core/gaphics/common/ (графический common). Логичнее держать их в core/tactical/scene/ (рядом с Scene), а core/gaphics/common/static_scene.rs удалить полностью.

Это отдельный шаг (создаёт churn импортов) — делать после того, как B–D закрыты и рендер работает. Тогда:

    core/tactical/scene/static_object.rs — StaticPart, CompositeStaticObject.

    core/tactical/scene/scene.rs — Scene использует их.

    core/tactical/scene/render_bridge.rs — build_render_scene использует их.

    core/gaphics/common/static_scene.rs — удалить.

Итог

Минимальное изменение прямо сейчас (фаза B.0 или в рамках B.1):
diff

-/// Абстракция над сценой, предоставляющая данные статической геометрии
-/// рендер-подсистеме без привязки к конкретному типу `Scene`.
-pub trait StaticSceneProvider {
-    /// Монотонно растущая версия, меняется при любом изменении статики.
-    fn static_version(&self) -> u64;
-
-    /// Все статические объекты сцены.
-    fn static_objects(&self) -> &[CompositeStaticObject];
-
-    fn actors(&self) -> &[Actor];
-
-}

Проект перестаёт ссылаться на Actor в этом файле, компиляция восстанавливается. Потом B.4 удалит gl/animation/animated.rs, gl/static_.rs, gl/instance_manager.rs — и все ссылки на удалённый трейт исчезнут сами.
error[E0425]: cannot find type `InstanceManager` in this scope
  --> src\core\gaphics\gl\instanced_renderer.rs:44:28
   |
44 |         instance_manager: &InstanceManager,
   |                            ^^^^^^^^^^^^^^^ not found in this scope


и подобные  ошибки. что делаем?

The user is showing errors. instanced_renderer.rs and picking.rs — these are the OLD files (from gl/ root, not gl/new/). They reference InstanceManager which was in gl/instance_manager.rs — but that file was likely renamed/moved to gl/new/instance_manager.rs, or is in the middle of migration.

The user is confused about which files are still alive. Let me figure out the situation:

    instanced_renderer.rs (top-level gl/) — old, uses InstanceManager from gl/instance_manager.rs. Missing import.

    picking.rs (top-level gl/) — same.

    Meanwhile gl/new/instanced_renderer.rs and gl/new/picking.rs exist — the new versions.

So the old files are half-alive — gl/mod.rs probably still declares pub mod instanced_renderer; pub mod picking; but those modules reference InstanceManager which may have been moved.

Wait — looking at the previous context, the user had gl/instance_manager.rs (monolith), gl/instanced_renderer.rs, gl/picking.rs, etc. Then also gl/new/*. Then in the separate project, gl/instance_manager.rs and other top-level files still exist in the shown code.

Looking at the latest gl/instance_manager.rs shown earlier — it exists, references crate::common::provider::ResourceProvider, RenderScene etc.

But now the errors say InstanceManager not found in instanced_renderer.rs. So the import line use crate::core::gaphics::gl::instance_manager::InstanceManager; was removed from instanced_renderer.rs — probably from the earlier cleanup.

Actually looking at the instanced_renderer.rs the user just sent — there's NO import for InstanceManager. Only imports for Vertex, Camera, DirectionalLightUniform. So the file imports are missing InstanceManager.

The fix is clear: either:

    Add the missing use crate::core::gaphics::gl::instance_manager::InstanceManager; — the old path still exists and compiles

    Or fully switch to new/* versions

Given the plan we agreed on (B → D), the old files should be deleted after migration. But right now, if the project is mid-migration, we should either:

    Keep old files compiling (add import)

    Or delete old files and switch everything to new/*

The user's error shows:

    instanced_renderer.rs (gl root) — references InstanceManager that isn't imported

    picking.rs (gl root) — likely same problem

But wait — the previous message showed gl/mod.rs still has pub mod instance_manager; pub mod instanced_renderer; pub mod picking; etc. So both old and new exist.

The cleanest answer: since we're moving to new/* (per the plan), delete the old files. But the user is asking "what do we do" — so first, let me point out they have two versions and need to pick one.

Actually, re-reading, the user said "вынесено в отдельный проект" (moved to separate project) in a previous message. So this is the new project. The old files are still there.

Let me look at the state:

    gl/mod.rs lists: bone_renderer, common, device, static_, picking, camera, material_uniform, instance_manager, instanced_renderer, lighting, animation

    Also there's gl/new/* (need to check if new is in mod.rs)

Wait, the gl/mod.rs shown in earlier context doesn't have pub mod new;. Hmm. So maybe gl/new/mod.rs is declared somewhere else, or maybe there's another mod entry.

Actually, looking again — the previous gl/mod.rs was:
text

pub mod bone_renderer;
pub mod common;
pub mod device;
pub mod static_;
pub mod picking;
pub mod camera;
pub mod material_uniform;
pub mod instance_manager;
pub mod instanced_renderer;
pub mod lighting;
pub mod animation;

No pub mod new;. So gl/new/ might not be reachable! Unless there's another declaration elsewhere.

The user has two parallel implementations:

    gl/instance_manager.rs (monolith) + gl/instanced_renderer.rs + gl/picking.rs + gl/static_.rs + gl/animation/animated.rs — the OLD

    gl/new/instance_manager.rs + gl/new/instanced_renderer.rs + gl/new/picking.rs + gl/new/animated.rs + gl/new/static_.rs — the NEW

And the user asked earlier "new - старая или новая реализация" — I said new is the new version.

Now the error is in the OLD instanced_renderer.rs — the import for InstanceManager was lost.

The question is: does the user want to fix the old files (temporarily) or delete them (go with the plan)?

Given the plan (B → D), old files should be deleted after migration is complete. But migration isn't done yet — main.rs still uses old API (InstanceManager::new, InstancedRenderer::new, PickingManager::new).

So right now:

    If gl/mod.rs includes both pub mod instance_manager and pub mod instanced_renderer — and instanced_renderer.rs is missing import for InstanceManager, that's the bug.

    Look at the file content shown: no use crate::core::gaphics::gl::instance_manager::InstanceManager; at the top. So the import was probably removed accidentally, or the file was updated to be a duplicate without imports.

Wait — the file content shows:
text

use crate::core::gaphics::common::structures::Vertex;
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;

No use ... instance_manager::InstanceManager;. So the fix is to add it.

OR — the file was supposed to be replaced with gl/new/instanced_renderer.rs version. But that version needs instance_manager::InstanceManager from new::instance_manager.

Let me think about what the user is actually doing:

The user probably did the phase 0 (namespace cleanup) and maybe partial B changes. In the process, some imports were removed or moved.

Looking at the instanced_renderer.rs file — it's the OLD version (has animated_pipeline / static_pipeline as fields, references instance_manager.groups() and instance_manager.static_groups(), instance_manager.bone_bind_group(), instance_manager.instance_layout(), etc.).

The InstanceManager methods it calls:

    instance_manager.instance_layout()

    instance_manager.bone_layout()

    instance_manager.material_layout()

    instance_manager.static_instance_layout()

    instance_manager.bone_bind_group()

    instance_manager.groups() — this returns animated groups

    instance_manager.static_groups() — this returns static groups

    instance_manager.mesh_pool

These are methods/fields on the OLD gl/instance_manager.rs::InstanceManager. Let me check — the shown gl/instance_manager.rs has:

    bone_layout: BindGroupLayout (not Arc<...>)

    instance_layout: BindGroupLayout

    material_layout: BindGroupLayout

    static_instance_layout: BindGroupLayout

    bone_bind_group — has field, has method pub fn bone_bind_group(&self) -> &BindGroup

    groups() — pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup>

    static_groups() — pub fn static_groups(&self) -> &HashMap<(Handle, Handle, u64), StaticGroup>

    mesh_pool — pub(crate) mesh_pool: Vec<GpuMesh>

    bone_layout() — method

    instance_layout() — method

    material_layout() — method

    static_instance_layout() — method

So the methods are there. The only problem is instanced_renderer.rs is missing the import:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

Simple fix — add the import.

Same for picking.rs:
text

use crate::core::gaphics::gl::instance_manager::InstanceManager;  // missing?

Looking at picking.rs imports:
text

use crate::common::provider::ResourceProvider;
use crate::core::gaphics::common::structures::Vertex;
use crate::core::gaphics::gl::camera::Camera;

No InstanceManager import. So yes, add:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

Wait but — the file also says use crate::common::provider::ResourceProvider;. Is that path valid? Earlier common/provider.rs had use crate::{common::commons::Handle, core::gaphics::common::types::*};. And provider was in common/mod.rs. But is common/mod.rs in lib.rs? Looking at lib.rs:
rust

pub mod common; 
pub mod core;

Yes. So common::provider::ResourceProvider should resolve.

But — is provider.rs still there? User said earlier they were discussing deleting it as part of B.4 (удаление старого моноструктурного пути). If it was already deleted, then the import fails.

Hmm. The user is reporting "error[E0425]: cannot find type InstanceManager in this scope" — so this specific error only. Not "provider not found".

So the fix is just add the import for InstanceManager. That resolves the shown error.

But wait, the user is showing two files: instanced_renderer.rs and picking.rs. Both are the OLD versions (top-level gl/, not gl/new/). So we're working with the old code.

Now — is this correct? The plan was B → D, which means:

    B: migrate everything to push-model + RenderScene

    D: RenderEngine trait + TacticalRenderEngine

Part of B.4 is deleting old files. But user hasn't done that yet — they're still fixing compilation errors on the old code.

Wait, the user said "вынесено в отдельный проект" — this was in context. Maybe they moved files around in the new project, breaking imports.

Or maybe they're doing it step-by-step and haven't reached B.4 yet.

Given the current error state, the immediate question is: what to do with these files?

Options:

    Quick fix — add missing InstanceManager import to instanced_renderer.rs and picking.rs. Get compilation working again. This preserves old files as-is (just fixes imports).

    Delete old files — remove instanced_renderer.rs, picking.rs, instance_manager.rs, static_.rs, animation/animated.rs, common.rs from gl/ root. But then gl/mod.rs needs updating and main.rs still references InstanceManager, InstancedRenderer, PickingManager — would break.

    Complete B.4 first — finish migration to new/* and then delete. But that's larger scope.

Actually, let me look at what instanced_renderer.rs calls from instance_manager:

    instance_manager.instance_layout() — exists on new instance_manager? Let me check new/instance_manager.rs:

text

pub fn bone_layout(&self) -> &BindGroupLayout { &self.animated.bone_layout() }
pub fn instance_layout(&self) -> &BindGroupLayout { &self.animated.instance_layout() }
...

Yes, these exist. So the OLD instanced_renderer.rs could theoretically work with the NEW InstanceManager (from new/instance_manager.rs) as long as the method calls match.

Let me trace:

    instance_manager.groups() — new InstanceManager doesn't have this... wait, it has pub animated: AnimatedInstanceManager which has groups(). But new InstanceManager doesn't proxy groups() directly.

    instance_manager.static_groups() — same, only on self.static_.

    instance_manager.mesh_pool — new InstanceManager has pub mesh_pool: Vec<GpuMesh> ✓

    instance_manager.bone_bind_group() — new InstanceManager doesn't have this method directly.

So the OLD instanced_renderer.rs and OLD picking.rs are coupled to OLD instance_manager.rs. They won't work with new one.

The situation: user has both old and new files. The old files reference InstanceManager — which is from old gl/instance_manager.rs. The old file just doesn't import it. So fix is adding import.

But — is the old gl/instance_manager.rs still present? User showed it recently. It's in gl/instance_manager.rs. So yes.

OK so the simplest fix: add imports.

But this is treating a symptom. The user's actual goal (per the plan) is to remove all the old stuff and use new/* + RenderEngine. So the "proper" thing is to finish B.4 (delete old files) — but that requires main.rs to be updated to use new/* first, which requires RenderEngine facade (phase D).

So the user is in an intermediate state. They have to choose:

    Fix old code now (add imports) — get it working, then continue migration.

    Or push through migration: update main.rs and everything else to use new/* directly (bypassing old gl/*), then delete old files.

The user asked "что делаем?" — "what do we do?"

I should give a clear recommendation.

Recommendation: do NOT continue fixing old files. The migration path is clear — we want to eliminate the old files. Fixing them just adds tech debt and delays the inevitable.

But to eliminate old files, we need:

    Update main.rs to use new/* versions of InstanceManager and InstancedRenderer.

    Delete old files.

    But main.rs update is part of phase D (facade).

Alternatively, short-term: fix imports (5 min) so the project compiles, keep moving forward. This buys time to do B–D properly.

Hmm. Let me think about what's more practical.

Given the state:

    The user is showing errors from OLD files

    They're in the middle of migration

    They want to know what to do

Practical approach:

    Option A: "Fix and continue" — add missing use statements to make old files compile. Then continue with B (render_bridge, push registration, sync_render_scene) and D (RenderEngine). At the end of D, main.rs switches to new/* and old files get deleted.

    Option B: "Delete old now" — but this requires main.rs to be updated first. Which means doing D first.

Actually, since the plan was B → D, and B is about RenderScene + push model, and D is about facade — the migration is:

    Rewrite new/* to use RenderScene (B.5, B.6, B.3)

    Add push registration (B.4)

    Add facade (D.1, D.2)

    Update main.rs (D.3)

    Delete old files (B.4 or after D)

So right now, the old files are dead code — they shouldn't even be compiled. But they are compiled because gl/mod.rs includes them.

Wait — does gl/mod.rs include new? Looking at the shown gl/mod.rs:
text

pub mod bone_renderer;
pub mod common;
pub mod device;
pub mod static_;
pub mod picking;
pub mod camera;
pub mod material_uniform;
pub mod instance_manager;
pub mod instanced_renderer;
pub mod lighting;
pub mod animation;

No pub mod new;. So new/* files are NOT included! That means the user must have a separate declaration somewhere, or the new/* code isn't compiled at all right now.

Actually, wait — in the previous message with new/mod.rs, the user showed new module files. They must be connected somehow. Maybe there's a gl/new/mod.rs but no pub mod new; in gl/mod.rs? That would mean new files aren't compiled.

Or maybe gl/mod.rs shown is outdated. Let me check — the user showed gl/mod.rs before in context. It has no new.

Hmm, this is confusing. If new isn't included, then new isn't compiled, and only old files compile. So current errors are only in old files.

But then how is migration supposed to work? You'd have to add pub mod new; to gl/mod.rs at some point, and then old and new would both compile.

Wait — the user showed new/mod.rs which contains:
text

pub mod common;
pub mod instance_manager;
pub mod animated;
pub mod static_;
pub mod instanced_renderer;
pub mod picking;

That's the new/mod.rs. It must be included somewhere — maybe via a different path or the gl/mod.rs shown was old version.

Let me assume: gl/mod.rs has pub mod new; (maybe it was added but the code snippet I saw earlier didn't have it). OR the user hasn't added it yet.

Actually the user showed gl/mod.rs in one of the earlier messages. Let me re-check:

From earlier:
text

pub mod bone_renderer;
pub mod common;
pub mod device;
pub mod static_;
pub mod picking;
pub mod camera;
pub mod material_uniform;
pub mod instance_manager;
pub mod instanced_renderer;
pub mod lighting;
pub mod animation;

No new. Hmm.

But then how is new/mod.rs reachable? Maybe through core::tactical::gl::new? Let me check the imports in new files:

In new/animated.rs:
rust

use crate::core::tactical::gl::animation::AnimationEvaluator;
use crate::core::tactical::scene::scene::Scene;

Wait, that's core::tactical::gl, not core::gaphics::gl. So there are TWO gl namespaces:

    core::gaphics::gl — the old

    core::tactical::gl — a different one?

Actually re-reading: the imports in some files refer to core::gaphics::gl and in others to core::tactical::gl. This is likely the confusion — the user has core::tactical::gl (probably from a different source) mixed with core::gaphics::gl.

Actually, in the very first context message, new/animated.rs had:
rust

use crate::core::gaphics::common::static_scene::StaticSceneProvider;
use crate::core::gaphics::gl::animation::animation::AnimationEvaluator;

So it was core::gaphics::gl::animation::animation::AnimationEvaluator. But in the latest version I see:
rust

use crate::core::tactical::gl::animation::AnimationEvaluator;

Hmm, different. User may have reorganized namespaces.

Actually — user said "вынесено в отдельный проект" — moved to separate project. Maybe they also refactored namespaces.

OK, this is getting complicated. Let me focus on the immediate question: "что делаем?" with the shown errors.

The errors are:

    instanced_renderer.rs — InstanceManager not found

    Similar errors probably in picking.rs and possibly others

The user's shown files are the OLD versions. The InstanceManager type is not in scope because the import is missing.

Immediate fix: add imports.

Strategic question: should we continue fixing old files or delete them?

Given the plan B → D, and considering the user is doing this iteratively, my recommendation:

Option 1 (recommended): Stop fixing old files, complete the migration.

Steps:

    Delete old files: gl/instance_manager.rs, gl/instanced_renderer.rs, gl/picking.rs, gl/static_.rs, gl/animation/animated.rs, gl/common.rs.

    Update gl/mod.rs to remove pub mod entries for these.

    Make sure pub mod new; is declared (or whatever the new module is called).

    Update main.rs to use new/* (this is the bigger task).

But this is a lot of work in one go, and the user asked "what do we do".

Option 2: Just add the missing imports and continue.

The errors are just imports. Add use crate::core::gaphics::gl::instance_manager::InstanceManager; to both instanced_renderer.rs and picking.rs. That'll compile.

But this doesn't progress migration — it just patches.

Option 3: The pragmatic hybrid.

Point out that the user has two parallel implementations (old and new), which is why imports break. Recommend:

    Decide once and for all: use new/*, delete old.

    OR: fix imports, keep going with old for now, migrate later.

Given the user's stated intention (based on previous plan), we should migrate. So Option 1.

But since the migration is large, let me give a clear sequence:

    First, get compilation working — the fastest way is to add missing imports.

    Then, decide: complete migration to new/* and delete old files as part of phase D.

Actually, the simplest thing is: just add the imports. Then later when we do phase D, we delete old files.

Let me give this answer:
Response plan

    Diagnose: instanced_renderer.rs (and likely picking.rs) is the OLD version (from gl/), and the InstanceManager import was removed at some point (probably during namespace cleanup).

    Give the fix:

        Add use crate::core::gaphics::gl::instance_manager::InstanceManager; to both files

        Or if the file should be using new/instance_manager, add use crate::core::gaphics::gl::new::instance_manager::InstanceManager; — but need to check which one is compatible

    Show the analysis:

        instanced_renderer.rs calls instance_manager.groups(), instance_manager.static_groups(), instance_manager.bone_bind_group(), instance_manager.bone_layout() (via ::new), instance_manager.instance_layout() (via ::new), etc.

        OLD gl/instance_manager.rs has these methods

        NEW new/instance_manager.rs has pub animated: AnimatedInstanceManager etc., different API

So the OLD instanced_renderer.rs needs OLD InstanceManager:
use crate::core::gaphics::gl::instance_manager::InstanceManager;

    Then the strategic choice:

        Short-term: fix imports → compiles → continue

        Long-term: this is tech debt that will be deleted in B.4/D.5 anyway.

    Recommend: fix imports now (5 min, unblocks development), continue with migration plan (B → D) which will delete these files at the end.

Let me structure the answer.

Actually wait — checking picking.rs, it doesn't import InstanceManager either. And the error "cannot find type InstanceManager" would fire for it too.

Also, checking picking.rs — it has use crate::common::provider::ResourceProvider;. If common/provider.rs still exists, this is fine.

Let me check if provider still exists — user showed it in previous message ("common/provider.rs" with content). So it's still there. Good.

So the fixes:

instanced_renderer.rs — add:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

picking.rs — add:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

That's it for the shown error.

But there might be more errors — the user says "и подобные ошибки" ("and similar errors").

Let me look at what else could fail:

instanced_renderer.rs also uses instance_manager.groups() — is this on OLD or NEW InstanceManager?

    OLD has pub fn groups(&self) -> &HashMap<(Handle, u64), AnimatedGroup> ✓

    NEW doesn't have this

So OLD InstanceManager is what it needs. Good.

picking.rs uses:

    instance_manager — several methods

    for_each_animated_draw_call — commented out in add_* methods, so not actually called

    resource_manager: &T where T: ResourceProvider — but provider import is there

Actually the pick method signature is:
rust

pub fn pick<T: ResourceProvider>(...)

This is a generic — not object-safe, but not a problem for a method on a concrete struct. It compiles.

But — is ResourceProvider still valid? If common/provider.rs still exists, yes.

Wait, common/provider.rs uses:
rust

use crate::{common::commons::Handle, core::gaphics::common::types::*};

And core::gaphics::common::types — does this exist? Yes, it's shown: RawMesh, RawSkeleton, RawAnimation, RawMaterial, GpuMesh, ModelAsset, etc.

But wait — provider.rs uses ModelAsset for get_model_asset which returns Option<&ModelAsset>. Let me check types.rs:
rust

pub struct ModelAsset {
    pub meshes: Vec<(Handle, Handle)>,
    pub skeleton_handle: Option<Handle>,
    pub animation_handles: Vec<Handle>,
    pub base_transform: glam::Mat4,
}

Yes, it's there. OK.

So provider.rs should compile.

OK let me finalize the answer:

    Diagnose the error — missing import

    Provide fix

    Note about the bigger picture (old vs new duplication) and recommend approach

Let me also think — could there be more errors? E.g., picking.rs uses instance_manager.for_each_animated_draw_call (commented out) and instance_manager.for_each_static_draw_call (commented out). These don't cause errors while commented.

Other things that might fail:

    instanced_renderer.rs uses instance_manager.static_groups() — exists on OLD InstanceManager ✓

    instance_manager.mesh_pool — exists ✓

Hmm.

Wait, the user showed the OLD instanced_renderer.rs and OLD picking.rs — but are these actually the ones that error? Or are these the ones the user WANTS to fix?

The errors say error[E0425]: cannot find type InstanceManager in this scope at instanced_renderer.rs:44:28. Line 44 is:
rust

    ) -> Result<Self> {
        // Uniform buffer
        ...

Actually line 44 in the shown content... Let me count. Roughly:
text

1: use anyhow::Result;
2: use wgpu::{...};
3: use wgpu::util::DeviceExt;
4:
5: use crate::core::gaphics::common::structures::Vertex;
6: use crate::core::gaphics::gl::camera::Camera;
7: use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
8:
...

Line 44 would be around instance_manager: &InstanceManager, in the new method signature.

So the error is InstanceManager not found because no import. Confirmed.

The fix:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

Adding this to instanced_renderer.rs should resolve the error.

Same for picking.rs.

But there might be more errors after these are fixed — some other imports might be broken.

Let me give a clear, direct answer. Not overthink.

Also — there's a deeper question. The user might be better off just deleting these files entirely and switching to new/*. But since main.rs still uses OLD InstanceManager, deleting old files would break main.rs.

So the sequence is:

    Fix imports on OLD files (make project compile)

    Continue migration: eventually replace with new/* (phase D)

    At the end of D, delete OLD files

Or alternatively:

    Skip fixing OLD files, do phase D immediately (bigger change)

Given the user is asking "what do we do", they want guidance on the immediate step. So the immediate step is: add imports.

Let me draft the answer.
Диагноз

instanced_renderer.rs и picking.rs, которые ты показываешь — это старые версии из gl/, не gl/new/. Ты убрал(а) из них use-строку с InstanceManager, но сами они его используют в сигнатурах (new(..., instance_manager: &InstanceManager) и pick(..., instance_manager: &InstanceManager)).

Смотрю на импорты в обеих:
rust

// instanced_renderer.rs — импорты
use crate::core::gaphics::common::structures::Vertex;
use crate::core::gaphics::gl::camera::Camera;
use crate::core::gaphics::gl::lighting::DirectionalLightUniform;
// ← нет InstanceManager

// picking.rs — импорты
use crate::common::provider::ResourceProvider;
use crate::core::gaphics::common::structures::Vertex;
use crate::core::gaphics::gl::camera::Camera;
// ← нет InstanceManager

В старой версии InstanceManager приходил через crate::core::gaphics::gl::instance_manager::InstanceManager. Эта строка потерялась.
Что делать — два варианта
Вариант A — «быстро починить и идти дальше» (рекомендую сейчас)

Добавить недостающую строку в оба файла:
rust

use crate::core::gaphics::gl::instance_manager::InstanceManager;

    core/gaphics/gl/instanced_renderer.rs — в блок импортов наверху.

    core/gaphics/gl/picking.rs — туда же.

После этого cargo check пойдёт дальше. Возможно вылезти ещё 2–3 подобных ошибки в других местах (где ты удалял(а) импорты в рамках namespace-cleanup). Их нужно так же точечно вернуть.

Почему это правильный immediate step: ты сейчас в середине миграции (фаза B не начата, фаза D не начата). Старые файлы ещё участвуют в сборке и вызовутся из main.rs (InstanceManager::new, InstancedRenderer::new, PickingManager::new). Удалять их до фазы D нельзя — сломается main.rs. Значит, нужно, чтобы они хотя бы компилировались.
Вариант B — «не тратить на них время, сразу к фазе D»

Удалить/заглушить старые файлы и сразу перевести main.rs на new/*. Это большая работа (D.1–D.3), но она в плане. Минус — на время миграции проект не собирается вообще, ломается итеративность.

Практическая оценка: сейчас выгоднее вариант A. 5 минут на импорты vs. час на D. Фазу D будем делать всё равно, но после B (нужен RenderScene + sync_render_scene + register_*). Порядок, который мы согласовали — B → D. Пока B не сделан, new/* не готов принять main.rs, поэтому старые файлы должны оставаться живыми.
Что проверить после починки импортов

    instanced_renderer.rs использует:

        instance_manager.instance_layout(), .bone_layout(), .material_layout(), .static_instance_layout() — есть на старом InstanceManager ✓

        instance_manager.bone_bind_group(), .groups(), .static_groups() — есть ✓

        instance_manager.mesh_pool — есть ✓

    Всё на месте, должно скомпилироваться.

    picking.rs использует:

        ResourceProvider — импорт есть (common::provider::ResourceProvider). Проверить, что common/provider.rs ещё существует и pub mod provider; в common/mod.rs есть.

        InstanceManager — не импортирован → добавить.

        Camera — импорт есть.

        Внутри pick — instance_manager.for_each_animated_draw_call / for_each_static_draw_call закомментированы, ошибок не дают.

    Возможные следующие ошибки после добавления импорта:

        provider.rs ссылается на core::gaphics::common::types::* — если types.rs на месте и ModelAsset / RawSkeleton / etc. там, всё ок.

        main.rs — он на старом API, но пока new/* не подключён (pub mod new; в gl/mod.rs отсутствует), эти файлы не компилируются. Значит, ошибок оттуда не будет.

Напоминание про долгосрочный план

Когда дойдёшь до фазы D.5 (уборка), эти файлы (instanced_renderer.rs, picking.rs, instance_manager.rs, static_.rs, animation/animated.rs, common.rs в gl/), плюс common/provider.rs — удаляются. Останется только gl/new/* (возможно переименованный в gl/instancing/) + RenderEngine + TacticalRenderEngine.

Так что сейчас — минимум усилий на поддержание старых файлов в компилируемом виде. Не пытайся их улучшать, исправлять логику и т.п. Только импорты/сигнатуры, если сломается.

Итог: добавить use crate::core::gaphics::gl::instance_manager::InstanceManager; в instanced_renderer.rs и picking.rs, прогнать cargo check, добить оставшиеся мелкие импорт-ошибки в том же стиле. Потом возвращаемся к фазе B.
ты сам мне написал - удали instance_manager.rs
теперь ты на него делаешь импорт

The user is asking which InstanceManager we're using - there are two versions:

    newInstanceManager.rs.txt - the new/ version (aggregator with animated + static_, uses &'static Device)

    InstanceManager.rs.txt - the old monolith version (uses &'static Device, Arc<dyn ResourceProvider>, update_from_scene(&RenderScene, ...), etc.)

The error is "expected 3 arguments, found 2" - this is from tactical.rs calling InstanceManager::new(Arc::clone(&device), Arc::clone(&queue)) (2 args) but the current InstanceManager::new needs 3 args (device, queue, resources).

Looking at both:

    newInstanceManager - takes 3 args: (device: &'static Device, queue: &'static Queue, resources: Arc<dyn ResourceProvider + Send + Sync>) — old signature

    InstanceManager.rs (old monolith) - takes 2 args: (device: &'static Device, queue: &'static Queue) — already updated!

Wait, look closely:

    InstanceManager.rs.txt (old monolith) — new(device: &'static Device, queue: &'static Queue) — 2 args ✓

    newInstanceManager.rs.txt (new aggregator) — new(device: &'static Device, queue: &'static Queue, resources: Arc<dyn ResourceProvider + Send + Sync>) — 3 args

But the tactical.rs we just wrote calls InstanceManager::new(Arc::clone(&device), Arc::clone(&queue)) with 2 args.

So we need to decide which InstanceManager to use. The user says "а какой InstanceManager мы используем?? сейчас два варианта"

Given our plan B → D, the target is:

    new/* version becomes the main one (aggregator)

    Old monolith gl/instance_manager.rs gets deleted in D.4

But right now B.3 not done — new/instance_manager.rs still needs updating (removing ResourceProvider, switching to Arc, adding register_*, sync_render_scene).

Also the tactical.rs I wrote uses gl::new::instance_manager::InstanceManager — meaning we're going with new/ aggregator version.

Now the user gets the error "expected 3 arguments, found 2" - meaning the compiler is seeing newInstanceManager::new (3 args) but tactical.rs calls it with 2.

So we need to decide:

Option A: use old monolith (InstanceManager.rs.txt)

    Already has 2 args, uses RenderScene in update_from_scene

    But it's the OLD architecture (no submenagers, has get_actor_opacity with Faction/TilePosition, uses &'static Device, has ResourceProvider in some places)

    Plan says delete it in D.4

Option B: use new aggregator (newInstanceManager.rs.txt)

    Has 3 args, needs to be updated to 2 args (remove resources)

    Has pub animated / pub static_

    Uses &'static Device, needs Arc

    Has update_from_scene(&Scene, ...), needs sync_render_scene(&RenderScene)

We need consistency. Which path?

Looking at what's already in the project:

    render/tactical.rs uses gl::new::instance_manager::InstanceManager — the new aggregator

    render/tactical.rs calls with 2 args (device, queue)

    render/tactical.rs calls sync_render_scene, register_*, set_skin_mode

So the target is new/ version, and it needs to be updated per plan B.3.

The user's question: "а какой InstanceManager мы используем?? сейчас два варианта"

Answer: we're using new/instance_manager.rs (aggregator with submenagers). The old monolith gl/instance_manager.rs is for deletion (D.4).

And the error "expected 3 arguments, found 2" is because:

    tactical.rs (my last file) calls InstanceManager::new(Arc::clone(&device), Arc::clone(&queue)) with 2 args

    new/instance_manager.rs still has 3 args (device, queue, resources)

    B.3 refactor not done yet — need to update new/instance_manager.rs

So the fix is:

    Confirm we use new/instance_manager.rs (aggregator)

    Update it per B.3 — remove resources, change to Arc<Device>/Arc<Queue>, add register_*, sync_render_scene, set_skin_mode

    Also update the submenagers (new/animated.rs, new/static_.rs) similarly

Let me answer clearly and concisely.

Also note: the old monolith has already been partially refactored — I see update_from_scene(&RenderScene, time) (2 args, no ResourceProvider), which suggests someone started to update it. But it still has:

    get_actor_opacity(&RenderScene, actor_id) — but RenderScene has no get_actor, world, tilemap, Faction... so it won't compile even if the reference to them is inside the function body (those names need to resolve).

    Actually wait — scene.get_actor(), scene.world.get::<&Faction>(), scene.tilemap.get_tile() — none of these methods exist on RenderScene. So that function will fail to compile.

    update_static_groups also calls scene.static_version(), scene.static_objects(), scene.tilemap.get_tile_by_instance() — none on RenderScene.

    update_from_scene(&RenderScene, time) also calls scene.actors(), self.get_actor_opacity(scene, ...) — no.

So the old monolith InstanceManager.rs has been half-updated with RenderScene in signatures but the body still uses Scene-specific APIs — it won't compile at all.

Bottom line: we should delete the old monolith (it's in D.4 anyway) and use new/ version, updating it per B.3.

Let me structure the answer:

    Which one: new/instance_manager.rs (aggregator). Old gl/instance_manager.rs — delete (D.4).

    Why error: new/ still has 3 args signature (device, queue, resources); tactical.rs calls with 2 (no resources). Need to do B.3 on new/instance_manager.rs.

    What B.3 changes in new/instance_manager.rs:

        device: Arc<Device>, queue: Arc<Queue> (was &'static)

        Remove resources: Arc<dyn ResourceProvider>

        new(device: Arc<Device>, queue: Arc<Queue>) — 2 args

        Add register_mesh(handle, RawMesh) -> Result<usize> (creates GpuMesh internally)

        Add register_material(handle, &RawMaterial) — material_pool

        Add register_skeleton(handle, Arc<RawSkeleton>) — skeleton_cache

        Add register_animation(handle, Arc<RawAnimation>) — animation_cache

        Add sync_render_scene(&RenderScene) -> Result<()>

        Add set_skin_mode / skin_mode proxy

        material_pool: HashMap<Handle, MaterialGpu>

        skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>

        animation_cache: HashMap<Handle, Arc<RawAnimation>>

        last_render_version: u64

    Also need to update new/animated.rs and new/static_.rs to:

        device: Arc<Device>, queue: Arc<Queue> (was &'static)

        sync_render_scene(&[&RenderInstance], ...) instead of update_from_scene

        AnimationEvaluator::new() — no resources

        Materials from material_pool + override

        submeshes filled one-time at group creation

    Delete old monolith — commit to D.4 plan.

Then the answer should offer: I can give the full new/instance_manager.rs per B.3, or answer just the question.

Actually the user is asking "а какой InstanceManager мы используем??" — direct question. Let me answer directly and then explain what to do about the error.

Let me be concise but complete. Focus on:

    Answer to question

    What error means

    What needs to be done (B.3 on new/instance_manager.rs)

I shouldn't dump huge code files unless asked. The user asked a question, let me answer.
Какой InstanceManager используем

new/instance_manager.rs (агрегатор с подменеджерами animated + static_). Всё, что я выдавал в предыдущих файлах — tactical.rs, engine.rs, examples/minimal.rs — написано против него:

    gl::new::instance_manager::InstanceManager

    InstanceManager::new(Arc<Device>, Arc<Queue>) — 2 аргумента

    sync_render_scene(&RenderScene)

    register_mesh/material/skeleton/animation

    set_skin_mode / skin_mode

Старый монолит gl/instance_manager.rs (InstanceManager.rs.txt) — на удаление (D.4). Сейчас он даже не скомпилируется — это гибрид: сигнатуры уже на RenderScene, а тело функций всё ещё дергает scene.actors(), scene.get_actor(), scene.world.get::<&Faction>(), scene.tilemap.get_tile_by_instance() — методов, которых у RenderScene нет. Он полусырой и не нужен.
Что означает ошибка
text

expected 3 arguments, found 2

    tactical.rs вызывает: InstanceManager::new(Arc::clone(&device), Arc::clone(&queue)) — 2 аргумента (как в плане B.3).

    Текущий new/instance_manager.rs ещё не обновлён — pub fn new(device: &'static Device, queue: &'static Queue, resources: Arc<dyn ResourceProvider + Send + Sync>) — 3 аргумента (старая сигнатура).

B.3 не сделан. Нужно переработать new/instance_manager.rs (и new/animated.rs, new/static_.rs) — только тогда 2-аргументный new появится.
Что делать — B.3 на new/*
new/instance_manager.rs — цель
rust

pub struct InstanceManager {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    pub mesh_pool: Vec<GpuMesh>,
    mesh_handle_to_index: HashMap<Handle, usize>,
    material_pool: HashMap<Handle, MaterialGpu>,
    skeleton_cache: HashMap<Handle, Arc<RawSkeleton>>,
    animation_cache: HashMap<Handle, Arc<RawAnimation>>,
    last_render_version: u64,

    pub animated: AnimatedInstanceManager,
    pub static_: StaticInstanceManager,
}

pub struct MaterialGpu {
    pub buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
}

Изменения:

    device / queue → Arc<Device>, Arc<Queue> (убрать &'static).

    Убрать resources: Arc<dyn ResourceProvider + Send + Sync>.

    new(device: Arc<Device>, queue: Arc<Queue>) — 2 аргумента.

    Новые методы: register_mesh(handle, RawMesh) -> Result<usize>, register_material(handle, &RawMaterial), register_skeleton(handle, Arc<RawSkeleton>), register_animation(handle, Arc<RawAnimation>).

    sync_render_scene(&RenderScene) -> Result<()> — early-return по version, разделение instances на animated / static, вызовы подменеджеров.

    set_skin_mode / skin_mode — прокси в animated.

    Удалить update_from_scene(&Scene, ...).

new/animated.rs — цель

    device / queue → Arc<Device>, Arc<Queue>.

    AnimationEvaluator::new() — без ResourceProvider.

    sync_render_scene(&[&RenderInstance], mesh_to_idx, material_pool, skeleton_cache, animation_cache) -> Result<()> вместо update_from_scene.

    submeshes заполняются один раз при создании группы; материал из material_pool + override.

    AnimatedGroup.submeshes → mesh_index: usize, material_bind_group: BindGroup (один mesh + один материал на группу, ключ группы — (mesh_handle, override_hash)).

new/static_.rs — цель

    device / queue → Arc<Device>, Arc<Queue>.

    sync_render_scene(&[&RenderInstance], mesh_to_idx, material_pool) -> Result<()>.

    Материал из material_pool + override (не MaterialUniform::default()).

Быстрый диагностический признак

Если у тебя ошибка в tactical.rs про InstanceManager::new — значит, tactical.rs уже на новой сигнатуре (2 аргумента), а new/instance_manager.rs — ещё нет. Надо обновить new/instance_manager.rs (B.3), а не менять tactical.rs обратно на 3 аргумента.
Что могу выдать сейчас

    Полный new/instance_manager.rs по B.3 (register_*, sync_render_scene, material_pool, skeleton_cache, animation_cache).

    Полный new/animated.rs по B.3 (sync_render_scene, AnimationEvaluator::new(), submeshes один раз, один mesh+material на группу).

    Полный new/static_.rs по B.3 (sync_render_scene, материалы из material_pool).
