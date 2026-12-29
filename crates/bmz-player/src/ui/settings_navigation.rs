use super::*;
use crate::config::settings_catalog::{SettingsHeading, SettingsTab};

const MENU_WINDOW_ID: &str = "settings_workspace";

fn menu_collapse_id() -> egui::Id {
    egui::Id::new(MENU_WINDOW_ID).with("collapsing")
}

impl EguiLayer {
    #[cfg(all(test, windows))]
    pub(crate) fn open_import_tab_for_test(&mut self, replay: bool) {
        self.open_advanced_settings();
        let mut navigation = SettingsNavigation::load(&self.ctx);
        navigation.page = SettingsPage::Import;
        navigation.subpages[SettingsPage::Import as usize] = usize::from(replay);
        navigation.store(&self.ctx);
    }

    pub(crate) fn video_export_visible(&self) -> bool {
        self.visible
            && SettingsNavigation::load(&self.ctx).page == SettingsPage::VideoExport
            && egui::collapsing_header::CollapsingState::load(&self.ctx, menu_collapse_id())
                .is_none_or(|state| state.is_open())
    }
}

pub(super) fn open_menu_window(ctx: &egui::Context, visible: &mut bool) {
    PlayModeTab::reset(ctx);
    *visible = true;
    let id = menu_collapse_id();
    if let Some(mut collapse) = egui::collapsing_header::CollapsingState::load(ctx, id) {
        collapse.set_open(true);
        collapse.store(ctx);
        // Show the full page on the first frame, even after closing mid-animation.
        ctx.animate_bool_with_time(id, true, 0.0);
    }
}

/// 左の列の選択項目（BMZ メニューのページ）。
///
/// 設定の10個のタブ（[`SettingsTab`]）は、それぞれ1つの代表ページ（[`SettingsPage::tab_page`]）で
/// 表され、そのタブのセクションが1本のリストに並びます。ほかはキー設定・スキン・ライセンス・ツールで、
/// それぞれ独立したページです。ツールのページは左の列では「ツール」1つにまとまり、本文の上で切り替えます。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum SettingsPage {
    General,
    Video,
    Audio,
    InputDevices,
    KeyConfig,
    #[default]
    Play,
    HispeedLane,
    Songs,
    Select,
    Ir,
    Integrations,
    Skin,
    Licenses,
    Downloads,
    SongMerge,
    CourseEditor,
    NonstopEditor,
    RandomTrainer,
    VideoExport,
    Debug,
    /// 開発用の接続先を指定して起動したときだけ一覧に出す。
    Arena,
}

impl SettingsPage {
    /// このページが属する設定のタブ。タブに属さないページ（キー設定・スキン・ライセンス・ツール）は `None`。
    pub(super) fn tab(self) -> Option<SettingsTab> {
        Some(match self {
            Self::Play => SettingsTab::Play,
            Self::HispeedLane => SettingsTab::HispeedLane,
            Self::Video => SettingsTab::Video,
            Self::Audio => SettingsTab::Audio,
            Self::InputDevices => SettingsTab::Input,
            Self::Songs => SettingsTab::Songs,
            Self::Select => SettingsTab::Select,
            Self::Ir => SettingsTab::Ir,
            Self::Integrations => SettingsTab::Integrations,
            Self::General => SettingsTab::System,
            Self::KeyConfig
            | Self::Skin
            | Self::Licenses
            | Self::Downloads
            | Self::SongMerge
            | Self::CourseEditor
            | Self::NonstopEditor
            | Self::RandomTrainer
            | Self::VideoExport
            | Self::Arena
            | Self::Debug => return None,
        })
    }

    /// タブを選んだときに選択される代表ページ。
    pub(super) const fn tab_page(tab: SettingsTab) -> Self {
        match tab {
            SettingsTab::Play => Self::Play,
            SettingsTab::HispeedLane => Self::HispeedLane,
            SettingsTab::Video => Self::Video,
            SettingsTab::Audio => Self::Audio,
            SettingsTab::Input => Self::InputDevices,
            SettingsTab::Songs => Self::Songs,
            SettingsTab::Select => Self::Select,
            SettingsTab::Ir => Self::Ir,
            SettingsTab::Integrations => Self::Integrations,
            SettingsTab::System => Self::General,
        }
    }

    /// プレイ中（Decide / Play）でも、アプリ設定を編集できるか。
    ///
    /// タブ単位で決める。映像・音声・連携・システムは、従来の音声・映像・一般・連携と同じく編集できる。
    /// システムのプロファイル管理は、セクション自身がプレイ中は無効になる。
    pub(super) fn editable_during_play(self) -> bool {
        matches!(
            self,
            Self::Video
                | Self::Audio
                | Self::Integrations
                | Self::General
                | Self::RandomTrainer
                | Self::Debug
        )
    }

    /// 設定ではなく、左の列の「ツール」にまとめるページ。
    pub(super) fn is_tool(self) -> bool {
        matches!(
            self,
            Self::Downloads
                | Self::SongMerge
                | Self::CourseEditor
                | Self::NonstopEditor
                | Self::RandomTrainer
                | Self::VideoExport
                | Self::Debug
                | Self::Arena
        )
    }

    /// 本文が自前のスクロール領域を持ち、ウィンドウ側の ScrollArea で包まないページ。
    fn owns_scroll(self) -> bool {
        matches!(self, Self::CourseEditor | Self::NonstopEditor | Self::VideoExport | Self::Debug)
    }

    /// 入力をその場で保存するページ。コース作成とノンストップミックスは「保存」で保存するので、
    /// 自動保存の案内を出さない。
    fn saves_automatically(self) -> bool {
        !matches!(self, Self::CourseEditor | Self::NonstopEditor | Self::Arena)
    }

    /// 「ツール」の中で切り替えるページ（左から順）。
    pub(super) const TOOLS: [Self; 8] = [
        Self::Downloads,
        Self::SongMerge,
        Self::RandomTrainer,
        Self::CourseEditor,
        Self::NonstopEditor,
        Self::VideoExport,
        Self::Debug,
        Self::Arena,
    ];

    /// 全ページ（左の列の順）。ライセンスは列の下に固定して別に出し、
    /// ツールのページ（[`Self::TOOLS`]）は「ツール」1つにまとめて出す。
    pub(super) const ENTRIES: [Self; 21] = [
        Self::Play,
        Self::HispeedLane,
        Self::Video,
        Self::Audio,
        Self::InputDevices,
        Self::Songs,
        Self::Select,
        Self::Ir,
        Self::Integrations,
        Self::General,
        Self::KeyConfig,
        Self::Skin,
        Self::Licenses,
        Self::Downloads,
        Self::SongMerge,
        Self::RandomTrainer,
        Self::CourseEditor,
        Self::NonstopEditor,
        Self::VideoExport,
        Self::Arena,
        Self::Debug,
    ];

    fn label(self, text: Localizer) -> String {
        if let Some(tab) = self.tab() {
            return text.text(tab.label_key());
        }
        text.text(match self {
            Self::KeyConfig => "profile-key-config-title",
            Self::Skin => "settings-nav-skin",
            Self::Licenses => "menu-licenses",
            Self::Downloads => "downloads-title",
            Self::SongMerge => "merge-title",
            Self::CourseEditor => "menu-course-editor",
            Self::NonstopEditor => "menu-nonstop-editor",
            Self::RandomTrainer => "menu-random-trainer",
            Self::VideoExport => "chart-tools-export",
            Self::Arena => "settings-nav-arena",
            Self::Debug => "menu-debug",
            _ => unreachable!("tab pages are labelled by their tab"),
        })
    }
}

#[derive(Clone, Default)]
pub(super) struct SettingsNavigation {
    pub(super) page: SettingsPage,
    /// 最後に開いたツール。左の列の「ツール」を選んだときに開く。
    last_tool: Option<SettingsPage>,
    /// アリーナのページを一覧に出すか。
    pub(super) arena: bool,
}

impl SettingsNavigation {
    pub(super) fn show_arena(ctx: &egui::Context, show: bool) {
        let mut navigation = Self::load(ctx);
        if navigation.arena != show {
            navigation.arena = show;
            navigation.store(ctx);
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct SettingsFeedback {
    dirty: std::collections::HashMap<SettingsPage, (bool, bool)>,
    error: Option<String>,
    last_change: f64,
    retry_after: f64,
    errors: [Option<String>; 2],
}

impl SettingsFeedback {
    fn load(ctx: &egui::Context) -> Self {
        ctx.data_mut(|data| data.get_temp(egui::Id::new("settings_feedback")).unwrap_or_default())
    }

    fn store(&self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("settings_feedback"), self.clone()));
    }

    pub(super) fn changed(ctx: &egui::Context, app: bool, profile: bool) {
        if !app && !profile {
            return;
        }
        let mut feedback = Self::load(ctx);
        let dirty = feedback.dirty.entry(SettingsNavigation::load(ctx).page).or_default();
        dirty.0 |= app;
        dirty.1 |= profile;
        feedback.last_change = ctx.input(|input| input.time);
        feedback.store(ctx);
    }

    #[cfg(test)]
    fn has_changes(&self, page: SettingsPage) -> bool {
        self.dirty.get(&page).is_some_and(|&(app, profile)| app || profile)
    }

    fn finish_save(&mut self, app: bool, result: Result<(), String>) {
        let index = usize::from(!app);
        match result {
            Ok(()) => {
                self.errors[index] = None;
                for dirty in self.dirty.values_mut() {
                    if app {
                        dirty.0 = false;
                    } else {
                        dirty.1 = false;
                    }
                }
            }
            Err(error) => self.errors[index] = Some(error),
        }
        self.error = self.errors.iter().flatten().next().cloned();
    }

    pub(super) fn autosave(ctx: &egui::Context, closed: bool) -> (bool, bool) {
        let mut feedback = Self::load(ctx);
        let now = ctx.input(|input| input.time);
        if now < feedback.retry_after || (!closed && now - feedback.last_change < 0.5) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return (false, false);
        }
        let pending = feedback.dirty.values().fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1));
        if pending.0 || pending.1 {
            feedback.retry_after = now + 5.0;
            feedback.store(ctx);
        }
        pending
    }

    pub(super) fn has_pending(ctx: &egui::Context) -> bool {
        Self::load(ctx).dirty.values().any(|&(app, profile)| app || profile)
    }

    pub(super) fn profile_changed(ctx: &egui::Context, profile_id: &str) {
        let id = egui::Id::new("settings_feedback_profile");
        let changed = ctx.data_mut(|data| {
            let previous = data.get_temp::<String>(id);
            data.insert_temp(id, profile_id.to_owned());
            previous.as_deref() != Some(profile_id)
        });
        if changed {
            Self::default().store(ctx);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SettingsDiff {
    pub(super) app: bool,
    pub(super) obs: bool,
    pub(super) profile: bool,
    pub(super) table_sources: bool,
}

/// 設定タブ描画前後の変更検知を、毎フレームの JSON 変換や不要な複製なしで行う。
#[derive(Default)]
pub(super) struct SettingsDiffTracker {
    app: Option<AppConfig>,
    profile: Option<ProfileConfig>,
    #[cfg(test)]
    clone_count: usize,
}

impl SettingsDiffTracker {
    pub(super) fn clear(&mut self) {
        self.app = None;
        self.profile = None;
    }

    pub(super) fn sync_before(&mut self, app: &AppConfig, profile: &ProfileConfig) {
        match &mut self.app {
            Some(cached) => {
                if !cached.persisted_eq(app) {
                    cached.clone_from(app);
                    #[cfg(test)]
                    {
                        self.clone_count += 1;
                    }
                }
            }
            None => {
                self.app = Some(app.clone());
                #[cfg(test)]
                {
                    self.clone_count += 1;
                }
            }
        }
        match &mut self.profile {
            Some(cached) => {
                if !cached.persisted_eq(profile) {
                    cached.clone_from(profile);
                    #[cfg(test)]
                    {
                        self.clone_count += 1;
                    }
                }
            }
            None => {
                self.profile = Some(profile.clone());
                #[cfg(test)]
                {
                    self.clone_count += 1;
                }
            }
        }
    }

    pub(super) fn finish(&mut self, app: &AppConfig, profile: &ProfileConfig) -> SettingsDiff {
        let (app_changed, obs_changed, table_sources_changed) = match &mut self.app {
            Some(before) => {
                let app_changed = !before.persisted_eq(app);
                let obs_changed = app_changed && before.obs != app.obs;
                // 難易度表の一覧の中身が変わる設定。選曲の一覧を読み直す。
                let table_sources_changed = app_changed
                    && (before.tables.sources != app.tables.sources
                        || before.tables.hide_missing_charts != app.tables.hide_missing_charts);
                if app_changed {
                    before.clone_from(app);
                    #[cfg(test)]
                    {
                        self.clone_count += 1;
                    }
                }
                (app_changed, obs_changed, table_sources_changed)
            }
            None => (false, false, false),
        };
        let profile_changed = match &mut self.profile {
            Some(before) => {
                let changed = !before.persisted_eq(profile);
                if changed {
                    before.clone_from(profile);
                    #[cfg(test)]
                    {
                        self.clone_count += 1;
                    }
                }
                changed
            }
            None => false,
        };
        SettingsDiff {
            app: app_changed,
            obs: obs_changed,
            profile: profile_changed,
            table_sources: table_sources_changed,
        }
    }

    #[cfg(test)]
    pub(super) fn clone_count(&self) -> usize {
        self.clone_count
    }
}

impl EguiLayer {
    /// 成功した保存先の保留状態を消し、失敗した保存先は再試行できるよう保持する。
    pub(crate) fn settings_save_finished(&mut self, app: bool, result: Result<(), String>) {
        if !app && result.is_ok() {
            self.profile_manager.summaries.invalidate();
        }
        let mut feedback = SettingsFeedback::load(&self.ctx);
        feedback.finish_save(app, result);
        if feedback.error.is_none() {
            feedback.retry_after = 0.0;
        }
        feedback.store(&self.ctx);
    }
}

impl SettingsNavigation {
    pub(super) fn load(ctx: &egui::Context) -> Self {
        ctx.data_mut(|data| data.get_temp(egui::Id::new("settings_navigation")).unwrap_or_default())
    }

    pub(super) fn store(&self, ctx: &egui::Context) {
        let mut state = self.clone();
        if state.page.is_tool() {
            state.last_tool = Some(state.page);
        }
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("settings_navigation"), state));
    }

    pub(super) fn select(ctx: &egui::Context, page: SettingsPage) {
        let mut state = Self::load(ctx);
        state.page = page;
        state.store(ctx);
    }

    pub(super) fn score_import_selected(&self) -> bool {
        self.page == SettingsPage::Songs
    }

    pub(super) fn accepts_key_capture(&self) -> bool {
        self.page == SettingsPage::KeyConfig
    }

    /// ページを選び、そのページの `section_id`（`SettingsSection::id_salt` の値）の見出しまで、
    /// 次に描くフレームで一度だけスクロールする。
    pub(super) fn select_section(
        ctx: &egui::Context,
        page: SettingsPage,
        section_id: &'static str,
    ) {
        Self::select(ctx, page);
        ctx.data_mut(|data| {
            data.insert_temp::<ScrollTarget>(
                scroll_target_key(),
                Some((page, egui::Id::new(section_id))),
            );
        });
    }
}

fn current_heading_key() -> egui::Id {
    egui::Id::new("settings_current_heading")
}

/// 今描いているセクションのカタログ上の見出し。
pub(super) fn current_heading(ctx: &egui::Context) -> Option<SettingsHeading> {
    ctx.data(|data| data.get_temp::<Option<SettingsHeading>>(current_heading_key())).flatten()
}

fn set_current_heading(ctx: &egui::Context, heading: Option<SettingsHeading>) {
    ctx.data_mut(|data| data.insert_temp(current_heading_key(), heading));
}

/// 次に描くフレームでスクロールする見出し（ページ、セクションの ID）。
type ScrollTarget = Option<(SettingsPage, egui::Id)>;

fn scroll_target_key() -> egui::Id {
    egui::Id::new("settings_scroll_target")
}

/// 設定セクションを選択中のページにだけ描画する。非表示のセクションは実行しない。
/// ID は翻訳された見出しに依存せず、既存の widget namespace を維持する。
pub(super) struct SettingsSection {
    page: SettingsPage,
    title: String,
    scope: String,
    id: egui::Id,
    /// カタログの見出し（`for_heading` のセクションだけ）。
    heading: Option<SettingsHeading>,
    /// セクション全体の説明。セクション内の個別の項目に合わせていないときに、説明欄へ出す。
    info: Option<(String, &'static str)>,
}

impl SettingsSection {
    pub(super) fn new(page: SettingsPage, title: impl Into<String>) -> Self {
        Self {
            page,
            title: title.into(),
            scope: String::new(),
            id: egui::Id::new(page),
            heading: None,
            info: None,
        }
    }

    /// カタログの見出しのセクション。名前・保存先の印・所属タブ・ID を見出しから決める。
    pub(super) fn for_heading(heading: SettingsHeading, text: Localizer) -> Self {
        let scope = heading.scope().label_key();
        let mut section =
            Self::new(SettingsPage::tab_page(heading.tab()), text.text(heading.label_key()))
                .scope(text.text(scope))
                .id_salt(("settings_heading", heading));
        section.heading = Some(heading);
        section
    }

    /// セクション全体の説明を登録する。項目ごとの説明が出ていないときだけ、説明欄に出る。
    pub(super) fn info(mut self, label: impl Into<String>, description_key: &'static str) -> Self {
        self.info = Some((label.into(), description_key));
        self
    }

    pub(super) fn scope(mut self, scope: String) -> Self {
        self.scope = scope;
        self
    }

    pub(super) fn id_salt(mut self, id: impl std::hash::Hash) -> Self {
        self.id = egui::Id::new(id);
        self
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
        let state = SettingsNavigation::load(ui.ctx());
        // 同じタブのセクションは、1本のリストに並べて出す。
        if state.page != self.page {
            return;
        }
        let section = ui.push_id(self.id, |ui| {
            let target = ui.ctx().data(|data| data.get_temp::<ScrollTarget>(scroll_target_key()));
            if target.flatten().is_some_and(|(_, id)| id == self.id) {
                ui.scroll_to_cursor(Some(egui::Align::TOP));
                ui.ctx()
                    .data_mut(|data| data.insert_temp::<ScrollTarget>(scroll_target_key(), None));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong(&self.title);
                ui.weak(&self.scope);
            });
            ui.separator();
            // 項目の説明を登録するとき（テストでは、どの見出しの項目かも記録する）に使う。
            let outer = current_heading(ui.ctx());
            set_current_heading(ui.ctx(), self.heading.or(outer));
            contents(ui);
            set_current_heading(ui.ctx(), outer);
            ui.add_space(12.0);
        });
        if let Some((label, key)) = &self.info {
            register_section_info(ui, section.response.rect, label, key);
        }
    }
}

/// モード選択の「設定」で出す、画面いっぱいの設定画面の枠。
/// 位置・大きさは毎フレーム画面に合わせ、タイトルバーや移動は持たない。
/// 背景は半透明にして、後ろの BMZ の背景を透かす。
fn settings_scene_window(ctx: &egui::Context) -> egui::Window<'static> {
    let screen = ctx.content_rect();
    let mut fill = ctx.global_style().visuals.window_fill;
    fill = egui::Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), 236);
    egui::Window::new("settings_scene")
        .id(egui::Id::new("settings_scene_window"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .fixed_pos(screen.min)
        .fixed_size(screen.size() - egui::vec2(26.0, 26.0))
        .frame(
            egui::Frame::window(&ctx.global_style())
                .fill(fill)
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::same(12)),
        )
}

/// F1 の「BMZ メニュー」。設定ページとツールページを1つのウィンドウにまとめ、
/// 自動保存の状態とナビゲーションをスクロール領域の外に配置する。
#[cfg(test)]
pub(super) fn build_menu_window(
    ctx: &egui::Context,
    open: &mut bool,
    profile_name: &str,
    text: Localizer,
    course_stage_result: bool,
    contents: impl FnOnce(&mut egui::Ui, SettingsPage),
) -> bool {
    build_menu_window_as(ctx, open, false, profile_name, text, course_stage_result, contents)
}

/// `fullscreen` のとき、同じ中身を画面いっぱいの設定画面として出す（モード選択の「設定」）。
pub(super) fn build_menu_window_as(
    ctx: &egui::Context,
    open: &mut bool,
    fullscreen: bool,
    profile_name: &str,
    text: Localizer,
    course_stage_result: bool,
    contents: impl FnOnce(&mut egui::Ui, SettingsPage),
) -> bool {
    let mut back_clicked = false;
    let body = |ui: &mut egui::Ui| {
        if fullscreen {
            // 中身が短くても、画面の下まで枠を広げる。
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                if ui.button(tr!(text, "settings-scene-back")).clicked() {
                    back_clicked = true;
                }
                ui.heading(tr!(text, "settings-scene-title"));
            });
            ui.separator();
        }
        ui.label(format!("{}: {profile_name}", tr!(text, "settings-nav-profile")));
        ui.separator();
        let mut navigation = SettingsNavigation::load(ctx);
        if !navigation.arena && navigation.page == SettingsPage::Arena {
            navigation.page = SettingsPage::General;
        }
        let arena = navigation.arena;
        let listed = |page: SettingsPage| arena || page != SettingsPage::Arena;
        let body_height = (ui.available_height() - 60.0).max(40.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), body_height),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                // 狭い画面ではカテゴリ選択を本文上部の ComboBox に移す。
                let compact = ui.available_width() < 640.0;
                if !compact {
                    ui.allocate_ui_with_layout(
                        egui::vec2(170.0, body_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("settings_sidebar")
                                .max_height((body_height - 64.0).max(0.0))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(160.0);
                                    for page in SettingsPage::ENTRIES {
                                        if page == SettingsPage::Licenses
                                            || page.is_tool()
                                            || !listed(page)
                                        {
                                            continue;
                                        }
                                        let label = page.label(text);
                                        ui.selectable_value(&mut navigation.page, page, label);
                                    }
                                    ui.separator();
                                    tools_entry(ui, text, &mut navigation);
                                });
                            ui.separator();
                            build_manual_button(ui, text);
                            ui.selectable_value(
                                &mut navigation.page,
                                SettingsPage::Licenses,
                                SettingsPage::Licenses.label(text),
                            );
                        },
                    );
                    ui.separator();
                }
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), body_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        if compact {
                            ui.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt("settings_category")
                                    .selected_text(if navigation.page.is_tool() {
                                        tr!(text, "menu-tools")
                                    } else {
                                        navigation.page.label(text)
                                    })
                                    .show_ui(ui, |ui| {
                                        for page in SettingsPage::ENTRIES {
                                            // ツールは「ツール」1つにまとめる。
                                            if page == SettingsPage::TOOLS[0] {
                                                tools_entry(ui, text, &mut navigation);
                                            }
                                            if !page.is_tool() {
                                                ui.selectable_value(
                                                    &mut navigation.page,
                                                    page,
                                                    page.label(text),
                                                );
                                            }
                                        }
                                    });
                                build_manual_button(ui, text);
                            });
                        } else if navigation.page.is_tool() {
                            ui.heading(tr!(text, "menu-tools"));
                        } else {
                            ui.heading(navigation.page.label(text));
                        }
                        // ツールの切り替えは、本文のスクロールや無効化の外に置く。
                        if navigation.page.is_tool() {
                            ui.horizontal_wrapped(|ui| {
                                for page in SettingsPage::TOOLS {
                                    if !listed(page) {
                                        continue;
                                    }
                                    let label = page.label(text);
                                    ui.selectable_value(&mut navigation.page, page, label);
                                }
                            });
                            ui.separator();
                        }
                        navigation.store(ctx);
                        // 別のタブへ移ったら、使われなかったスクロール指定は捨てる。
                        ctx.data_mut(|data| {
                            let key = scroll_target_key();
                            let stale = data
                                .get_temp::<ScrollTarget>(key)
                                .flatten()
                                .is_some_and(|(page, _)| page != navigation.page);
                            if stale {
                                data.insert_temp::<ScrollTarget>(key, None);
                            }
                        });
                        // スクロール領域自身はページ間で同じ矩形・同じ ID を
                        // 保持する。ページごとの差分は内側の名前空間へ閉じ込め、
                        // スクロール領域そのものの ID 変更診断を発生させない。
                        let content_id = ("settings_content_body", navigation.page);
                        let contents = |ui: &mut egui::Ui| {
                            if course_stage_result && navigation.page != SettingsPage::Debug {
                                ui.label(tr!(text, "settings-disabled-during-course-stage-result"));
                            } else {
                                contents(ui, navigation.page);
                            }
                        };
                        let owns_scroll = navigation.page.owns_scroll()
                            || (navigation.page == SettingsPage::Skin
                                && ui.available_height() >= 380.0);
                        let show_body = |ui: &mut egui::Ui| {
                            if owns_scroll {
                                ui.push_id(content_id, contents);
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("settings_content")
                                    .auto_shrink([false, false])
                                    .max_height(ui.available_height())
                                    .show(ui, |ui| {
                                        ui.push_id(content_id, contents);
                                    });
                            }
                        };
                        // 項目ごとの説明欄。広いときは右側、狭いときは下側に出す。
                        // 狭いときは各項目の ⓘ も残す。
                        let has_info = navigation.page.has_info_pane() && !course_stage_result;
                        let info_right = has_info && info_pane_fits_right(ui.available_width());
                        settings_info_begin(ctx, info_right);
                        if info_right {
                            let height = ui.available_height();
                            ui.horizontal_top(|ui| {
                                let body_width = (ui.available_width()
                                    - info_pane_width()
                                    - ui.spacing().item_spacing.x * 2.0
                                    - 8.0)
                                    .max(0.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(body_width, height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    show_body,
                                );
                                ui.separator();
                                ui.allocate_ui_with_layout(
                                    egui::vec2(info_pane_width(), height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| build_info_pane(ui, text, navigation.page),
                                );
                            });
                        } else if has_info {
                            let height =
                                (ui.available_height() - info_pane_bottom_height()).max(40.0);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    show_body,
                                );
                            });
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), info_pane_bottom_height() - 8.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| build_info_pane(ui, text, navigation.page),
                            );
                        } else {
                            // 説明欄の有無でウィジェット ID の親が変わらないよう、右側に出すときと
                            // 同じ入れ子で描く。
                            let height = ui.available_height();
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    show_body,
                                );
                            });
                        }
                    },
                );
            },
        );
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let feedback = SettingsFeedback::load(ctx);
            if let Some(error) = &feedback.error {
                ui.colored_label(egui::Color32::LIGHT_RED, tr!(text, "settings-save-failed"))
                    .on_hover_text(error);
            } else if navigation.page.saves_automatically() {
                ui.small(tr!(text, "settings-autosave-help"));
            }
        });
    };
    if fullscreen {
        settings_scene_window(ctx).show(ctx, body);
        if back_clicked {
            *open = false;
        }
        return *open;
    }
    localized_sized_panel_window(
        MENU_WINDOW_ID,
        tr!(text, "menu-title"),
        ctx,
        open,
        900.0,
        650.0,
        egui::pos2(220.0, 32.0),
    )
    .collapsible(true)
    .show(ctx, body);
    // egui still paints the body while closing. The title bar updates this state
    // before show returns, so input capture can end on the actual click.
    *open
        && egui::collapsing_header::CollapsingState::load(ctx, menu_collapse_id())
            .is_some_and(|state| state.is_open())
}

/// 左の列（狭い画面ではカテゴリの一覧）の「ツール」。
fn tools_entry(ui: &mut egui::Ui, text: Localizer, navigation: &mut SettingsNavigation) {
    if ui.selectable_label(navigation.page.is_tool(), tr!(text, "menu-tools")).clicked()
        && !navigation.page.is_tool()
    {
        navigation.page = navigation.last_tool.unwrap_or(SettingsPage::TOOLS[0]);
    }
}

fn build_manual_button(ui: &mut egui::Ui, text: Localizer) {
    manual_link_button(
        ui,
        text,
        tr!(text, "menu-open-manual"),
        manual_url(text.locale()),
        "bmz_menu_manual_open_error",
    );
}

/// マニュアルのページをブラウザーで開くボタン。開けなかった理由をボタンの後ろに出す。
pub(super) fn manual_link_button(
    ui: &mut egui::Ui,
    text: Localizer,
    label: String,
    url: String,
    error_id: &str,
) {
    let error_id = egui::Id::new(error_id);
    if ui.button(label).on_hover_text(&url).clicked() {
        let error = crate::song_download::open_browser_urls(std::slice::from_ref(&url))
            .err()
            .map(|error| format!("{error:#}"));
        if let Some(error) = &error {
            tracing::warn!(%error, %url, "failed to open manual");
        }
        ui.data_mut(|data| data.insert_temp(error_id, error));
    }
    if let Some(error) = ui.data(|data| data.get_temp::<Option<String>>(error_id)).flatten() {
        ui.colored_label(
            egui::Color32::LIGHT_RED,
            tr!(text, "menu-manual-open-failed", "error" => error),
        );
    }
}

pub(super) fn setting_help(
    ui: &mut egui::Ui,
    text: Localizer,
    setting_label: &str,
    description_key: &str,
) {
    setting_help_with(ui, text, setting_label, |ui| {
        ui.add(egui::Label::new(text.text(description_key)).wrap());
    });
}

/// The ⓘ button of [`setting_help`] with a description drawn by the caller.
pub(super) fn setting_help_with(
    ui: &mut egui::Ui,
    text: Localizer,
    setting_label: &str,
    description: impl Fn(&mut egui::Ui),
) {
    // 説明欄が右側にあるときは、ⓘ の代わりに説明欄へ出す。
    if info_pane_is_wide(ui.ctx()) {
        return;
    }
    let font = egui::FontSelection::Default
        .resolve_with_fallback(ui.style(), egui::TextStyle::Button.into());
    let icon = if ui.fonts_mut(|fonts| fonts.has_glyph(&font, 'ⓘ')) { "ⓘ" } else { "[i]" };
    let button = ui.small_button(icon);
    let mut args = FluentArgs::new();
    args.set("setting", setting_label);
    let accessible_label = text.format("settings-open-item-help", &args);
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, button.enabled(), &accessible_label)
    });
    let show_description = |ui: &mut egui::Ui| {
        ui.set_max_width(320.0);
        description(ui);
    };
    let popup = egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(show_description);
    if popup.is_none() {
        button.on_hover_ui(show_description);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_help_shows_description_while_hovered() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let key = "profile-play-session-mode-help";
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0));
        let frame = |time, events| {
            ctx.run_ui(
                egui::RawInput {
                    events,
                    time: Some(time),
                    screen_rect: Some(viewport),
                    ..Default::default()
                },
                |ui| setting_help(ui, text, "Session mode", key),
            )
        };
        let initial = frame(0.0, Vec::new());
        let icon = initial
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(label) = &shape.shape
                    && matches!(label.galley.text(), "ⓘ" | "[i]")
                {
                    return Some(label.pos + label.galley.rect.center().to_vec2());
                }
                None
            })
            .expect("help icon");
        let description = text.text(key);
        let has_tooltip = |output: &egui::FullOutput| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(label) if label.galley.text() == description)
            })
        };

        assert!(!has_tooltip(&initial));
        let _ = frame(0.1, vec![egui::Event::PointerMoved(icon)]);
        let _ = frame(1.0, Vec::new());
        assert!(has_tooltip(&frame(2.0, Vec::new())));
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(!has_tooltip(&frame(3.0, vec![egui::Event::PointerMoved(viewport.max)])));
    }

    #[test]
    fn setting_help_opens_with_keyboard_and_escape_keeps_the_bmz_menu_open() {
        use crate::ui::runtime::{MenuEscape, menu_escape_action};

        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let frame = |events| {
            let _ = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                setting_help(ui, text, "Session mode", "profile-play-session-mode-help");
            });
        };
        let press = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };

        frame(Vec::new());
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(vec![press(egui::Key::Tab)]);
        frame(vec![press(egui::Key::Enter)]);
        assert!(egui::Popup::is_any_open(&ctx));
        // Escape arrives before the next egui pass, just after the popup opened.
        assert!(!ctx.any_popup_open());
        let action = menu_escape_action(&ctx, true, false);
        assert_eq!(action, MenuEscape::KeptForPopup);
        assert!(action.handled());
        frame(vec![press(egui::Key::Escape)]);
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn autosave_debounces_changes_flushes_on_close_and_retries_failures() {
        let ctx = egui::Context::default();
        let frame = |time: f64, changed: (bool, bool), closed: bool| {
            let mut pending = (false, false);
            let _ = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| {
                SettingsFeedback::changed(ui.ctx(), changed.0, changed.1);
                pending = SettingsFeedback::autosave(ui.ctx(), closed);
            });
            pending
        };
        assert_eq!(frame(0.0, (true, false), false), (false, false));
        assert!(SettingsFeedback::has_pending(&ctx));
        assert_eq!(frame(0.3, (false, true), false), (false, false));
        assert_eq!(frame(0.7, (false, false), false), (false, false));
        assert_eq!(frame(0.9, (false, false), false), (true, true));
        let mut feedback = SettingsFeedback::load(&ctx);
        feedback.finish_save(true, Err("Disk full".into()));
        feedback.finish_save(false, Ok(()));
        feedback.store(&ctx);
        assert_eq!(frame(1.0, (false, false), true), (false, false));
        assert_eq!(frame(6.0, (false, false), false), (true, false));
        SettingsFeedback::default().store(&ctx);
        assert_eq!(frame(7.0, (false, true), true), (false, true));
        let mut feedback = SettingsFeedback::load(&ctx);
        feedback.finish_save(false, Ok(()));
        feedback.store(&ctx);
        assert_eq!(frame(13.0, (false, false), false), (false, false));
        assert!(!SettingsFeedback::has_pending(&ctx));
    }

    #[test]
    fn failed_save_keeps_changes_when_the_other_config_saves_successfully() {
        let mut feedback = SettingsFeedback::default();
        feedback.dirty.insert(SettingsPage::Audio, (true, true));
        feedback.finish_save(true, Err("Disk full".into()));
        feedback.finish_save(false, Ok(()));
        assert_eq!(feedback.dirty[&SettingsPage::Audio], (true, false));
        assert_eq!(feedback.error.as_deref(), Some("Disk full"));
        assert!(feedback.has_changes(SettingsPage::Audio));
        feedback.finish_save(true, Ok(()));
        assert!(!feedback.has_changes(SettingsPage::Audio));
        assert!(feedback.error.is_none());
    }

    #[test]
    fn sections_of_other_tabs_do_not_run_and_the_tab_shows_all_its_sections() {
        let ctx = egui::Context::default();
        let navigation = SettingsNavigation { page: SettingsPage::KeyConfig, ..Default::default() };
        navigation.store(&ctx);
        assert!(navigation.accepts_key_capture());
        SettingsNavigation::select(&ctx, SettingsPage::Audio);
        assert!(!SettingsNavigation::load(&ctx).accepts_key_capture());
        SettingsNavigation::select(&ctx, SettingsPage::KeyConfig);
        assert!(SettingsNavigation::load(&ctx).accepts_key_capture());
        let mut visible = false;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            SettingsSection::new(SettingsPage::Audio, "hidden")
                .show(ui, |_| panic!("hidden section ran"));
            SettingsSection::new(SettingsPage::InputDevices, "devices")
                .show(ui, |_| panic!("other tab ran"));
            SettingsSection::new(SettingsPage::KeyConfig, "bindings").show(ui, |_| visible = true);
        });
        assert!(visible);

        // 同じタブのセクションは、そのタブを選んでいれば1本のリストに並ぶ。
        for page in [SettingsPage::Audio, SettingsPage::General, SettingsPage::Select] {
            SettingsNavigation::select(&ctx, page);
            let mut ran = 0;
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                for index in 0..2 {
                    SettingsSection::new(page, "section").id_salt(index).show(ui, |_| ran += 1);
                }
            });
            assert_eq!(ran, 2, "{page:?}");
        }
    }

    #[test]
    fn course_stage_result_locks_menu_pages_until_the_course_result() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut open = true;
        let mut render = |page, course_stage_result| {
            SettingsNavigation::select(&ctx, page);
            let mut built = false;
            let _ = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen_rect), ..Default::default() },
                |_| {
                    build_menu_window(
                        &ctx,
                        &mut open,
                        "Test",
                        text,
                        course_stage_result,
                        |_, page| {
                            assert_eq!(page, SettingsNavigation::load(&ctx).page);
                            built = true;
                        },
                    );
                },
            );
            assert!(open);
            built
        };

        assert!(render(SettingsPage::Play, false));
        for page in SettingsPage::ENTRIES {
            assert_eq!(render(page, true), page == SettingsPage::Debug, "{page:?}");
        }
        assert!(render(SettingsPage::Play, false));
    }

    #[test]
    fn settings_window_keeps_autosave_status_inside_viewport_with_long_content() {
        for size in [egui::vec2(480.0, 480.0), egui::vec2(1280.0, 800.0)] {
            let ctx = egui::Context::default();
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut saw_save_button = false;
            for _ in 0..3 {
                let output = ctx.run_ui(
                    egui::RawInput { screen_rect: Some(rect), ..Default::default() },
                    |ui| {
                        build_menu_window(
                            ui.ctx(),
                            &mut true,
                            "Test",
                            Localizer::new(AppLocale::En),
                            false,
                            |ui, _| {
                                for _ in 0..100 {
                                    ui.label("A setting with explanatory text");
                                }
                            },
                        );
                    },
                );
                let save = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == "Changes are saved automatically." =>
                    {
                        Some((shape.clip_rect, text.galley.rect.translate(text.pos.to_vec2())))
                    }
                    _ => None,
                });
                // Window の初回 sizing pass には描画がないことがある。
                if let Some((clip, button)) = save {
                    saw_save_button = true;
                    assert!(rect.contains_rect(button), "save button outside viewport: {button:?}");
                    assert!(clip.contains_rect(button), "save button clipped: {button:?}");
                }
            }
            assert!(saw_save_button, "save button was not rendered");
            let window =
                ctx.memory(|memory| memory.area_rect(egui::Id::new("settings_workspace"))).unwrap();
            assert!(rect.contains_rect(window), "window outside viewport: {window:?}");
        }
    }

    #[test]
    fn settings_scene_fills_the_screen_and_back_button_closes_it() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut open = true;
        let mut back_pos = None;
        for _ in 0..3 {
            let output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), ..Default::default() },
                |ui| {
                    build_menu_window_as(
                        ui.ctx(),
                        &mut open,
                        true,
                        "Default",
                        text,
                        false,
                        |_, _| {},
                    );
                },
            );
            for shape in output.shapes {
                if let egui::Shape::Text(label) = shape.shape
                    && label.galley.job.text == text.text("settings-scene-back")
                {
                    back_pos = Some(label.pos);
                }
            }
        }
        // 画面いっぱいに出る（既定のオーバーレイの位置 220,32 には出ない）。
        let area = ctx.memory(|m| m.area_rect(egui::Id::new("settings_scene_window"))).unwrap();
        assert!(
            area.width() >= rect.width() - 2.0 && area.height() >= rect.height() - 2.0,
            "{area:?}"
        );
        assert!(open);
        // 戻るボタンを押すと、閉じる。
        let pos = back_pos.expect("back button is visible");
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let events = [egui::Event::PointerMoved(pos), click(true), click(false)];
        for event in events {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events: vec![event],
                    ..Default::default()
                },
                |ui| {
                    build_menu_window_as(
                        ui.ctx(),
                        &mut open,
                        true,
                        "Default",
                        text,
                        false,
                        |_, _| {},
                    );
                },
            );
        }
        assert!(!open);
    }

    #[test]
    fn tool_pages_follow_settings_and_manual_sits_above_licenses() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let keys = [
            "settings-tab-play",
            "settings-tab-hispeed-lane",
            "settings-tab-system",
            "menu-tools",
            "menu-open-manual",
            "menu-licenses",
        ];
        let mut tops = [None; 6];
        for _ in 0..3 {
            let output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), ..Default::default() },
                |ui| {
                    build_menu_window(ui.ctx(), &mut true, "Default", text, false, |_, _| {});
                },
            );
            for shape in output.shapes {
                if let egui::Shape::Text(label) = shape.shape
                    && let Some(index) =
                        keys.iter().position(|key| label.galley.job.text == text.text(key))
                {
                    tops[index] = Some(label.pos.y);
                }
            }
        }
        let tops = tops.map(|top| top.expect("sidebar entry is visible"));
        assert!(
            tops.windows(2).all(|pair| pair[0] < pair[1]),
            "unexpected sidebar order: {tops:?}"
        );
    }

    /// 左の列には「ツール」が1つだけ出て、開くとツールを切り替えられる（Issue #326）。
    /// 直接ページを開く入口は、そのページと切り替えを出す。
    #[test]
    fn tools_are_one_sidebar_entry_with_a_switcher_inside() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let frame = |events: Vec<egui::Event>| {
            let mut shown = None;
            let output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), events, ..Default::default() },
                |ui| {
                    build_menu_window(ui.ctx(), &mut true, "Default", text, false, |_, page| {
                        shown = Some(page);
                    });
                },
            );
            (output, shown)
        };
        let find = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(found) if found.galley.job.text == label => {
                    Some(found.galley.rect.translate(found.pos.to_vec2()).center())
                }
                _ => None,
            })
        };
        let click = |label: &str| {
            frame(Vec::new());
            let pos =
                find(&frame(Vec::new()).0, label).unwrap_or_else(|| panic!("{label:?} is visible"));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            frame(Vec::new()).1
        };
        let tool_labels: Vec<_> =
            // アリーナは、部屋を使えるときだけ出る。
            SettingsPage::TOOLS
                .into_iter()
                .filter(|page| *page != SettingsPage::Arena)
                .map(|page| page.label(text))
                .collect();

        // ツール以外のページでは、ツールのページ名は出ない。
        frame(Vec::new());
        let (output, _) = frame(Vec::new());
        assert!(tool_labels.iter().all(|label| find(&output, label).is_none()));

        assert_eq!(click(&text.text("menu-tools")), Some(SettingsPage::Downloads));
        let (output, _) = frame(Vec::new());
        // 左から順に並び、入りきらない分は折り返す。
        let positions: Vec<_> = tool_labels
            .iter()
            .map(|label| find(&output, label).unwrap_or_else(|| panic!("{label:?}")))
            .map(|pos| (pos.y.round(), pos.x))
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{positions:?}");

        assert_eq!(click(&tool_labels[2]), Some(SettingsPage::RandomTrainer));
        // ほかのページから戻ると、最後に開いたツールが出る。
        assert_eq!(click(&text.text("settings-tab-audio")), Some(SettingsPage::Audio));
        assert_eq!(click(&text.text("menu-tools")), Some(SettingsPage::RandomTrainer));
        // 直接開く入口（選曲の一覧などから）は、そのページを出す。
        SettingsNavigation::select(&ctx, SettingsPage::NonstopEditor);
        assert_eq!(frame(Vec::new()).1, Some(SettingsPage::NonstopEditor));
    }

    #[test]
    fn every_settings_page_belongs_to_one_tab_and_the_sidebar_lists_the_tabs_in_order() {
        use crate::config::settings_catalog::SettingsTab;
        // 左の列の設定タブは、カタログのタブと同じ順で、代表ページを1つずつ持つ。
        let sidebar_tabs: Vec<_> =
            SettingsPage::ENTRIES.iter().filter_map(|page| page.tab()).collect();
        assert_eq!(sidebar_tabs, SettingsTab::ALL);
        for tab in SettingsTab::ALL {
            let page = SettingsPage::tab_page(tab);
            assert_eq!(page.tab(), Some(tab));
        }
        // どのページも、左の列の項目として並ぶ（タブに属さないページは独立した項目）。
        for page in [
            SettingsPage::General,
            SettingsPage::Video,
            SettingsPage::Audio,
            SettingsPage::InputDevices,
            SettingsPage::KeyConfig,
            SettingsPage::Play,
            SettingsPage::Songs,
            SettingsPage::Select,
            SettingsPage::Ir,
            SettingsPage::Integrations,
            SettingsPage::Skin,
            SettingsPage::Licenses,
        ] {
            assert!(SettingsPage::ENTRIES.contains(&page), "{page:?}");
            assert!(!page.owns_scroll(), "{page:?} scrolls inside the shared list");
        }
    }

    #[test]
    fn editing_during_play_is_decided_per_tab() {
        // 従来の音声・映像・一般・連携は、プレイ中も編集できる。タブでは映像・音声・連携・システム。
        for page in [
            SettingsPage::Video,
            SettingsPage::Audio,
            SettingsPage::Integrations,
            SettingsPage::General,
            SettingsPage::RandomTrainer,
            SettingsPage::Debug,
        ] {
            assert!(page.editable_during_play(), "{page:?}");
        }
        // それ以外（プレイ・入力・曲・難易度表・選曲・IR・キー設定・スキン・ツール）は、プレイ中は編集できない。
        for page in [
            SettingsPage::Play,
            SettingsPage::InputDevices,
            SettingsPage::KeyConfig,
            SettingsPage::Songs,
            SettingsPage::Select,
            SettingsPage::Ir,
            SettingsPage::Skin,
            SettingsPage::Licenses,
            SettingsPage::Downloads,
            SettingsPage::SongMerge,
            SettingsPage::CourseEditor,
            SettingsPage::VideoExport,
        ] {
            assert!(!page.editable_during_play(), "{page:?}");
        }
    }

    /// 曲・難易度表のタブに、データ移行の3機能（スコア・リプレイ・beatoraja の曲 DB）が
    /// プルダウンなしの見出しとして並ぶ。ほかのタブには出ない。
    #[test]
    fn data_migration_features_are_separate_headings_of_the_songs_tab() {
        let text = Localizer::new(AppLocale::En);
        let titles = [
            text.text("settings-score-import-title"),
            text.text("settings-nav-replay-import"),
            text.text("settings-song-import-title"),
        ];
        let shown = |page| {
            let ctx = egui::Context::default();
            SettingsNavigation::select(&ctx, page);
            let mut texts = Vec::new();
            for _ in 0..2 {
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let library = EguiLibraryInput {
                        can_delete_imports: true,
                        downloads: &Default::default(),
                        download_preview: &Default::default(),
                        download_scope: None,
                        difficulty_tables: &[],
                        song_scan_status: None,
                        non_recursive_empty_roots: &Default::default(),
                        table_fetch_status: None,
                    };
                    build_library_settings_sections(
                        ui,
                        &mut AppConfig::default(),
                        &library,
                        text,
                        &mut LibrarySettingsState::default(),
                        &mut SongImportUi::default(),
                        Path::new("."),
                        Path::new("profiles/default"),
                        &mut EguiLibraryActions::default(),
                    );
                });
                texts = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(label) => Some(label.galley.job.text.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
            }
            texts
        };
        // どの移行機能も、サブページの切り替え（プルダウン）なしで同時に見える。
        let on_tab = shown(SettingsPage::Songs);
        for title in &titles {
            assert!(on_tab.contains(title), "{title:?} missing from {on_tab:?}");
        }
        for page in
            [SettingsPage::Play, SettingsPage::Select, SettingsPage::Ir, SettingsPage::General]
        {
            let other = shown(page);
            assert!(titles.iter().all(|title| !other.contains(title)), "{page:?}");
        }
    }

    #[test]
    fn data_migration_opens_the_songs_and_data_tab_at_its_heading() {
        let ctx = egui::Context::default();
        SettingsNavigation::select_section(&ctx, SettingsPage::Select, "settings_score_import");
        assert_eq!(SettingsNavigation::load(&ctx).page, SettingsPage::Select);
        assert!(
            ctx.data(|data| data.get_temp::<ScrollTarget>(scroll_target_key())).flatten().is_some()
        );
        // 見出しが描かれると、スクロール指定は一度で消える。
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            SettingsSection::new(SettingsPage::Select, "Import")
                .id_salt("settings_score_import")
                .show(ui, |_| {});
        });
        assert!(
            ctx.data(|data| data.get_temp::<ScrollTarget>(scroll_target_key())).flatten().is_none()
        );
    }

    #[test]
    fn license_navigation_stays_at_the_bottom_of_the_sidebar() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut license_rect = None;
        let mut save_rect = None;
        for _ in 0..3 {
            let output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), ..Default::default() },
                |ui| {
                    build_menu_window(ui.ctx(), &mut true, "Default", text, false, |_, _| {});
                },
            );
            for shape in output.shapes {
                if let egui::Shape::Text(label) = shape.shape {
                    let rect = label.galley.rect.translate(label.pos.to_vec2());
                    if label.galley.job.text == text.text("menu-licenses") {
                        license_rect = Some(rect);
                    }
                    if label.galley.job.text == text.text("settings-autosave-help") {
                        save_rect = Some(rect);
                    }
                }
            }
        }
        let license = license_rect.expect("license navigation is visible");
        let save = save_rect.expect("save button is visible");
        assert!(license.top() > 400.0, "license should be pinned below the category list");
        assert!(license.bottom() < save.top(), "license should be above the footer");
    }

    #[test]
    fn title_bar_button_collapses_and_restores_the_menu_page() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let text = Localizer::new(AppLocale::En);
        let id = egui::Id::new("settings_workspace");
        SettingsNavigation::select(&ctx, SettingsPage::KeyConfig);
        let mut open = true;
        let mut frame = |time, events| {
            let mut page = None;
            let mut expanded = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    expanded =
                        build_menu_window(ui.ctx(), &mut open, "Default", text, false, |_, p| {
                            page = Some(p);
                        });
                },
            );
            assert!(open, "the collapse button must leave the menu open");
            (expanded, page)
        };
        for time in [0.0, 0.02, 0.04] {
            assert_eq!(frame(time, Vec::new()), (true, Some(SettingsPage::KeyConfig)));
        }
        let window = ctx.memory(|memory| memory.area_rect(id)).unwrap();
        let button = window.min + egui::vec2(14.0, 14.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(0.06, vec![egui::Event::PointerMoved(button), click(true)]);
        assert_eq!(frame(0.08, vec![click(false)]), (false, Some(SettingsPage::KeyConfig)));
        frame(0.10, Vec::new());
        assert_eq!(frame(0.30, Vec::new()), (false, None));
        let collapsed = ctx.memory(|memory| memory.area_rect(id)).unwrap();
        assert!(!collapsed.contains(window.center()));

        frame(0.32, vec![click(true)]);
        assert!(frame(0.34, vec![click(false)]).0);
        frame(0.36, Vec::new());
        assert_eq!(frame(0.54, Vec::new()), (true, Some(SettingsPage::KeyConfig)));
    }

    #[test]
    fn opening_settings_while_the_menu_is_collapsed_shows_the_page_immediately() {
        assert_opening_collapsed_menu_shows_page(false);
    }

    #[test]
    fn reopening_a_menu_closed_while_collapsed_shows_the_saved_page_immediately() {
        assert_opening_collapsed_menu_shows_page(true);
    }

    fn assert_opening_collapsed_menu_shows_page(close_first: bool) {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let id = egui::Id::new(MENU_WINDOW_ID);
        SettingsNavigation::select(&ctx, SettingsPage::KeyConfig);
        let collapsed = egui::collapsing_header::CollapsingState::load_with_default_open(
            &ctx,
            menu_collapse_id(),
            false,
        );
        collapsed.store(&ctx);
        let mut open = true;
        let frame = |open: &mut bool, events| {
            let mut page = None;
            let mut expanded = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    expanded = build_menu_window(ui.ctx(), open, "Default", text, false, |_, p| {
                        page = Some(p)
                    });
                },
            );
            (expanded, page)
        };

        for _ in 0..3 {
            assert_eq!(frame(&mut open, vec![]), (false, None));
        }
        let title = ctx.memory(|memory| memory.area_rect(id)).unwrap();
        assert!(open);
        if close_first {
            let button = title.right_top() + egui::vec2(-14.0, 14.0);
            let click = |pressed| egui::Event::PointerButton {
                pos: button,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut open, vec![egui::Event::PointerMoved(button), click(true)]);
            frame(&mut open, vec![click(false)]);
            assert!(!open);
        }

        open_menu_window(&ctx, &mut open);
        assert_eq!(frame(&mut open, vec![]), (true, Some(SettingsPage::KeyConfig)));
        let reopened = ctx.memory(|memory| memory.area_rect(id)).unwrap();
        assert!(reopened.height() > title.height() + 100.0);
    }

    #[test]
    fn switching_settings_pages_scopes_content_widget_ids() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let text = Localizer::new(AppLocale::En);
        let mut open = true;
        let render = |ctx: &egui::Context, open: &mut bool| {
            ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |_| {
                build_menu_window(ctx, open, "Default", text, false, |ui, _| {
                    let rect = ui.available_rect_before_wrap();
                    let _ = ui.interact(
                        egui::Rect::from_min_size(rect.min, egui::vec2(200.0, 22.0)),
                        // 各ページの本文は同じウィジェット ID を使う。本文の親 ID
                        // がページ単位で分離されていれば、ページ切り替え時に
                        // egui の「矩形の ID 変更」診断は発生しない。
                        egui::Id::new("settings-page-first-widget"),
                        egui::Sense::click(),
                    );
                });
            })
        };
        for page in [
            SettingsPage::Play,
            SettingsPage::Audio,
            SettingsPage::InputDevices,
            SettingsPage::Select,
            SettingsPage::General,
            SettingsPage::Select,
            SettingsPage::KeyConfig,
            SettingsPage::Skin,
            SettingsPage::Downloads,
            SettingsPage::SongMerge,
            SettingsPage::CourseEditor,
            SettingsPage::RandomTrainer,
            SettingsPage::Debug,
        ] {
            SettingsNavigation::select(&ctx, page);
            let output = render(&ctx, &mut open);
            let red_rects = output
                .shapes
                .iter()
                .filter(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) => {
                        rect.fill == egui::Color32::TRANSPARENT
                            && rect.stroke.color == egui::Color32::RED
                            && rect.stroke.width == 2.0
                    }
                    _ => false,
                })
                .count();
            assert_eq!(red_rects, 0, "unexpected diagnostic red rectangles on {page:?}");
        }
    }

    #[test]
    fn e3_only_edit_requests_profile_save_and_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.toml");
        let app = AppConfig::default();
        let mut profile = ProfileConfig::new_default("default", "Default", 1);
        let mut tracker = SettingsDiffTracker::default();
        for enabled in [true, false] {
            tracker.sync_before(&app, &profile);
            profile.play.pre_start_e3_quick_retry = enabled;
            assert_eq!(
                tracker.finish(&app, &profile),
                SettingsDiff { profile: true, ..Default::default() }
            );
            crate::config::save::save_profile_config(&path, &profile).unwrap();
            profile = crate::config::load::load_profile_config(&path).unwrap();
            assert_eq!(profile.play.pre_start_e3_quick_retry, enabled);
        }
    }

    #[test]
    fn settings_diff_tracker_avoids_cloning_unchanged_frames_and_matches_persisted_fields() {
        let mut tracker = SettingsDiffTracker::default();
        let mut app = AppConfig::default();
        let mut profile = ProfileConfig::new_default("default", "Default", 1);

        // Initial frame clones both configs once.
        tracker.sync_before(&app, &profile);
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        assert_eq!(tracker.clone_count(), 2);

        // Unchanged frames neither report diffs nor allocate clones.
        for _ in 0..5 {
            tracker.sync_before(&app, &profile);
            assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        }
        assert_eq!(tracker.clone_count(), 2);

        // Non-persisted fields are ignored just like serde_json::to_value.
        tracker.sync_before(&app, &profile);
        app.input.gamepad_slot_runtime_device_ids = [Some(42), None];
        app.downloads.legacy_save_dir = "legacy".into();
        profile.active_play_mode = bmz_core::key_mode::InputKeyMode::K14;
        profile.input.analog_scratch_timeout_ms = 999;
        profile.skin.legacy_offsets.push(SkinOffsetConfig::default());
        profile.ui.language = "ja-JP".into();
        let mut canonical_profile = profile.clone();
        canonical_profile.ui.language = "ja".into();
        assert!(profile.persisted_eq(&canonical_profile));
        assert_eq!(
            serde_json::to_value(&profile).unwrap(),
            serde_json::to_value(&canonical_profile).unwrap()
        );
        // Reset language so only skipped fields differ from the snapshot.
        profile.ui.language = AppLocale::system_default().code().to_owned();
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        assert_eq!(tracker.clone_count(), 2);

        // External changes before sync_before do not trigger UI diff.
        app.select.scroll_duration_low_ms = 250;
        tracker.sync_before(&app, &profile);
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        assert_eq!(tracker.clone_count(), 3);

        // Non-OBS app change sets app=true, obs=false.
        tracker.sync_before(&app, &profile);
        app.select.scroll_duration_high_ms = 30;
        assert_eq!(
            tracker.finish(&app, &profile),
            SettingsDiff { app: true, ..Default::default() }
        );

        // OBS change sets app=true and obs=true.
        tracker.sync_before(&app, &profile);
        app.obs.enabled = !app.obs.enabled;
        assert_eq!(
            tracker.finish(&app, &profile),
            SettingsDiff { app: true, obs: true, ..Default::default() }
        );

        // Profile change sets profile=true.
        tracker.sync_before(&app, &profile);
        profile.select.random_select = true;
        assert_eq!(
            tracker.finish(&app, &profile),
            SettingsDiff { profile: true, ..Default::default() }
        );

        tracker.sync_before(&app, &profile);
        app.tables.sources.swap(0, 1);
        assert_eq!(
            tracker.finish(&app, &profile),
            SettingsDiff { app: true, table_sources: true, ..Default::default() }
        );
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());

        // NaN floats remain stable across unchanged frames.
        profile.lane.classic_hispeed_step = f32::NAN;
        profile.normalize_play_mode_configs();
        let steps = profile.play_mode.get_mut("9k").unwrap().adjustments.as_mut().unwrap();
        steps.hispeed_change_ratio = f32::NAN;
        steps.floating_hispeed_step = f32::NAN;
        profile.lane.hispeed = f32::NAN;
        profile.play.assist.scroll_rate = f64::NAN;
        tracker.sync_before(&app, &profile);
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        let clones_after_nan_sync = tracker.clone_count();
        tracker.sync_before(&app, &profile);
        assert_eq!(tracker.finish(&app, &profile), SettingsDiff::default());
        assert_eq!(tracker.clone_count(), clones_after_nan_sync);
        profile
            .play_mode
            .get_mut("9k")
            .unwrap()
            .adjustments
            .as_mut()
            .unwrap()
            .hispeed_change_ratio = 0.25;
        assert!(tracker.finish(&app, &profile).profile);
    }
}
