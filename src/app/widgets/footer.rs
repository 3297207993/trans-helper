//! 底部状态栏：左侧状态指示与提示文字，右侧键盘快捷键提示。

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, FontId, Galley, Layout, Painter, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};

use crate::app::theme::{Palette, bold_family};

/// 键帽左右内边距（测量与绘制共用）。
const KEY_PAD: f32 = 12.0;
/// 快捷键各元素之间的间距。
const HINT_GAP: f32 = 5.0;
/// 快捷键提示与动作文字之间的间距。
const LABEL_GAP: f32 = 8.0;
/// 键帽高度。
const KEYCAP_H: f32 = 19.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Active,
    Success,
    Danger,
}

struct ShortcutHint {
    ctrl: Arc<Galley>,
    plus: Arc<Galley>,
    enter: Arc<Galley>,
    label: Arc<Galley>,
    total: f32,
}

fn measure_shortcut_hint(ui: &Ui, p: &Palette) -> ShortcutHint {
    let painter = ui.painter();
    let key_font = FontId::new(10.5, bold_family());
    let label_font = FontId::proportional(11.5);
    let ctrl = painter.layout_no_wrap("Ctrl".to_owned(), key_font.clone(), p.ink_soft);
    let plus = painter.layout_no_wrap("+".to_owned(), label_font.clone(), p.muted);
    let enter = painter.layout_no_wrap("Enter".to_owned(), key_font, p.ink_soft);
    let label = painter.layout_no_wrap("翻译".to_owned(), label_font, p.muted);
    let total = ctrl.size().x
        + KEY_PAD
        + HINT_GAP
        + plus.size().x
        + HINT_GAP
        + enter.size().x
        + KEY_PAD
        + LABEL_GAP
        + label.size().x;
    ShortcutHint {
        ctrl,
        plus,
        enter,
        label,
        total,
    }
}

fn paint_keycap(painter: &Painter, x: f32, cy: f32, galley: Arc<Galley>, p: &Palette) -> f32 {
    let rect = Rect::from_min_size(
        pos2(x, cy - KEYCAP_H * 0.5),
        vec2(galley.size().x + KEY_PAD, KEYCAP_H),
    );
    painter.rect(
        rect,
        5.0,
        p.surface_alt,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            cy - galley.size().y * 0.5,
        ),
        galley,
        p.ink_soft,
    );
    rect.right()
}

fn paint_shortcut_hint(painter: &Painter, right_center: Pos2, hint: &ShortcutHint, p: &Palette) {
    let mut x = right_center.x - hint.total;
    let y = right_center.y;
    x = paint_keycap(painter, x, y, hint.ctrl.clone(), p) + HINT_GAP;
    painter.galley(
        pos2(x, y - hint.plus.size().y * 0.5),
        hint.plus.clone(),
        p.muted,
    );
    x += hint.plus.size().x + HINT_GAP;
    x = paint_keycap(painter, x, y, hint.enter.clone(), p) + LABEL_GAP;
    painter.galley(
        pos2(x, y - hint.label.size().y * 0.5),
        hint.label.clone(),
        p.muted,
    );
}

/// 状态色调对应的（指示点颜色, 文字颜色）。
fn tone_colors(tone: Tone, p: &Palette) -> (Color32, Color32) {
    match tone {
        Tone::Neutral => (p.muted, p.muted),
        Tone::Active => (p.accent, p.ink_soft),
        Tone::Success => (p.success, p.ink_soft),
        Tone::Danger => (p.danger, p.danger),
    }
}

/// 底部状态栏：左侧状态点/加载器与提示文字，右侧键盘快捷键提示。
pub fn footer(ui: &mut Ui, rect: Rect, p: &Palette, tone: Tone, text: &str, busy: bool) {
    let hint = measure_shortcut_hint(ui, p);
    let painter = ui.painter().clone();
    paint_shortcut_hint(&painter, pos2(rect.right(), rect.center().y), &hint, p);

    let left_width = (rect.width() - hint.total - 18.0).max(80.0);
    let left_rect = Rect::from_min_size(rect.min, vec2(left_width, rect.height()));
    let mut left_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("footer_left")
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left_ui.set_clip_rect(left_rect);
    left_ui.spacing_mut().item_spacing.x = 8.0;

    let (dot_color, text_color) = tone_colors(tone, p);
    if busy {
        left_ui.add(egui::Spinner::new().size(13.0).color(p.accent_text));
    } else {
        let (dot_rect, _) = left_ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        left_ui
            .painter()
            .circle_filled(dot_rect.center(), 3.2, dot_color);
    }

    let label = egui::Label::new(egui::RichText::new(text).size(12.5).color(text_color))
        .truncate()
        .show_tooltip_when_elided(true);
    left_ui.add(label);
}
