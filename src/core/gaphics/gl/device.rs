use anyhow::Result;
use wgpu::{Device, Queue, Instance, Adapter};

pub struct GraphicsContext {
    pub instance: Instance,
    pub device: Device,
    pub queue: Queue,
    pub adapter: Adapter,
}

impl GraphicsContext {
    pub async fn new() -> Result<Self> {
        let instance = Instance::new(wgpu::InstanceDescriptor::default());
        let adapter: Adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .expect("Failed to find adapter");
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: None,
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await?;
        Ok(Self { instance, device, queue, adapter })
    }
}