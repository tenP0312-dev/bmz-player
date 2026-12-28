//! スキンの見本を、画面とは別の小さいテクスチャへ描く。
use super::*;

/// 見本の描画先。
pub(in crate::renderer) struct PreviewTarget {
    pub(in crate::renderer) size: SurfaceSize,
    pub(in crate::renderer) egui_id: egui::TextureId,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// alpha だけを 1 にするパイプライン。
    opaque: wgpu::RenderPipeline,
}

/// 色はそのままで alpha だけを 1 にする。egui は描画先を premultiplied alpha として
/// 重ねるため、ブレンドで下がった alpha を残すと設定画面が透けて見える。
const OPAQUE_ALPHA_SHADER: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}
"#;

fn retain_commands(commands: &mut Vec<DrawCommand>, available: &dyn Fn(TextureId) -> bool) {
    commands.retain(|command| match command {
        DrawCommand::Image { texture, .. }
        | DrawCommand::RotatedImage { texture, .. }
        | DrawCommand::Mesh { texture, .. } => available(*texture),
        // Ambient の中間テクスチャは本画面と共有しているので、見本では描かない。
        DrawCommand::Ambient { .. } => false,
        _ => true,
    });
}

impl WgpuRenderer {
    /// 見本の描画から、見本のもの以外のテクスチャ（本物の画面の画像や、読み込んで
    /// いない画像）を使う命令を取り除く。`TextureId(0)` は白の代替テクスチャ。
    /// `deferred` は、この後で GPU へ送る見本の画像か。
    pub(in crate::renderer) fn retain_preview_commands(
        &self,
        commands: &mut Vec<DrawCommand>,
        deferred: &dyn Fn(TextureId) -> bool,
    ) {
        retain_commands(commands, &|id| {
            id == TextureId(0)
                || (crate::renderer::is_skin_preview_texture(id)
                    && (self.image_textures.contains_key(&id) || deferred(id)))
        });
    }

    pub(in crate::renderer) fn create_preview_target(
        &mut self,
        size: SurfaceSize,
    ) -> Result<PreviewTarget> {
        let scopes = RendererErrorScopes::push(&self.device);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bmz-render skin preview"),
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bmz-render skin preview alpha shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(OPAQUE_ALPHA_SHADER)),
        });
        let opaque = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bmz-render skin preview alpha pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALPHA,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        if let Some(error) = scopes.pop() {
            anyhow::bail!("cannot create the skin preview target: {error}");
        }
        let egui_id = self.egui.register_texture(&self.device, &view);
        Ok(PreviewTarget { size, egui_id, texture, view, opaque })
    }

    pub(in crate::renderer) fn free_preview_target(&mut self, target: PreviewTarget) {
        self.egui.free_texture(target.egui_id);
    }

    /// 本画面と共有するバッファへ書いて、すぐに submit する。`write_buffer` は次の
    /// submit で反映されるので、本画面の描画はこの後に書く内容を使う。
    pub(in crate::renderer) fn render_preview_plan(
        &mut self,
        plan: &DrawPlan,
        canvas_policy: CanvasRenderPolicy,
        font_sets: &SkinFontSets,
        target: &PreviewTarget,
    ) {
        let canvas_viewport = CanvasViewport::from_policy(target.size, canvas_policy);
        let mut text_frame = self.build_text_frame(
            [(&plan.commands, canvas_viewport.content_size()), (&[], target.size)],
            font_sets,
        );
        if !canvas_viewport.is_identity() {
            canvas_viewport.transform_text_instances(&mut text_frame.instances);
            canvas_viewport.transform_text_caret_rects(&mut text_frame.command_caret_rects);
        }
        let mut geometry = std::mem::take(&mut self.geometry_scratch);
        encode_plan_geometry_into(
            &plan.commands,
            &text_frame,
            target.size,
            canvas_viewport,
            &mut |_, _| None,
            &mut geometry,
        );
        self.ensure_rect_buffer(geometry.rects.len());
        if let Some(buffer) = &self.rect_buffer
            && !geometry.rects.is_empty()
        {
            self.queue.write_buffer(buffer, 0, &geometry.rects);
        }
        self.ensure_image_buffer(geometry.images.len());
        if let Some(buffer) = &self.image_buffer
            && !geometry.images.is_empty()
        {
            self.queue.write_buffer(buffer, 0, &geometry.images);
        }
        self.ensure_mesh_buffer(geometry.meshes.len());
        if let Some(buffer) = &self.mesh_buffer
            && !geometry.meshes.is_empty()
        {
            self.queue.write_buffer(buffer, 0, &geometry.meshes);
        }
        self.upload_text_instances(&text_frame);
        self.upload_text_atlas(&text_frame);
        let mut image_bind_groups = std::mem::take(&mut self.image_bind_group_scratch);
        image_bind_groups.clear();
        let mut mesh_bind_groups = std::mem::take(&mut self.mesh_bind_group_scratch);
        mesh_bind_groups.clear();
        for step in &geometry.steps {
            match step {
                DrawStep::Image { texture, sampling, .. } => image_bind_groups
                    .push(self.image_bind_group(*texture, *sampling == ImageSampling::Linear)),
                DrawStep::Mesh { texture, sampling, wrap, .. } => {
                    mesh_bind_groups.push(self.wrapped_image_bind_group(
                        *texture,
                        *sampling == ImageSampling::Linear,
                        *wrap,
                    ))
                }
                _ => {}
            }
        }
        let text_bind_group = self.text_bind_group();
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("bmz-render skin preview encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bmz-render skin preview pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(plan.clear.to_wgpu()),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            draw_plan_geometry(
                &mut pass,
                &geometry.steps,
                self.plan_draw_resources(
                    &image_bind_groups,
                    &mesh_bind_groups,
                    text_bind_group.as_ref(),
                ),
            );
            pass.set_scissor_rect(0, 0, target.size.width, target.size.height);
            pass.set_pipeline(&target.opaque);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.image_bind_group_scratch = image_bind_groups;
        self.mesh_bind_group_scratch = mesh_bind_groups;
        self.geometry_scratch = geometry;
    }

    pub(in crate::renderer) fn read_preview_target(
        &self,
        target: &PreviewTarget,
    ) -> Result<Vec<u8>> {
        let capture = ScreenshotCapture::new(
            &self.device,
            target.size.width,
            target.size.height,
            target.texture.format(),
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        capture.copy_from_texture(&mut encoder, &target.texture);
        let submission = self.queue.submit([encoder.finish()]);
        let ready = capture.start_readback();
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })?;
        ready.recv().context("skin preview readback disconnected")??;
        Ok(capture.mapped_rgba())
    }
}
