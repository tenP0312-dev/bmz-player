//! 設定画面に出すスキンの見本（BMZ 独自）。
//!
//! 本物の各画面のスキン枠・タイマー・テクスチャとは別に、見本1枚ぶんの状態を持ち、
//! 画面ではなく egui が表示できる小さいテクスチャへ描く。見本が持つテクスチャは
//! [`SKIN_PREVIEW_TEXTURE_BASE`] からの専用の ID、フォントは
//! [`SKIN_PREVIEW_FONT_PREFIX`] で始まる専用の ID だけを使う。描画でも見本の ID 以外の
//! テクスチャは参照しないため、本物の画面の画像は見本に現れず、見本の解放で本物が
//! 消えることもない。
use super::*;

/// 見本専用のテクスチャ ID の範囲。本物のスキン・BGA・内部描画の ID と重ならない。
pub const SKIN_PREVIEW_TEXTURE_BASE: u32 = 0xD000_0000;
const SKIN_PREVIEW_TEXTURE_END: u32 = 0xD100_0000;
/// 見本専用のフォント ID の接頭辞。
pub const SKIN_PREVIEW_FONT_PREFIX: &str = "preview:";

pub fn is_skin_preview_texture(id: TextureId) -> bool {
    (SKIN_PREVIEW_TEXTURE_BASE..SKIN_PREVIEW_TEXTURE_END).contains(&id.0)
}

#[derive(Default)]
pub(super) struct SkinPreviewState {
    context: SkinContext,
    timers: DynamicTimerRuntime,
    /// このスキンのためにアップロードしたテクスチャ。
    textures: Vec<TextureId>,
    /// 圧縮したまま持ち、描くときだけ GPU へ送る画像（`deferredSources`）。本物の画面の
    /// 分とは別に管理するので、互いの画像を追い出さない。
    deferred_images: deferred::DeferredImages,
    deferred: deferred::DeferredState,
    target: Option<gpu::PreviewTarget>,
}

impl SkinPreviewState {
    pub(super) fn texture_ids(&self) -> Vec<crate::skin::SkinTextureId> {
        self.context.texture_ids()
    }
}

impl Renderer {
    /// 見本のスキンが使うテクスチャを登録し、見本専用の ID を返す。
    /// GPU が無い、または別の device で作ったテクスチャなら `None`。
    pub fn insert_skin_preview_texture(&mut self, prepared: PreparedTexture) -> Option<TextureId> {
        let id = TextureId(SKIN_PREVIEW_TEXTURE_BASE + self.skin_preview_next_texture);
        if !self.insert_prepared_texture(id, prepared) {
            return None;
        }
        self.register_skin_preview_texture(id);
        Some(id)
    }

    /// 見本のスキンの `deferredSources` の画像を圧縮したまま登録し、見本専用の ID を返す。
    pub fn insert_skin_preview_deferred_image(
        &mut self,
        image: Arc<crate::assets::deferred::DeferredImage>,
    ) -> TextureId {
        let id = TextureId(SKIN_PREVIEW_TEXTURE_BASE + self.skin_preview_next_texture);
        self.remove_image_texture(id);
        self.register_skin_preview_texture(id).deferred_images.insert(id, image);
        id
    }

    fn register_skin_preview_texture(&mut self, id: TextureId) -> &mut SkinPreviewState {
        self.skin_preview_next_texture = (self.skin_preview_next_texture + 1)
            % (SKIN_PREVIEW_TEXTURE_END - SKIN_PREVIEW_TEXTURE_BASE);
        let preview = self.skin_preview.get_or_insert_default();
        preview.textures.push(id);
        preview
    }

    /// 見本のスキンを入れる。動的タイマーは最初から始まる。
    ///
    /// 先に [`Self::clear_skin_preview_assets`] を呼び、テクスチャとフォントを
    /// 入れてから呼ぶ。
    pub fn set_skin_preview_context(&mut self, context: SkinContext) {
        let preview = self.skin_preview.get_or_insert_default();
        preview.timers.reset_for_document(context.document());
        preview.context = context;
        preview.deferred.forget_sequences();
    }

    /// 見本に入っているスキンがあるか。GPU を作り直すと `false` に戻る。
    pub fn has_skin_preview(&self) -> bool {
        self.skin_preview.as_ref().is_some_and(|preview| preview.context.document().is_some())
    }

    /// 見本に入っているスキンの定義。
    pub fn skin_preview_document(&self) -> Option<&crate::skin::SkinDocument> {
        self.skin_preview.as_ref()?.context.document()
    }

    /// 見本のスキンが宣言する画面の大きさ。
    pub fn skin_preview_document_size(&self) -> Option<[u32; 2]> {
        self.skin_preview.as_ref()?.context.document().map(|document| [document.w, document.h])
    }

    /// 見本のスキンで、`timer` の演出がかかる長さ。
    pub fn skin_preview_timer_animation_duration_ms(&self, timer: i32) -> i32 {
        self.skin_preview
            .as_ref()
            .map_or(0, |preview| preview.context.timer_animation_duration_ms(timer))
    }

    /// 見本の動的タイマーを最初からにする。
    pub fn restart_skin_preview_timers(&mut self) {
        if let Some(preview) = &mut self.skin_preview {
            preview.timers.reset_for_document(preview.context.document());
        }
    }

    /// 見本のスキン（Lua の状態を含む）・テクスチャ・フォントを解放する。
    /// 描画先は次のスキンに使い回すので残す。
    pub fn clear_skin_preview_assets(&mut self) {
        let Some(preview) = &mut self.skin_preview else {
            return;
        };
        preview.context = SkinContext::default();
        preview.timers.reset();
        preview.deferred_images.clear();
        preview.deferred = Default::default();
        for id in std::mem::take(&mut preview.textures) {
            self.remove_image_texture(id);
        }
        self.remove_skin_preview_fonts();
    }

    /// 見本のすべて（描画先と egui への登録を含む）を解放する。
    pub fn release_skin_preview(&mut self) {
        self.clear_skin_preview_assets();
        if let Some(target) = self.skin_preview.take().and_then(|preview| preview.target)
            && let Some(gpu) = &mut self.gpu
        {
            gpu.free_preview_target(target);
        }
    }

    fn remove_skin_preview_fonts(&mut self) {
        let is_preview = |id: &str| id.starts_with(SKIN_PREVIEW_FONT_PREFIX);
        let before = self.fonts.len() + self.bitmap_fonts.len() + self.font_fallbacks.len();
        self.fonts.retain(|id, _| !is_preview(id));
        self.bitmap_fonts.retain(|id, _| !is_preview(id));
        self.font_fallbacks.retain(|id, _| !is_preview(id));
        if before != self.fonts.len() + self.bitmap_fonts.len() + self.font_fallbacks.len() {
            self.rebuild_font_sets();
            if let Some(gpu) = &mut self.gpu {
                gpu.reset_text_atlas();
            }
        }
    }

    /// 見本を `size` の描画先へ描き、egui で表示するテクスチャ ID を返す。
    ///
    /// 本物の画面の描画（`prepare_scene` の結果）は変えない。スキンの Lua が出した
    /// 音・音量変更・イベントの要求はここで捨てる。
    pub fn render_skin_preview(
        &mut self,
        mut scene: AppSceneSnapshot,
        size: SurfaceSize,
    ) -> Result<Option<egui::TextureId>> {
        if !size.is_drawable() || !self.has_skin_preview() {
            return Ok(None);
        }
        let screen_size = self.render_target_size();
        match &mut scene {
            AppSceneSnapshot::Select(snapshot) => snapshot.screen_size = screen_size,
            AppSceneSnapshot::Decide(snapshot) | AppSceneSnapshot::Play(snapshot) => {
                snapshot.screen_size = screen_size
            }
            AppSceneSnapshot::Result(snapshot) => snapshot.screen_size = screen_size,
            AppSceneSnapshot::Front(snapshot) => snapshot.screen_size = screen_size,
        }
        let (Some(gpu), Some(preview)) = (&mut self.gpu, &mut self.skin_preview) else {
            return Ok(None);
        };
        if gpu.check_device_loss()? {
            return Ok(None);
        }
        let mut plan =
            DrawPlan::from_scene_with_skin(&scene, &preview.context, &mut preview.timers);
        drop(preview.context.take_lua_effects());
        gpu.retain_preview_commands(&mut plan.commands, &|id| {
            preview.deferred_images.contains_key(&id)
        });
        preview.deferred.prepare(
            &preview.deferred_images,
            &[&preview.context],
            gpu,
            &mut plan.commands,
        );
        let policy =
            preview.context.document().map(CanvasRenderPolicy::skin_document).unwrap_or_default();
        if preview.target.as_ref().is_none_or(|target| target.size != size) {
            if let Some(old) = preview.target.take() {
                gpu.free_preview_target(old);
            }
            preview.target = Some(gpu.create_preview_target(size)?);
        }
        let target = preview.target.as_ref().expect("preview target was created");
        gpu.render_preview_plan(&plan, policy, &self.font_sets, target);
        Ok(Some(target.egui_id))
    }

    /// 見本の描画先を読み出す（テストと確認用）。
    pub fn read_skin_preview_rgba(&self) -> Result<Option<(SurfaceSize, Vec<u8>)>> {
        let (Some(gpu), Some(target)) =
            (&self.gpu, self.skin_preview.as_ref().and_then(|preview| preview.target.as_ref()))
        else {
            return Ok(None);
        };
        Ok(Some((target.size, gpu.read_preview_target(target)?)))
    }

    /// 見本が GPU に持っているテクスチャのおよそのバイト数（画像と描画先）。
    pub fn skin_preview_gpu_bytes(&self) -> u64 {
        let (Some(gpu), Some(preview)) = (&self.gpu, &self.skin_preview) else {
            return 0;
        };
        let images: u64 = preview
            .textures
            .iter()
            .filter_map(|id| gpu.image_textures.get(id))
            .map(|texture| u64::from(texture.width) * u64::from(texture.height) * 4)
            .sum();
        let target = preview
            .target
            .as_ref()
            .map_or(0, |target| u64::from(target.size.width) * u64::from(target.size.height) * 4);
        images + target
    }
}

#[cfg(test)]
#[path = "skin_preview_tests.rs"]
mod tests;
