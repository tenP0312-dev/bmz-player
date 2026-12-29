use super::*;

pub(super) fn create_rect_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bmz-render rect shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(RECT_SHADER)),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("bmz-render rect pipeline layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bmz-render rect pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: RECT_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 16,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                ],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn create_image_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bmz-render image bind group layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

pub(super) fn create_image_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("bmz-render image sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

pub(super) fn create_image_sampler_linear(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("bmz-render image sampler linear"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

/// Samplers for Skin Scene `wrapX` / `wrapY` `repeat`: `[linear]`, then x / y / both axes.
pub(super) fn create_repeat_image_samplers(device: &wgpu::Device) -> [[wgpu::Sampler; 3]; 2] {
    [wgpu::FilterMode::Nearest, wgpu::FilterMode::Linear].map(|filter| {
        [(true, false), (false, true), (true, true)].map(|(repeat_x, repeat_y)| {
            let address = |repeat| {
                if repeat { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge }
            };
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("bmz-render image sampler repeat"),
                address_mode_u: address(repeat_x),
                address_mode_v: address(repeat_y),
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            })
        })
    })
}

pub(super) fn create_default_image_textures(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    generation: u64,
) -> HashMap<TextureId, PreparedTexture> {
    let mut textures = HashMap::new();
    textures.insert(
        TextureId(0),
        create_rgba_texture(device, queue, generation, TextureId(0), 1, 1, &[255, 255, 255, 255])
            .expect("valid fallback texture"),
    );
    textures
}

/// A new value for each `WgpuRenderer` created in this process.
pub(super) fn next_gpu_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone)]
pub(super) struct GpuUploadTarget {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) generation: u64,
}

/// GPU テクスチャアップロード機能のハンドル。`Renderer` と共有する現在の
/// `wgpu::Device` / `Queue` を参照し、メインスレッド外 (skin upload worker) から
/// RGBA8 をアップロードできる。renderer を作り直すと新しい device を使い、
/// GPU が外れている間のアップロードは失敗する。
/// `Renderer::gpu_uploader` で取得する。`Send + Clone`。
#[derive(Clone)]
pub struct GpuUploader {
    pub(super) target: std::sync::Arc<std::sync::RwLock<Option<GpuUploadTarget>>>,
}

impl GpuUploader {
    fn current(&self) -> Result<GpuUploadTarget> {
        self.target
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .context("GPU device is not attached")
    }

    /// The current device's `max_texture_dimension_2d`, read from it (never
    /// cached). 0 while no device is attached, so no texture fits.
    pub fn max_texture_dimension_2d(&self) -> u32 {
        self.current().map_or(0, |target| target.device.limits().max_texture_dimension_2d)
    }

    /// RGBA8 バイト列を GPU テクスチャへアップロードして `PreparedTexture` を返す。
    pub fn upload(&self, width: u32, height: u32, rgba: &[u8]) -> Result<PreparedTexture> {
        let GpuUploadTarget { device, queue, generation } = self.current()?;
        validate_rgba_texture_for_device(
            device.limits().max_texture_dimension_2d,
            width,
            height,
            rgba,
        )?;
        let texture = create_empty_rgba_texture(&device, width, height);
        copy_rgba_off_queue(&device, &queue, &texture, width, height, rgba);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(PreparedTexture { generation, texture, view, width, height, yuv: None })
    }
}

pub(super) fn create_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    generation: u64,
    id: TextureId,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<PreparedTexture> {
    validate_rgba_texture_for_device(
        device.limits().max_texture_dimension_2d,
        width,
        height,
        rgba,
    )?;
    let texture = create_empty_rgba_texture(device, width, height);
    write_rgba_texture(queue, &texture, width, height, rgba);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    tracing::debug!(texture_id = id.0, width, height, "registered render image texture");
    Ok(PreparedTexture { generation, texture, view, width, height, yuv: None })
}

fn create_empty_rgba_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bmz-render image texture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Fills `texture` from its own staging buffer and command buffer.
/// `Queue::write_texture` holds the queue's lock while it copies the pixels, so a
/// large skin image uploaded by a worker would stall the frame being drawn.
fn copy_rgba_off_queue(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    let row_bytes = width as usize * 4;
    let padded_row_bytes = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("bmz-render worker texture upload"),
        size: padded_row_bytes as u64 * u64::from(height),
        usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: true,
    });
    {
        let mut mapped = buffer.slice(..).get_mapped_range_mut();
        if row_bytes == padded_row_bytes {
            mapped.copy_from_slice(rgba);
        } else {
            for (row, source) in rgba.chunks_exact(row_bytes).enumerate() {
                let start = row * padded_row_bytes;
                mapped.slice(start..start + row_bytes).copy_from_slice(source);
            }
        }
    }
    buffer.unmap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("bmz-render worker texture upload"),
    });
    encoder.copy_buffer_to_texture(
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row_bytes as u32),
                rows_per_image: Some(height),
            },
        },
        texture.as_image_copy(),
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
}

pub(super) fn validate_rgba_texture_for_device(
    limit: u32,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<()> {
    anyhow::ensure!(
        width <= limit && height <= limit,
        "image dimensions {width}x{height} exceed GPU texture limit {limit}"
    );
    validate_rgba_texture(width, height, rgba)
}

pub(super) fn write_rgba_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

pub(super) fn create_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    blend_mode: BlendMode,
) -> wgpu::RenderPipeline {
    let fragment_entry = match blend_mode {
        BlendMode::Composite(_) | BlendMode::MultiplyAlpha => "fs_composite",
        BlendMode::InvertRgb => "fs_invert",
        _ => "fs_main",
    };
    let label = match blend_mode {
        BlendMode::Normal => "bmz-render image pipeline",
        BlendMode::InvertRgb => "bmz-render inverted RGB image pipeline",
        BlendMode::Add => "bmz-render additive image pipeline",
        BlendMode::Subtract => "bmz-render subtractive image pipeline",
        BlendMode::Multiply => "bmz-render multiply image pipeline",
        BlendMode::MultiplyAlpha => "bmz-render alpha multiply image pipeline",
        BlendMode::InvertDestination => "bmz-render invert destination image pipeline",
        BlendMode::Premultiplied => "bmz-render premultiplied image pipeline",
        BlendMode::LayerMask => "bmz-render layer-mask image pipeline",
        BlendMode::Composite(_) => "bmz-render composite image pipeline",
    };
    create_image_quad_pipeline(
        device,
        format,
        layout,
        shader,
        fragment_entry,
        label,
        Some(image_blend_state(blend_mode)),
    )
}

pub(super) fn image_quad_shader(device: &wgpu::Device, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bmz-render image shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
    })
}

pub(super) fn image_quad_layout(
    device: &wgpu::Device,
    bindings: &wgpu::BindGroupLayout,
) -> wgpu::PipelineLayout {
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("bmz-render image pipeline layout"),
        bind_group_layouts: &[Some(bindings)],
        immediate_size: 0,
    })
}

pub(super) fn create_image_quad_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment_entry: &'static str,
    label: &'static str,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: IMAGE_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 16,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 32,
                        shader_location: 2,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 48,
                        shader_location: 3,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 64,
                        shader_location: 4,
                        format: wgpu::VertexFormat::Float32x2,
                    },
                ],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn image_blend_state(blend_mode: BlendMode) -> wgpu::BlendState {
    match blend_mode {
        BlendMode::Composite(mode) => {
            use wgpu::BlendFactor::*;
            let (src_factor, dst_factor) = match mode {
                1 => (OneMinusDstAlpha, One),
                2 => (DstAlpha, Zero),
                3 => (Zero, SrcAlpha),
                4 => (OneMinusDstAlpha, Zero),
                5 => (Zero, OneMinusSrcAlpha),
                6 => (DstAlpha, OneMinusSrcAlpha),
                7 => (OneMinusDstAlpha, SrcAlpha),
                8 => (OneMinusDstAlpha, OneMinusSrcAlpha),
                9 => (One, One),
                10 | 11 => (One, Zero),
                12 => (OneMinusDst, OneMinusSrcAlpha),
                _ => (One, OneMinusSrcAlpha),
            };
            let color = wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            let alpha = if mode == 12 {
                wgpu::BlendComponent {
                    src_factor: Zero,
                    dst_factor: One,
                    operation: wgpu::BlendOperation::Add,
                }
            } else {
                color
            };
            wgpu::BlendState { color, alpha }
        }
        BlendMode::Normal | BlendMode::InvertRgb | BlendMode::LayerMask => {
            wgpu::BlendState::ALPHA_BLENDING
        }
        BlendMode::Subtract => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::ReverseSubtract,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        },
        // Premultiplied source: D * (S * A) + D * (1 - A).
        BlendMode::MultiplyAlpha => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        },
        BlendMode::Multiply => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
        },
        BlendMode::InvertDestination => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        },
        BlendMode::Premultiplied => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        },
        BlendMode::Add => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        },
    }
}

pub(super) fn create_text_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bmz-render text bind group layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

pub(super) fn create_text_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("bmz-render text sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

pub(super) struct TextPipelines {
    normal: wgpu::RenderPipeline,
    add: wgpu::RenderPipeline,
    subtract: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,
    multiply_alpha: wgpu::RenderPipeline,
    invert_destination: wgpu::RenderPipeline,
    invert_rgb: wgpu::RenderPipeline,
}

impl TextPipelines {
    pub(super) fn get(&self, blend: BlendMode) -> &wgpu::RenderPipeline {
        match blend {
            BlendMode::Add => &self.add,
            BlendMode::Subtract => &self.subtract,
            BlendMode::Multiply => &self.multiply,
            BlendMode::MultiplyAlpha => &self.multiply_alpha,
            BlendMode::InvertDestination => &self.invert_destination,
            BlendMode::InvertRgb => &self.invert_rgb,
            _ => &self.normal,
        }
    }
}

pub(super) fn create_text_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    bind_group_layout: &wgpu::BindGroupLayout,
) -> TextPipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bmz-render text shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(TEXT_SHADER)),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("bmz-render text pipeline layout"),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });

    let create = |blend| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bmz-render text pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: TEXT_INSTANCE_BYTES as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 48,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 64,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(match blend {
                    BlendMode::InvertRgb => "fs_invert",
                    BlendMode::MultiplyAlpha => "fs_multiply_alpha",
                    BlendMode::Multiply | BlendMode::InvertDestination => "fs_masked",
                    _ => "fs_main",
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(image_blend_state(blend)),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    TextPipelines {
        normal: create(BlendMode::Normal),
        add: create(BlendMode::Add),
        subtract: create(BlendMode::Subtract),
        multiply: create(BlendMode::Multiply),
        multiply_alpha: create(BlendMode::MultiplyAlpha),
        invert_destination: create(BlendMode::InvertDestination),
        invert_rgb: create(BlendMode::InvertRgb),
    }
}

pub(super) const RECT_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let local = corners[vertex_index];
    let pos01 = rect.xy + local * rect.zw;

    var out: VertexOutput;
    out.position = vec4<f32>(pos01.x * 2.0 - 1.0, 1.0 - pos01.y * 2.0, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

pub(super) const IMAGE_SHADER: &str = r#"
@group(0) @binding(0)
var image_texture: texture_2d<f32>;
@group(0) @binding(1)
var image_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) rotation: vec4<f32>,
    @location(4) post_scale: vec2<f32>,
) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let local = corners[vertex_index];
    let pivot = rotation.yz;
    let relative = (local - pivot) * rect.zw;
    let aspect = max(rotation.w, 0.0001);
    let relative_aspect = vec2<f32>(relative.x * aspect, relative.y);
    let c = cos(rotation.x);
    let s = sin(rotation.x);
    let rotated_aspect = vec2<f32>(
        relative_aspect.x * c - relative_aspect.y * s,
        relative_aspect.x * s + relative_aspect.y * c,
    );
    let rotated = vec2<f32>(rotated_aspect.x / aspect, rotated_aspect.y);
    let pos01 = rect.xy + pivot * rect.zw + rotated * post_scale;

    var out: VertexOutput;
    out.position = vec4<f32>(pos01.x * 2.0 - 1.0, 1.0 - pos01.y * 2.0, 0.0, 1.0);
    out.uv = uv_rect.xy + local * uv_rect.zw;
    out.tint = tint;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(image_texture, image_sampler, input.uv) * input.tint;
}

@fragment
fn fs_beatoraja_bilinear(input: VertexOutput) -> @location(0) vec4<f32> {
    // Match beatoraja's bilinear.frag using nearest-filtered taps.
    let alpha = textureSampleLevel(image_texture, image_sampler, input.uv, 0.0).a;
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    let size = vec2<f32>(textureDimensions(image_texture));
    let half_texel = vec2<f32>(0.5) / size;
    let p00 = textureSampleLevel(image_texture, image_sampler, input.uv - half_texel, 0.0);
    let p10 = textureSampleLevel(image_texture, image_sampler,
        input.uv + vec2<f32>(half_texel.x, -half_texel.y), 0.0);
    let p01 = textureSampleLevel(image_texture, image_sampler,
        input.uv + vec2<f32>(-half_texel.x, half_texel.y), 0.0);
    let p11 = textureSampleLevel(image_texture, image_sampler, input.uv + half_texel, 0.0);
    let weight = fract(input.uv * size + vec2<f32>(0.5));
    let top = mix(p00.rgb * p00.a, p10.rgb * p10.a, weight.x);
    let bottom = mix(p01.rgb * p01.a, p11.rgb * p11.a, weight.x);
    return vec4<f32>(mix(top, bottom, weight.y) / alpha, alpha) * input.tint;
}

@fragment
fn fs_invert(input: VertexOutput) -> @location(0) vec4<f32> {
    let pixel = textureSample(image_texture, image_sampler, input.uv);
    return vec4<f32>(vec3<f32>(1.0) - pixel.rgb, pixel.a) * input.tint;
}

// CanvasComposite and alpha-aware multiply use premultiplied color.
@fragment
fn fs_composite(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(image_texture, image_sampler, input.uv) * input.tint;
    return vec4<f32>(color.rgb * color.a, color.a);
}
"#;

// beatoraja の layer.frag 相当: BGA Layer / Layer2 用に黒ピクセルを透過する。
pub(super) const IMAGE_SHADER_LAYER: &str = r#"
@group(0) @binding(0)
var image_texture: texture_2d<f32>;
@group(0) @binding(1)
var image_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) rotation: vec4<f32>,
    @location(4) post_scale: vec2<f32>,
) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let local = corners[vertex_index];
    let pivot = rotation.yz;
    let relative = (local - pivot) * rect.zw;
    let aspect = max(rotation.w, 0.0001);
    let relative_aspect = vec2<f32>(relative.x * aspect, relative.y);
    let c = cos(rotation.x);
    let s = sin(rotation.x);
    let rotated_aspect = vec2<f32>(
        relative_aspect.x * c - relative_aspect.y * s,
        relative_aspect.x * s + relative_aspect.y * c,
    );
    let rotated = vec2<f32>(rotated_aspect.x / aspect, rotated_aspect.y);
    let pos01 = rect.xy + pivot * rect.zw + rotated * post_scale;

    var out: VertexOutput;
    out.position = vec4<f32>(pos01.x * 2.0 - 1.0, 1.0 - pos01.y * 2.0, 0.0, 1.0);
    out.uv = uv_rect.xy + local * uv_rect.zw;
    out.tint = tint;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(image_texture, image_sampler, input.uv);
    if (sampled.r == 0.0 && sampled.g == 0.0 && sampled.b == 0.0) {
        return input.tint * vec4<f32>(sampled.rgb, 0.0);
    }
    return input.tint * sampled;
}
"#;

pub(super) const TEXT_SHADER: &str = r#"
@group(0) @binding(0)
var text_atlas: texture_2d<f32>;
@group(0) @binding(1)
var text_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) color_end: vec4<f32>,
    @location(3) gradient_t: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) color_end: vec4<f32>,
    @location(4) gradient_and_rotation: vec4<f32>,
) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let local = corners[vertex_index];
    let pos01 = rect.xy + local * rect.zw;
    let glyph_uv = select(local, vec2<f32>(local.y, 1.0 - local.x), gradient_and_rotation.w > 0.0);

    var out: VertexOutput;
    out.position = vec4<f32>(pos01.x * 2.0 - 1.0, 1.0 - pos01.y * 2.0, 0.0, 1.0);
    out.uv = uv_rect.xy + glyph_uv * uv_rect.zw;
    out.color = color;
    out.color_end = color_end;
    // quad 内で線形なので頂点で求めて補間し、範囲外への切り詰めは画素ごとに行う。
    out.gradient_t = gradient_and_rotation.x
        + glyph_uv.x * gradient_and_rotation.y + glyph_uv.y * gradient_and_rotation.z;
    return out;
}

fn glyph_color(input: VertexOutput, invert: bool) -> vec4<f32> {
    let glyph = textureSample(text_atlas, text_sampler, input.uv);
    // RGBA atlas: bitmap font は色付きグリフを保持。TTF は (1,1,1,coverage)。
    // tint と乗算してアルファブレンド用の最終色を出す。グラデーションの無い文字は
    // color_end が color と同じで t が 0 なので、tint は color のまま。
    let tint = mix(input.color, input.color_end, clamp(input.gradient_t, 0.0, 1.0));
    return vec4<f32>(select(glyph.rgb, vec3<f32>(1.0) - glyph.rgb, invert), glyph.a) * tint;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return glyph_color(input, false);
}

@fragment
fn fs_masked(input: VertexOutput) -> @location(0) vec4<f32> {
    // These RGB blend factors ignore alpha. Exclude the empty atlas area.
    let color = glyph_color(input, false);
    if color.a == 0.0 { discard; }
    return color;
}

@fragment
fn fs_invert(input: VertexOutput) -> @location(0) vec4<f32> {
    return glyph_color(input, true);
}

@fragment
fn fs_multiply_alpha(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = glyph_color(input, false);
    return vec4<f32>(color.rgb * color.a, color.a);
}
"#;

/// Skin Scene triangle list: `[x, y, 0, w]` + uv + color mul/add + hsl.
pub(super) const MESH_VERTEX_FLOATS: usize = 17;
pub(super) const MESH_VERTEX_BYTES: usize = MESH_VERTEX_FLOATS * std::mem::size_of::<f32>();
/// 合成 7 種 × 乗算済みアルファの有無。`mesh_pipeline_index` の取りうる数。
pub(super) const MESH_PIPELINE_COUNT: usize = 14;

const MESH_MODES: [MeshBlendMode; 7] = [
    MeshBlendMode::Normal,
    MeshBlendMode::Add,
    MeshBlendMode::Subtract,
    MeshBlendMode::Multiply,
    MeshBlendMode::Screen,
    MeshBlendMode::Erase,
    MeshBlendMode::Invert,
];

pub(super) const MESH_SHADER: &str = r#"
@group(0) @binding(0)
var image_texture: texture_2d<f32>;
@group(0) @binding(1)
var image_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) mul: vec4<f32>,
    @location(2) add: vec4<f32>,
    @location(3) hsl: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) position: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) mul: vec4<f32>,
    @location(3) add: vec4<f32>,
    @location(4) hsl: vec3<f32>,
) -> VertexOutput {
    // x / y are already divided by w. Multiplying them back keeps clip-space W so the
    // rasterizer interpolates the UV perspective-correctly.
    let ndc = vec2<f32>(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0);
    var out: VertexOutput;
    out.position = vec4<f32>(ndc * position.w, 0.0, position.w);
    out.uv = uv;
    out.mul = mul;
    out.add = add;
    out.hsl = hsl;
    return out;
}

fn rgb_to_hsl(color: vec3<f32>) -> vec3<f32> {
    let maximum = max(max(color.r, color.g), color.b);
    let minimum = min(min(color.r, color.g), color.b);
    let lightness = (maximum + minimum) * 0.5;
    let delta = maximum - minimum;
    if delta < 0.000001 {
        return vec3<f32>(0.0, 0.0, lightness);
    }
    let saturation = delta / (1.0 - abs(2.0 * lightness - 1.0));
    var hue: f32;
    if maximum == color.r {
        let sector = (color.g - color.b) / delta;
        hue = sector - 6.0 * floor(sector / 6.0);
    } else if maximum == color.g {
        hue = (color.b - color.r) / delta + 2.0;
    } else {
        hue = (color.r - color.g) / delta + 4.0;
    }
    return vec3<f32>(fract(hue / 6.0), clamp(saturation, 0.0, 1.0), lightness);
}

fn hue_to_rgb(p: f32, q: f32, hue: f32) -> f32 {
    let t = fract(hue);
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    return p;
}

fn hsl_to_rgb(hsl: vec3<f32>) -> vec3<f32> {
    if hsl.y < 0.000001 {
        return vec3<f32>(hsl.z);
    }
    var q: f32;
    if hsl.z < 0.5 {
        q = hsl.z * (1.0 + hsl.y);
    } else {
        q = hsl.z + hsl.y - hsl.z * hsl.y;
    }
    let p = 2.0 * hsl.z - q;
    return vec3<f32>(
        hue_to_rgb(p, q, hsl.x + 1.0 / 3.0),
        hue_to_rgb(p, q, hsl.x),
        hue_to_rgb(p, q, hsl.x - 1.0 / 3.0),
    );
}

// texture -> (un-premultiply) -> HSL shift -> clamp(rgba * mul + add)
fn shade(input: VertexOutput, unpremultiply: bool) -> vec4<f32> {
    let texel = textureSample(image_texture, image_sampler, input.uv);
    var rgb = texel.rgb;
    if unpremultiply && texel.a > 0.000001 {
        rgb = texel.rgb / texel.a;
    }
    if any(input.hsl != vec3<f32>(0.0)) {
        var hsl = rgb_to_hsl(rgb);
        hsl = vec3<f32>(
            fract(hsl.x + input.hsl.x),
            clamp(hsl.y + input.hsl.y, 0.0, 1.0),
            clamp(hsl.z + input.hsl.z, 0.0, 1.0),
        );
        rgb = hsl_to_rgb(hsl);
    }
    return clamp(vec4<f32>(rgb, texel.a) * input.mul + input.add, vec4<f32>(0.0), vec4<f32>(1.0));
}

// Straight alpha in, straight alpha out.
@fragment
fn fs_straight(input: VertexOutput) -> @location(0) vec4<f32> {
    return shade(input, false);
}

// Straight alpha in, premultiplied out (multiply / screen).
@fragment
fn fs_out_premultiplied(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shade(input, false);
    return vec4<f32>(color.rgb * color.a, color.a);
}

// A premultiplied-alpha texture is un-premultiplied first and written back premultiplied.
@fragment
fn fs_premultiplied(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shade(input, true);
    return vec4<f32>(color.rgb * color.a, color.a);
}

// invert: the blend factors read the source color, which is the alpha.
@fragment
fn fs_invert(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shade(input, false);
    return vec4<f32>(vec3<f32>(color.a), color.a);
}

@fragment
fn fs_invert_premultiplied(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = shade(input, true);
    return vec4<f32>(vec3<f32>(color.a), color.a);
}
"#;

pub(super) fn mesh_pipeline_index(blend: MeshBlend) -> usize {
    let mode = MESH_MODES.iter().position(|mode| *mode == blend.mode).unwrap_or(0);
    mode * 2 + usize::from(blend.premultiplied)
}

fn mesh_fragment_entry(blend: MeshBlend) -> &'static str {
    match (blend.mode, blend.premultiplied) {
        (MeshBlendMode::Invert, false) => "fs_invert",
        (MeshBlendMode::Invert, true) => "fs_invert_premultiplied",
        (MeshBlendMode::Multiply | MeshBlendMode::Screen, false) => "fs_out_premultiplied",
        (_, true) => "fs_premultiplied",
        (_, false) => "fs_straight",
    }
}

/// Arena oraja `ProjectiveBatch.applyBlend`. The source factor is `SRC_ALPHA`, or `ONE` when the
/// output is premultiplied (a premultiplied texture, multiply, or screen).
fn mesh_blend_state(blend: MeshBlend) -> wgpu::BlendState {
    use wgpu::BlendFactor::{Dst, One, OneMinusDst, OneMinusSrc, OneMinusSrcAlpha, SrcAlpha, Zero};
    use wgpu::BlendOperation::{Add, ReverseSubtract};
    let output_premultiplied = blend.premultiplied
        || matches!(blend.mode, MeshBlendMode::Multiply | MeshBlendMode::Screen);
    let source = if output_premultiplied { One } else { SrcAlpha };
    let component = |src_factor, dst_factor, operation| wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    let (color, alpha) = match blend.mode {
        MeshBlendMode::Normal => {
            (component(source, OneMinusSrcAlpha, Add), component(One, OneMinusSrcAlpha, Add))
        }
        MeshBlendMode::Add => (component(source, One, Add), component(One, One, Add)),
        MeshBlendMode::Subtract => {
            (component(source, One, ReverseSubtract), component(One, OneMinusSrcAlpha, Add))
        }
        MeshBlendMode::Multiply => {
            (component(Dst, OneMinusSrcAlpha, Add), component(One, OneMinusSrcAlpha, Add))
        }
        MeshBlendMode::Screen => {
            (component(One, OneMinusSrc, Add), component(One, OneMinusSrcAlpha, Add))
        }
        MeshBlendMode::Erase => {
            (component(Zero, OneMinusSrcAlpha, Add), component(Zero, OneMinusSrcAlpha, Add))
        }
        MeshBlendMode::Invert => {
            (component(OneMinusDst, OneMinusSrc, Add), component(One, OneMinusSrcAlpha, Add))
        }
    };
    wgpu::BlendState { color, alpha }
}

pub(super) fn create_mesh_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::PipelineLayout,
) -> Vec<wgpu::RenderPipeline> {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bmz-render scene mesh shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(MESH_SHADER)),
    });
    let attribute = |offset: u64, shader_location: u32, format| wgpu::VertexAttribute {
        offset,
        shader_location,
        format,
    };
    let attributes = [
        attribute(0, 0, wgpu::VertexFormat::Float32x4),
        attribute(16, 1, wgpu::VertexFormat::Float32x2),
        attribute(24, 2, wgpu::VertexFormat::Float32x4),
        attribute(40, 3, wgpu::VertexFormat::Float32x4),
        attribute(56, 4, wgpu::VertexFormat::Float32x3),
    ];
    let mut pipelines = Vec::with_capacity(MESH_PIPELINE_COUNT);
    for mode in MESH_MODES {
        for premultiplied in [false, true] {
            let blend = MeshBlend { mode, premultiplied };
            debug_assert_eq!(mesh_pipeline_index(blend), pipelines.len());
            pipelines.push(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bmz-render scene mesh pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: MESH_VERTEX_BYTES as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(mesh_fragment_entry(blend)),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(mesh_blend_state(blend)),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            }));
        }
    }
    pipelines
}
