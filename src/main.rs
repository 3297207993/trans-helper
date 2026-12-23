//! trans-helper 桌面端：一个基于 egui 的简单翻译界面。

use std::sync::{Arc, mpsc};

use eframe::egui;
use trans_helper::{GoogleClients5, Lang, Translator};

const TITLE: &str = "trans-helper";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([720.0, 560.0])
            .with_min_inner_size([480.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// 界面当前所处的状态。
enum Status {
    Idle,
    Translating,
    Failed(String),
}

struct App {
    translator: Arc<dyn Translator>,
    runtime: tokio::runtime::Runtime,
    input: String,
    output: String,
    source: Option<Lang>,
    target: Lang,
    status: Status,
    /// 正在等待的后台翻译结果。
    pending: Option<mpsc::Receiver<Result<String, String>>>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_cjk_font(&cc.egui_ctx);
        Self {
            translator: Arc::new(GoogleClients5::default()),
            runtime: tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败"),
            input: String::new(),
            output: String::new(),
            source: None,
            target: Lang::ZhHans,
            status: Status::Idle,
            pending: None,
        }
    }

    fn is_translating(&self) -> bool {
        matches!(self.status, Status::Translating)
    }

    /// 在后台发起一次翻译，结果通过通道送回界面线程。
    fn request_translate(&mut self, ctx: &egui::Context) {
        if self.is_translating() || self.input.trim().is_empty() {
            return;
        }
        let text = self.input.clone();
        let (source, target) = (self.source, self.target);
        let translator = Arc::clone(&self.translator);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();

        self.runtime.spawn(async move {
            let result = translator
                .translate(&text, source, target)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
            // 唤醒界面线程去读取结果
            ctx.request_repaint();
        });

        self.pending = Some(rx);
        self.status = Status::Translating;
    }

    /// 收取后台翻译结果（非阻塞）。
    fn poll_translation(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(translated)) => {
                self.pending = None;
                self.output = translated;
                self.status = Status::Idle;
            }
            Ok(Err(err)) => {
                self.pending = None;
                self.status = Status::Failed(err);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.status = Status::Failed("翻译任务意外中断".to_owned());
            }
        }
    }

    /// 交换源/目标语言，并把当前译文挪到输入框。
    fn swap_languages(&mut self) {
        let old_source = self.source;
        self.source = Some(self.target);
        self.target = match old_source {
            Some(lang) if lang != self.target => lang,
            _ => {
                if self.target == Lang::ZhHans {
                    Lang::En
                } else {
                    Lang::ZhHans
                }
            }
        };
        if !self.output.is_empty() {
            self.input = std::mem::take(&mut self.output);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let busy = self.is_translating();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("source_lang")
                .width(120.0)
                .selected_text(self.source.map_or("自动检测", lang_label))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.source, None, "自动检测");
                    for &lang in Lang::ALL {
                        ui.selectable_value(&mut self.source, Some(lang), lang_label(lang));
                    }
                });

            if ui
                .add_enabled(!busy, egui::Button::new("⇄"))
                .on_hover_text("交换语言")
                .clicked()
            {
                self.swap_languages();
            }

            egui::ComboBox::from_id_salt("target_lang")
                .width(120.0)
                .selected_text(lang_label(self.target))
                .show_ui(ui, |ui| {
                    for &lang in Lang::ALL {
                        ui.selectable_value(&mut self.target, lang, lang_label(lang));
                    }
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_translate = !busy && !self.input.trim().is_empty();
                let label = if busy { "翻译中…" } else { "翻译" };
                if ui
                    .add_enabled(can_translate, egui::Button::new(label))
                    .on_hover_text("Ctrl + Enter")
                    .clicked()
                {
                    self.request_translate(ctx);
                }
                if busy {
                    ui.spinner();
                }
            });
        });
    }

    fn editor_panes(&mut self, ui: &mut egui::Ui) {
        // 上方工具栏约 32px，下方状态栏约 24px，其余高度平分给原文和译文
        let pane_height = ((ui.available_height() - 56.0) / 2.0).max(80.0);
        let width = ui.available_width();

        ui.label(egui::RichText::new("原文").weak());
        ui.add_sized(
            [width, pane_height],
            egui::TextEdit::multiline(&mut self.input)
                .hint_text("输入要翻译的文字…")
                .desired_width(f32::INFINITY),
        );

        ui.add_space(8.0);

        ui.label(egui::RichText::new("译文").weak());
        // 以只读方式传入译文：可选中、可复制，但不能编辑
        ui.add_sized(
            [width, pane_height],
            egui::TextEdit::multiline(&mut self.output.as_str()).desired_width(f32::INFINITY),
        );
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        match &self.status {
            Status::Failed(err) => {
                let color = ui.visuals().error_fg_color;
                ui.add(egui::Label::new(egui::RichText::new(err).color(color)).wrap());
            }
            Status::Translating => {
                ui.label(egui::RichText::new("翻译中…").weak());
            }
            Status::Idle => {
                ui.label(egui::RichText::new("Ctrl + Enter 快速翻译").weak());
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_translation();
        let ctx = ui.ctx().clone();

        // Ctrl + Enter 触发翻译（先于输入框处理，避免同时插入换行）
        let shortcut = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        if shortcut {
            self.request_translate(&ctx);
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui, &ctx);
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            self.editor_panes(ui);
            ui.add_space(6.0);
            self.status_bar(ui);
        });
    }
}

/// 语言的界面显示名。
fn lang_label(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhHans => "简体中文",
        Lang::ZhHant => "繁体中文",
        Lang::En => "英语",
        Lang::Ja => "日语",
        Lang::Ko => "韩语",
        Lang::Fr => "法语",
        Lang::De => "德语",
        Lang::Es => "西班牙语",
        Lang::Ru => "俄语",
        Lang::Pt => "葡萄牙语",
        Lang::It => "意大利语",
        Lang::Ar => "阿拉伯语",
        Lang::Th => "泰语",
        Lang::Vi => "越南语",
        Lang::Id => "印尼语",
        Lang::Nl => "荷兰语",
        Lang::Pl => "波兰语",
        Lang::Tr => "土耳其语",
    }
}

/// egui 默认字体不含中文，启动时从系统里找一个中文字体装上。
fn install_cjk_font(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        // Windows
        "C:/Windows/Fonts/msyh.ttc",   // 微软雅黑
        "C:/Windows/Fonts/msyh.ttf",
        "C:/Windows/Fonts/simhei.ttf", // 黑体
        "C:/Windows/Fonts/simsun.ttc", // 宋体
        // macOS
        "/System/Library/Fonts/PingFang.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ];

    let Some(bytes) = CANDIDATES.iter().find_map(|path| std::fs::read(path).ok()) else {
        eprintln!("警告：未找到可用的中文字体，界面中的中文可能显示为方块");
        return;
    };

    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
    // 正文优先用中文字体；等宽字体里作为后备追加
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "cjk".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("cjk".to_owned());
    ctx.set_fonts(fonts);
}
