
//pub mod bone_renderer;   // фаза A-релиза: дубль bone_renderer в gl/animation/ (warning-источник), файл остаётся
//pub mod common;          // фаза A-релиза: дубль InstanceData с багом раскладки @24/@40 в мёртвом пути — вне компиляции
//pub mod device;          // фаза A-релиза: GraphicsContext мёртв (0 ссылок вне файла), файл остаётся
//pub mod picking;         // старый путь удалён из дерева ранее
pub mod camera;
pub mod material_uniform;
//pub mod instanced_renderer; // старый путь удалён из дерева ранее
pub mod lighting;
pub mod animation;
//pub mod instance_manager;   // старый путь удалён из дерева ранее
pub mod new;
//pub mod raycast;         // фаза A-релиза: 0 внешних ссылок (неиспользуемый импорт GpuMesh), файл остаётся