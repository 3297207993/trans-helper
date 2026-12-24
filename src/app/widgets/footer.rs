//! 底部状态栏：左侧状态指示与提示文字，右侧键盘快捷键提示。

use std::sync::Arc;

use eframe::egui::{
    self, Align, FontId, Galley, Layout, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::app::theme::{Palette, bold_family};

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
    let key_pad = 12.0;
    let gap = 5.0;
    let total = ctrl.size().x
        + key_pad
        + gap
        + plus.size().x
        + gap
        + enter.size().x
        + key_pad
        + 8.0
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
    let pad = 12.0;
    let rect = Rect::from_min_size(pos2(x, cy - 9.5), vec2(galley.size().x + pad, 19.0));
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
    let gap = 5.0;
    let mut x = right_center.x - hint.total;
    let y = right_center.y;
    x = paint_keycap(painter, x, y, hint.ctrl.clone(), p) + gap;
    painter.galley(
        pos2(x, y - hint.plus.size().y * 0.5),
        hint.plus.clone(),
        p.muted,
    );
    x += hint.plus.size().x + gap;
    x = paint_keycap(painter, x, y, hint.enter.clone(), p) + 8.0;
    painter.galley(
        pos2(x, y - hint.label.size().y * 0.5),
        hint.label.clone(),
        p.muted,
    );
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

    if busy {
        left_ui.add(egui::Spinner::new().size(13.0).color(p.accent_text));
    } else {
        let (dot_rect, _) = left_ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        let color = match tone {
            Tone::Neutral => p.muted,
            Tone::Active => p.accent,
            Tone::Success => p.success,
            Tone::Danger => p.danger,
        };
        left_ui
            .painter()
            .circle_filled(dot_rect.center(), 3.2, color);
    }

    let color = match tone {
        Tone::Neutral => p.muted,
        Tone::Active => p.ink_soft,
        Tone::Success => p.ink_soft,
        Tone::Danger => p.danger,
    };
    let label = egui::Label::new(egui::RichText::new(text).size(12.5).color(color))
        .truncate()
        .show_tooltip_when_elided(true);
    left_ui.add(label);
}
