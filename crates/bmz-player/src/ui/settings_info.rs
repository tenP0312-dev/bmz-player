//! BMZ メニューの説明欄（Issue #132 段階3）。
//!
//! 設定の行は、操作部品の `Response` に [`SettingInfoExt::info`] を呼んで、項目名と説明キーを登録する。
//! マウスを重ねている、またはフォーカスしている項目の説明を、メニューの右側（狭いときは下側）の欄に出す。
//! 説明キーは `settings_registry` / `app_settings_registry` の `description_key` と同じものを使う。

use super::*;

/// 説明欄を右側に出すときの幅。
const INFO_PANE_WIDTH: f32 = 240.0;
/// 説明欄を右側に出すために、本文の列に必要な幅。足りないときは下側に出す。
const INFO_PANE_MIN_CONTENT_WIDTH: f32 = 640.0;
/// 下側に出すときの説明欄の高さ。
const INFO_PANE_BOTTOM_HEIGHT: f32 = 84.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SettingInfo {
    pub(super) page: SettingsPage,
    pub(super) label: String,
    pub(super) description_key: &'static str,
}

fn current_id() -> egui::Id {
    egui::Id::new("settings_info_current")
}

fn shown_id() -> egui::Id {
    egui::Id::new("settings_info_shown")
}

#[cfg(test)]
fn registered_id() -> egui::Id {
    egui::Id::new("settings_info_registered")
}

/// テスト用。説明キーを、登録したときの見出しと一緒に記録する。
/// テストで、このコンテキストに登録された説明キーを取り出す。
#[cfg(test)]
pub(super) fn registered_keys(ctx: &egui::Context) -> Vec<&'static str> {
    ctx.data(|data| data.get_temp::<Vec<&'static str>>(registered_id())).unwrap_or_default()
}

#[cfg(test)]
fn registered_headings_id() -> egui::Id {
    egui::Id::new("settings_info_registered_headings")
}

fn wide_id() -> egui::Id {
    egui::Id::new("settings_info_wide")
}

/// 説明欄を右側に出している間は ⓘ ボタンを出さない。
pub(super) fn info_pane_is_wide(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(wide_id())).unwrap_or(false)
}

pub(super) trait SettingInfoExt {
    /// 操作部品がホバー／フォーカスされているとき、項目名と説明を説明欄へ渡す。
    fn info(self, label: impl AsRef<str>, description_key: &'static str) -> Self;
    /// [`SettingInfoExt::info`] の、registry の項目から説明キーを引く版。
    fn info_entry(self, label: impl AsRef<str>, id: SettingsEntryId) -> Self
    where
        Self: Sized,
    {
        self.info(label, id.description_key())
    }
}

impl SettingInfoExt for egui::Response {
    fn info(self, label: impl AsRef<str>, description_key: &'static str) -> Self {
        #[cfg(test)]
        {
            let heading = super::settings_navigation::current_heading(&self.ctx);
            self.ctx.data_mut(|data| {
                data.get_temp_mut_or_default::<Vec<&'static str>>(registered_id())
                    .push(description_key);
                data.get_temp_mut_or_default::<Vec<(
                    Option<crate::config::settings_catalog::SettingsHeading>,
                    &'static str,
                )>>(registered_headings_id())
                .push((heading, description_key));
            });
        }
        if self.hovered() || self.contains_pointer() || self.has_focus() {
            let page = SettingsNavigation::load(&self.ctx).page;
            let info = SettingInfo { page, label: label.as_ref().to_owned(), description_key };
            self.ctx.data_mut(|data| data.insert_temp(current_id(), info));
        }
        self
    }
}

/// セクション全体の説明。ポインターがセクション内にあり、項目ごとの説明がこのフレームで
/// 登録されていないときだけ、説明欄に出す。
pub(super) fn register_section_info(
    ui: &egui::Ui,
    rect: egui::Rect,
    label: &str,
    description_key: &'static str,
) {
    let ctx = ui.ctx();
    let rect = rect.intersect(ui.clip_rect());
    if !ui.rect_contains_pointer(rect)
        || ctx.data(|data| data.get_temp::<SettingInfo>(current_id())).is_some()
    {
        return;
    }
    let page = SettingsNavigation::load(ctx).page;
    let info = SettingInfo { page, label: label.to_owned(), description_key };
    ctx.data_mut(|data| data.insert_temp(current_id(), info));
}

/// フレームの先頭で、前のフレームに登録された項目を表示中の項目にする。
/// 項目から外れても、ページを移るまでは最後の説明を残す。
pub(super) fn settings_info_begin(ctx: &egui::Context, wide: bool) {
    ctx.data_mut(|data| data.insert_temp(wide_id(), wide));
    let current = ctx.data_mut(|data| data.remove_temp::<SettingInfo>(current_id()));
    if let Some(current) = current {
        let changed =
            ctx.data(|data| data.get_temp::<SettingInfo>(shown_id())).as_ref() != Some(&current);
        if changed {
            ctx.data_mut(|data| data.insert_temp(shown_id(), current));
            ctx.request_repaint();
        }
    }
}

pub(super) fn shown_info(ctx: &egui::Context, page: SettingsPage) -> Option<SettingInfo> {
    ctx.data(|data| data.get_temp::<SettingInfo>(shown_id())).filter(|info| info.page == page)
}

impl SettingsPage {
    /// 項目ごとの説明を説明欄に出すページ。
    ///
    /// 説明欄は、そのページの全項目を `info` で登録してから有効にする（右側に出す間は ⓘ を消すため）。
    /// 設定のタブ（プレイ / 映像 / 音声 / 入力 / 曲・難易度表 / 選曲 / IR / 連携 / システム）はすべて対応している。
    pub(super) fn has_info_pane(self) -> bool {
        self.tab().is_some()
    }
}

/// 説明欄を右側に出せる幅か。
pub(super) fn info_pane_fits_right(content_width: f32) -> bool {
    content_width >= INFO_PANE_MIN_CONTENT_WIDTH
}

/// 項目名と説明を描く。登録された項目が無いときは案内を出す。
pub(super) fn build_info_pane(ui: &mut egui::Ui, text: Localizer, page: SettingsPage) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical()
            .id_salt("settings_info_pane")
            .auto_shrink([false, false])
            .show(ui, |ui| match shown_info(ui.ctx(), page) {
                Some(info) => {
                    ui.strong(&info.label);
                    ui.add(egui::Label::new(text.text(info.description_key)).wrap());
                }
                None => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr!(text, "settings-info-placeholder")).weak(),
                        )
                        .wrap(),
                    );
                }
            });
    });
}

pub(super) const fn info_pane_width() -> f32 {
    INFO_PANE_WIDTH
}

pub(super) const fn info_pane_bottom_height() -> f32 {
    INFO_PANE_BOTTOM_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "settings-entry-description-gauge";
    const KEY_B: &str = "settings-entry-description-random";

    fn run_menu(
        ctx: &egui::Context,
        text: Localizer,
        screen: egui::Vec2,
        time: f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut open = true;
        let mut a = false;
        let mut b = false;
        ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
                ..Default::default()
            },
            |_| {
                build_menu_window(ctx, &mut open, "Test", text, false, |ui, _| {
                    ui.checkbox(&mut a, "Alpha item").info("Alpha item", KEY_A);
                    ui.checkbox(&mut b, "Beta item").info("Beta item", KEY_B);
                });
            },
        )
    }

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(label) => Some(label.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn center_of(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{label} was not drawn"))
    }

    #[test]
    fn the_description_pane_follows_the_hovered_item() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let screen = egui::vec2(1400.0, 900.0);
        SettingsNavigation::select(&ctx, SettingsPage::Play);
        // 初回のフレームはウィンドウの大きさを決めるだけなので、数フレーム回す。
        let _ = run_menu(&ctx, text, screen, -0.2, Vec::new());
        let _ = run_menu(&ctx, text, screen, -0.1, Vec::new());
        let first = run_menu(&ctx, text, screen, 0.0, Vec::new());
        assert!(texts(&first).contains(&tr!(text, "settings-info-placeholder")));
        assert!(!texts(&first).contains(&text.text(KEY_A)));

        let alpha = center_of(&first, "Alpha item");
        let _ = run_menu(&ctx, text, screen, 0.1, vec![egui::Event::PointerMoved(alpha)]);
        let hovered = run_menu(&ctx, text, screen, 0.2, Vec::new());
        let shown = texts(&hovered);
        assert!(shown.contains(&text.text(KEY_A)), "{shown:?}");
        assert!(!shown.contains(&text.text(KEY_B)));
        assert!(!shown.contains(&tr!(text, "settings-info-placeholder")));

        let beta = center_of(&hovered, "Beta item");
        let _ = run_menu(&ctx, text, screen, 0.3, vec![egui::Event::PointerMoved(beta)]);
        let moved = texts(&run_menu(&ctx, text, screen, 0.4, Vec::new()));
        assert!(moved.contains(&text.text(KEY_B)), "{moved:?}");
        assert!(!moved.contains(&text.text(KEY_A)));

        // 説明欄が無いページでは出さず、戻っても前のページの説明は残さない。
        SettingsNavigation::select(&ctx, SettingsPage::Licenses);
        let other = texts(&run_menu(&ctx, text, screen, 0.5, Vec::new()));
        assert!(!other.contains(&text.text(KEY_B)));
        assert!(!other.contains(&tr!(text, "settings-info-placeholder")));
    }

    #[test]
    fn the_pane_is_on_the_right_when_wide_and_replaces_the_help_button() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        SettingsNavigation::select(&ctx, SettingsPage::Play);
        let _ = run_menu(&ctx, text, egui::vec2(1400.0, 900.0), 0.0, Vec::new());
        assert!(info_pane_is_wide(&ctx));
        let _ = run_menu(&ctx, text, egui::vec2(1400.0, 900.0), 0.1, Vec::new());
        // 右側の説明欄があるあいだは ⓘ を描かない。
        let frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            setting_help(ui, text, "Item", KEY_A);
        });
        assert!(!texts(&frame).iter().any(|text| matches!(text.as_str(), "ⓘ" | "[i]")));

        // 狭いときは下側に出し、ⓘ も残す。
        let narrow = egui::vec2(700.0, 900.0);
        let _ = run_menu(&ctx, text, narrow, 0.2, Vec::new());
        assert!(!info_pane_is_wide(&ctx));
        let frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            setting_help(ui, text, "Item", KEY_A);
        });
        assert!(texts(&frame).iter().any(|text| matches!(text.as_str(), "ⓘ" | "[i]")));
        let output = run_menu(&ctx, text, narrow, 0.3, Vec::new());
        assert!(texts(&output).contains(&tr!(text, "settings-info-placeholder")));
    }

    #[test]
    fn a_section_description_is_shown_unless_an_item_has_its_own() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let screen = egui::vec2(1400.0, 900.0);
        SettingsNavigation::select(&ctx, SettingsPage::Select);
        let frame = |time: f64, events: Vec<egui::Event>| {
            let mut open = true;
            ctx.run_ui(
                egui::RawInput {
                    events,
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
                    ..Default::default()
                },
                |_| {
                    build_menu_window(&ctx, &mut open, "Test", text, false, |ui, _| {
                        SettingsSection::new(SettingsPage::Select, "Section")
                            .info("Section", KEY_A)
                            .show(ui, |ui| {
                                ui.label("Plain row");
                                ui.checkbox(&mut false, "Own row").info("Own row", KEY_B);
                            });
                    });
                },
            )
        };
        for time in [-0.2, -0.1] {
            let _ = frame(time, Vec::new());
        }
        let first = frame(0.0, Vec::new());
        let plain = center_of(&first, "Plain row");
        let _ = frame(0.1, vec![egui::Event::PointerMoved(plain)]);
        let section = texts(&frame(0.2, Vec::new()));
        assert!(section.contains(&text.text(KEY_A)), "{section:?}");

        let own = center_of(&first, "Own row");
        let _ = frame(0.3, vec![egui::Event::PointerMoved(own)]);
        let item = texts(&frame(0.4, Vec::new()));
        assert!(item.contains(&text.text(KEY_B)), "{item:?}");
        assert!(!item.contains(&text.text(KEY_A)));
    }

    #[test]
    fn only_setting_pages_have_a_description_pane() {
        for page in SettingsPage::ENTRIES {
            if page.is_tool() {
                assert!(!page.has_info_pane(), "{page:?}");
            }
        }
        assert!(SettingsPage::Play.has_info_pane());
        assert!(SettingsPage::Audio.has_info_pane());
        assert!(SettingsPage::Select.has_info_pane());
        assert!(SettingsPage::General.has_info_pane());
        assert!(!SettingsPage::KeyConfig.has_info_pane());
        assert!(!SettingsPage::Skin.has_info_pane());
        assert!(!SettingsPage::Licenses.has_info_pane());
    }

    /// タブを選んでプロファイルの設定を描き、そのタブで登録された説明キーを返す。
    /// HS 方式などで出し分ける行も拾うため、HS の設定ごとに描く。
    fn registered_in_tab(
        tab: crate::config::settings_catalog::SettingsTab,
    ) -> Vec<(Option<crate::config::settings_catalog::SettingsHeading>, &'static str)> {
        use crate::config::profile_config::{HispeedConfigPreset, KeyModeConversionConfig};

        let text = Localizer::new(AppLocale::En);
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let mut registered = Vec::new();
        for preset in HispeedConfigPreset::ORDER {
            let ctx = egui::Context::default();
            SettingsNavigation::select(&ctx, SettingsPage::tab_page(tab));
            let mut profile = ProfileConfig::new_default("test", "Test", 1);
            profile.lane.set_hispeed_config(preset);
            profile.lane.hispeed_change_type = HispeedChangeTypeConfig::Ratio;
            profile.play.key_mode_conversion = KeyModeConversionConfig::SevenToNine;
            profile.play.assist.expand_judge = true;
            profile.play.assist.scroll_mode = AssistScrollMode::Add;
            profile.play.assist.long_note_mode = AssistLongNoteMode::AddLn;
            profile.judge.fast_slow_display_scope = FastSlowDisplayScope::ThresholdMs;
            let mut app_config = AppConfig::default();
            let mut show_fps = false;
            let mut ir_login = IrLoginUiState::default();
            let mut ir_device_key = IrDeviceKeyUiState::default();
            let mut ir_manual = IrManualUi::new(Default::default());
            let mut profile_manager = ProfileManagerUiState::default();
            let mut key_config = EguiKeyConfigUiState::default();
            // 同じタブの複数セクションで、ウィジェット ID の重複・変化の診断（赤い枠）が出ない。
            for _ in 0..2 {
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    build_profile_settings_panel(
                        ui,
                        ProfileSettingsPanelContext {
                            app_paths: &data.paths,
                            profile: &mut profile,
                            app_config: &mut app_config,
                            show_fps: &mut show_fps,
                            ir_login: &mut ir_login,
                            ir_device_key: &mut ir_device_key,
                            ir_manual: &mut ir_manual,
                            profile_manager: &mut profile_manager,
                            key_config: &mut key_config,
                            profile_root: std::path::Path::new("."),
                            unrestricted: true,
                            text,
                        },
                    );
                    build_profile_bga_section(ui, &mut profile, true, text);
                    build_profile_settings_panel_late(
                        ui,
                        ProfileSettingsPanelContext {
                            app_paths: &data.paths,
                            profile: &mut profile,
                            app_config: &mut app_config,
                            show_fps: &mut show_fps,
                            ir_login: &mut ir_login,
                            ir_device_key: &mut ir_device_key,
                            ir_manual: &mut ir_manual,
                            profile_manager: &mut profile_manager,
                            key_config: &mut key_config,
                            profile_root: std::path::Path::new("."),
                            unrestricted: true,
                            text,
                        },
                    );
                });
                let red_rects = output
                    .shapes
                    .iter()
                    .filter(|shape| {
                        matches!(&shape.shape, egui::Shape::Rect(rect)
                            if rect.fill == egui::Color32::TRANSPARENT
                                && rect.stroke.color == egui::Color32::RED
                                && rect.stroke.width == 2.0)
                    })
                    .count();
                assert_eq!(red_rects, 0, "diagnostic red rectangles in {tab:?}");
            }
            registered.extend(
                ctx.data(|data| {
                    data.get_temp::<Vec<(
                        Option<crate::config::settings_catalog::SettingsHeading>,
                        &'static str,
                    )>>(registered_headings_id())
                })
                .unwrap_or_default(),
            );
        }
        registered
    }

    /// BMZ メニューに出る全項目が説明を登録し、カタログで決めたタブ・見出しにだけ出る。
    #[test]
    fn every_menu_entry_registers_its_description_under_its_own_heading_only() {
        use crate::config::settings_catalog::{CATALOG, CatalogId, SettingsTab};

        let by_tab: Vec<_> =
            SettingsTab::ALL.into_iter().map(|tab| (tab, registered_in_tab(tab))).collect();
        // アプリ設定の行は `&Window` が要る画面で描くため、登録の呼び出しがソースにあるかで確かめる。
        let app_source = [
            include_str!("settings_panel/audio_video.rs"),
            include_str!("settings_panel/library.rs"),
            include_str!("settings_panel/integration.rs"),
        ]
        .concat();
        let mut missing = Vec::new();
        let mut misplaced = Vec::new();
        for entry in CATALOG.iter().filter(|entry| entry.menu) {
            match entry.id {
                CatalogId::Profile(_) => {
                    let key = entry.id.description_key();
                    for (tab, registered) in &by_tab {
                        let headings: std::collections::HashSet<_> = registered
                            .iter()
                            .filter(|(_, registered_key)| *registered_key == key)
                            .map(|(heading, _)| *heading)
                            .collect();
                        let own = *tab == entry.tab();
                        if own && !headings.contains(&Some(entry.heading)) {
                            missing.push((entry.id, entry.heading));
                        }
                        let others = headings.iter().any(|heading| {
                            if own { *heading != Some(entry.heading) } else { true }
                        });
                        if others {
                            misplaced.push((entry.id, *tab, headings));
                        }
                    }
                }
                CatalogId::App(id) => {
                    // 見出しも、その見出しのセクションがソースにあることで確かめる。
                    let section = format!(
                        "SettingsSection::for_heading(SettingsHeading::{:?}",
                        entry.heading
                    );
                    if !app_source
                        .contains(&format!("AppSettingsEntryId::{id:?}.description_key()"))
                        || !app_source.contains(&section)
                    {
                        missing.push((entry.id, entry.heading));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "entries without a description row in their heading: {missing:?}"
        );
        assert!(misplaced.is_empty(), "entries shown outside their own heading: {misplaced:?}");
    }
}
