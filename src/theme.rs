//! 界面主题：调色板、字体与 egui 全局样式。
//!
//! 视觉方向是「冷调纸面」：浅色模式以雾蓝灰作底、纯白卡片承载内容，
//! 深色模式以深靛蓝作底、钴蓝提亮；两种模式共用同一套语义色名。

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Theme, ThemePreference, Visuals, style::ScrollStyle, style::Selection,
    style::WidgetVisuals,
};

/// 加粗字体的自定义字体族名（拉丁与中文都走粗体字重）。
pub const BOLD_FAMILY: &str = "bold";

pub fn bold_family() -> FontFamily {
    FontFamily::Name(Arc::from(BOLD_FAMILY))
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

/// 一套完整的语义调色板。
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// 窗口底色
    pub canvas: Color32,
    /// 卡片、弹层等主要表面
    pub surface: Color32,
    /// 卡片内的浅色分区、键帽、次级按钮底色
    pub surface_alt: Color32,
    /// 悬停时的浅色底
    pub surface_hover: Color32,
    /// 细分割线 / 卡片描边
    pub border: Color32,
    /// 弹层描边等需要更明确边界的描边
    pub border_strong: Color32,
    /// 正文
    pub ink: Color32,
    /// 次级正文
    pub ink_soft: Color32,
    /// 辅助说明文字
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_press: Color32,
    /// 强调色的浅底（选中态、图标底、译文空态）
    pub accent_soft: Color32,
    /// 浅底上可读的强调色文字
    pub accent_text: Color32,
    /// 强调色底上的文字
    pub on_accent: Color32,
    pub success: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    /// 卡片投影
    pub card_shadow: Color32,
    /// 弹层投影
    pub popup_shadow: Color32,
    /// 强调按钮 / 交换按钮的彩色投影
    pub accent_shadow: Color32,
    /// 文本选区底色
    pub selection: Color32,
}

impl Palette {
    pub const LIGHT: Self = Self {
        dark: false,
        canvas: rgb(0xEDF1F8),
        surface: rgb(0xFFFFFF),
        surface_alt: rgb(0xF4F7FC),
        surface_hover: rgb(0xEAF0FA),
        border: rgb(0xDFE6F1),
        border_strong: rgb(0xC7D2E6),
        ink: rgb(0x17223A),
        ink_soft: rgb(0x3F4D69),
        muted: rgb(0x6E7C96),
        accent: rgb(0x3658E8),
        accent_hover: rgb(0x2C4BD2),
        accent_press: rgb(0x233EB4),
        accent_soft: rgb(0xE8EDFF),
        accent_text: rgb(0x2C4BD2),
        on_accent: rgb(0xFFFFFF),
        success: rgb(0x0E9F7A),
        danger: rgb(0xCF3F3F),
        danger_soft: rgb(0xFBECEC),
        card_shadow: rgba(0x17223A, 0x16),
        popup_shadow: rgba(0x17223A, 0x2E),
        accent_shadow: rgba(0x3658E8, 0x4C),
        selection: rgba(0x3658E8, 0x3C),
    };

    pub const DARK: Self = Self {
        dark: true,
        canvas: rgb(0x0B1120),
        surface: rgb(0x121A2D),
        surface_alt: rgb(0x1A243B),
        surface_hover: rgb(0x202C49),
        border: rgb(0x243150),
        border_strong: rgb(0x34466C),
        ink: rgb(0xEEF2FC),
        ink_soft: rgb(0xC4CEE3),
        muted: rgb(0x8795B2),
        accent: rgb(0x5273FF),
        accent_hover: rgb(0x6B88FF),
        accent_press: rgb(0x4261E0),
        accent_soft: rgb(0x1C2A55),
        accent_text: rgb(0x9EB2FF),
        on_accent: rgb(0xFFFFFF),
        success: rgb(0x35D0A5),
        danger: rgb(0xFF7E7E),
        danger_soft: rgb(0x3B1E26),
        card_shadow: rgba(0x000000, 0x60),
        popup_shadow: rgba(0x000000, 0x90),
        accent_shadow: rgba(0x2840C8, 0x60),
        selection: rgba(0x5273FF, 0x60),
    };

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::DARK } else { Self::LIGHT }
    }

    pub fn card_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: self.card_shadow,
        }
    }

    pub fn popup_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 10],
            blur: 26,
            spread: 0,
            color: self.popup_shadow,
        }
    }
}

/// 安装字体：正文用系统中文字体，另建一个粗体字族给标题和按钮使用。
pub fn install_fonts(ctx: &egui::Context) {
    const REGULAR_CANDIDATES: &[&str] = &[
        // Windows
        "C:/Windows/Fonts/msyh.ttc", // 微软雅黑
        "C:/Windows/Fonts/msyh.ttf",
        "C:/Windows/Fonts/simhei.ttf", // 黑体
        "C:/Windows/Fonts/simsun.ttc", // 宋体
        // macOS
        "/System/Library/Fonts/PingFang.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ];
    const BOLD_CANDIDATES: &[&str] = &[
        // Windows
        "C:/Windows/Fonts/msyhbd.ttc", // 微软雅黑 Bold
        "C:/Windows/Fonts/simhei.ttf",
        // macOS
        "/System/Library/Fonts/STHeiti Medium.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc",
    ];

    let mut fonts = FontDefinitions::default();

    let regular = REGULAR_CANDIDATES
        .iter()
        .find_map(|path| std::fs::read(path).ok());
    match regular {
        Some(bytes) => {
            fonts
                .font_data
                .insert("cjk".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
        }
        None => {
            eprintln!("警告：未找到可用的中文字体，界面中的中文可能显示为方块");
        }
    }

    let mut bold_stack = Vec::new();
    if let Some(bytes) = BOLD_CANDIDATES
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    {
        fonts
            .font_data
            .insert("cjk_bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        bold_stack.push("cjk_bold".to_owned());
    }
    // 粗体字族里缺失的字形回退到正文字族
    bold_stack.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(bold_family(), bold_stack);

    ctx.set_fonts(fonts);
}

/// 安装与主题无关的排版参数（间距、文字样式、滚动条等）。
pub fn install_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.5));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, bold_font(13.5));
        style
            .text_styles
            .insert(TextStyle::Heading, bold_font(21.0));

        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size = egui::vec2(36.0, 32.0);
        style.spacing.menu_margin = Margin::same(6);

        let mut scroll = ScrollStyle::floating();
        scroll.bar_width = 7.0;
        scroll.floating_width = 3.0;
        scroll.bar_inner_margin = 2.0;
        style.spacing.scroll = scroll;

        style.animation_time = 0.14;
    });
}

/// 按当前明暗模式应用调色板并切换 egui 内置控件的外观（用于文本编辑、弹层等）。
pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = Palette::for_mode(dark);
    let theme = if dark { Theme::Dark } else { Theme::Light };
    ctx.set_theme(match theme {
        Theme::Dark => ThemePreference::Dark,
        Theme::Light => ThemePreference::Light,
    });

    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.dark_mode = dark;
    v.override_text_color = Some(p.ink);
    v.weak_text_color = Some(p.muted);
    v.panel_fill = p.canvas;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    v.window_shadow = p.popup_shadow();
    v.popup_shadow = p.popup_shadow();
    v.extreme_bg_color = p.surface_alt;
    v.text_edit_bg_color = Some(Color32::TRANSPARENT);
    v.faint_bg_color = p.surface_alt;
    v.code_bg_color = p.surface_alt;
    v.error_fg_color = p.danger;
    v.warn_fg_color = p.accent;
    v.hyperlink_color = p.accent_text;
    v.selection = Selection {
        bg_fill: p.selection,
        stroke: Stroke::new(1.0, p.accent_text),
    };

    let radius = CornerRadius::same(10);
    v.widgets.noninteractive = WidgetVisuals {
        bg_fill: p.surface,
        weak_bg_fill: p.surface,
        bg_stroke: Stroke::new(1.0, p.border),
        fg_stroke: Stroke::new(1.0, p.ink),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.inactive = WidgetVisuals {
        bg_fill: p.surface_alt,
        weak_bg_fill: p.surface_alt,
        bg_stroke: Stroke::NONE,
        fg_stroke: Stroke::new(1.0, p.ink),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.hovered = WidgetVisuals {
        bg_fill: p.surface_hover,
        weak_bg_fill: p.surface_hover,
        bg_stroke: Stroke::new(1.0, p.border_strong),
        fg_stroke: Stroke::new(1.0, p.ink),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.active = WidgetVisuals {
        bg_fill: p.accent_soft,
        weak_bg_fill: p.accent_soft,
        bg_stroke: Stroke::new(1.0, p.accent),
        fg_stroke: Stroke::new(1.0, p.ink),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.open = WidgetVisuals {
        bg_fill: p.accent_soft,
        weak_bg_fill: p.accent_soft,
        bg_stroke: Stroke::new(1.0, p.accent),
        fg_stroke: Stroke::new(1.0, p.ink),
        corner_radius: radius,
        expansion: 0.0,
    };

    ctx.set_visuals_of(theme, v);
    // 弹层与滚动条跟随主题
    ctx.style_mut_of(theme, |style| {
        style.spacing.scroll = {
            let mut scroll = ScrollStyle::floating();
            scroll.bar_width = 7.0;
            scroll.floating_width = 3.0;
            scroll.bar_inner_margin = 2.0;
            scroll
        };
    });
}
