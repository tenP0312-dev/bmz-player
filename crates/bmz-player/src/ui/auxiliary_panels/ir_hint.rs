//! BMS-IR に未ログインのときの「IR に接続する」案内（選曲・リザルト）。
//!
//! 画面の右下に出す小さな欄で、モーダルではない。キーボード・コントローラーの入力は受けず、
//! 閉じるか設定を開いたら、この起動中は出さない。

use super::*;

#[derive(Debug, Default)]
pub(crate) struct IrConnectHint {
    dismissed: bool,
    /// 直前のフレームで描いた範囲。上のクリックを曲一覧へ渡さないために使う。
    rect: Option<egui::Rect>,
}

impl IrConnectHint {
    pub(in crate::ui) fn wanted(&self, profile: &ProfileConfig) -> bool {
        !self.dismissed && profile.ui.ir_connect_hint && profile.ir.bms_ir_account_name().is_none()
    }

    pub(in crate::ui) fn hide(&mut self) {
        self.rect = None;
    }

    pub(in crate::ui) fn contains(&self, pos: Option<egui::Pos2>) -> bool {
        self.rect.zip(pos).is_some_and(|(rect, pos)| rect.contains(pos))
    }

    /// 案内を描く。「IR に接続する」を押したら true。
    pub(in crate::ui) fn show(&mut self, ctx: &egui::Context, text: Localizer) -> bool {
        let mut open = false;
        let area = egui::Area::new(egui::Id::new("ir_connect_hint"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -8.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr!(text, "ir-connect-hint-message"));
                        let connect = ui.button(tr!(text, "ir-connect-hint-button"));
                        let close =
                            ui.button("×").on_hover_text(tr!(text, "ir-connect-hint-close"));
                        // Tab や Enter は選曲の操作。フォーカスを持たず、クリックだけで押せる。
                        connect.surrender_focus();
                        close.surrender_focus();
                        open = connect.clicked();
                        self.dismissed |= open || close.clicked();
                    });
                });
            });
        self.rect = (!self.dismissed).then_some(area.response.rect);
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        ctx: &egui::Context,
        hint: &mut IrConnectHint,
        events: Vec<egui::Event>,
    ) -> (bool, egui::FullOutput) {
        let mut open = false;
        let output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            },
            |ui| open = hint.show(ui.ctx(), Localizer::new(AppLocale::En)),
        );
        (open, output)
    }

    fn click(ctx: &egui::Context, hint: &mut IrConnectHint, label: &str) -> bool {
        let _ = run(ctx, hint, Vec::new());
        let (_, output) = run(ctx, hint, Vec::new());
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{label} was not drawn"));
        assert!(hint.contains(Some(pos)), "clicks on the hint must not reach the song list");
        let mut open = false;
        let _ = run(ctx, hint, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            open |= run(ctx, hint, vec![button]).0;
        }
        open
    }

    #[test]
    fn the_hint_is_only_for_a_signed_out_profile_that_keeps_it_on() {
        let hint = IrConnectHint::default();
        let mut profile = ProfileConfig::new_default("test", "Test", 1);
        assert!(hint.wanted(&profile));
        profile.ui.ir_connect_hint = false;
        assert!(!hint.wanted(&profile));
        profile.ui.ir_connect_hint = true;
        let provider = &mut profile.ir.providers[0];
        provider.provider_key = crate::ir::bms_ir::BMS_IR_PROVIDER.to_string();
        provider.account_id = "player".to_string();
        assert!(!hint.wanted(&profile));
    }

    #[test]
    fn closing_or_connecting_hides_the_hint_until_restart() {
        let profile = ProfileConfig::new_default("test", "Test", 1);
        let text = Localizer::new(AppLocale::En);
        let ctx = egui::Context::default();
        let mut hint = IrConnectHint::default();
        assert!(!click(&ctx, &mut hint, "×"));
        assert!(!hint.wanted(&profile));

        let ctx = egui::Context::default();
        let mut hint = IrConnectHint::default();
        assert!(click(&ctx, &mut hint, &tr!(text, "ir-connect-hint-button")));
        assert!(!hint.wanted(&profile));
    }

    #[test]
    fn keyboard_focus_keys_do_not_press_the_hint() {
        let ctx = egui::Context::default();
        let mut hint = IrConnectHint::default();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = run(&ctx, &mut hint, Vec::new());
        for events in [egui::Key::Tab, egui::Key::Enter, egui::Key::Tab, egui::Key::Space] {
            assert!(!run(&ctx, &mut hint, vec![key(events)]).0);
        }
        assert!(hint.wanted(&ProfileConfig::new_default("test", "Test", 1)));
    }
}
