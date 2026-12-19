use crate::app::{ExportKind, TikLoadApp, page_header, scroll_page};
use crate::i18n::{self, t, t_seq};
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{self, Align, CornerRadius, Id, Layout, Margin, Ui, vec2};
use egui_phosphor::regular as ic;
use tokload_core::{AutoUpdateMode, Language, Quality, ThemeMode, ToastLevel};

impl TikLoadApp {
    pub(crate) fn page_settings(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-settings", |ui| {
            let dirty = self.settings_ui.dirty;
            page_header(
                ui,
                p,
                t("Настройки"),
                t("Загрузки, язык, сеть и инструменты."),
                |ui| {
                    if dirty {
                        badge(
                            ui,
                            p,
                            t("Есть несохранённые изменения"),
                            p.warning_soft,
                            p.warning,
                            Some(ic::INFO),
                        );
                    }
                    if Btn::new(t("Сохранить"))
                        .icon(ic::CHECK)
                        .kind(BtnKind::Primary)
                        .height(38.0)
                        .enabled(dirty)
                        .show(ui, p)
                        .clicked()
                    {
                        self.save_settings();
                    }
                },
            );

            let gap = 18.0;
            let col_w = ((ui.available_width() - gap) / 2.0).floor().max(360.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    self.settings_left(ui, p, col_w);
                });
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    self.settings_right(ui, p, col_w);
                });
            });

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.label(rich(
                    "TikLoad 0.1.0 · Rust · Windows · macOS · Linux",
                    11.5,
                    Weight::Medium,
                    p.text3,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if Btn::new(t("Сохранить настройки"))
                        .icon(ic::CHECK)
                        .kind(BtnKind::Primary)
                        .height(40.0)
                        .enabled(dirty)
                        .show(ui, p)
                        .clicked()
                    {
                        self.save_settings();
                    }
                    if Btn::new(t("Сбросить изменения"))
                        .icon(ic::ARROW_COUNTER_CLOCKWISE)
                        .kind(BtnKind::Secondary)
                        .height(40.0)
                        .enabled(dirty)
                        .show(ui, p)
                        .clicked()
                    {
                        self.settings_ui.draft = self.engine.settings();
                        self.settings_ui.dirty = false;
                    }
                });
            });
        });
    }

    fn settings_left(&mut self, ui: &mut Ui, p: &Palette, col_w: f32) {
        // ---- Language & theme ---------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.314);
            section_title(ui, p, ic::GLOBE, t("Язык и тема"));
            ui.add_space(10.0);
            let current_lang = self.engine.settings().language;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for lang in Language::ALL {
                    if choice_chip(ui, p, lang.native_name(), current_lang == lang, None).clicked()
                    {
                        self.set_language(lang);
                    }
                }
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let current = self.engine.settings().theme;
                if choice_chip(
                    ui,
                    p,
                    t("Светлая"),
                    current == ThemeMode::Light,
                    Some(ic::SUN),
                )
                .clicked()
                {
                    self.set_theme(ThemeMode::Light);
                }
                if choice_chip(
                    ui,
                    p,
                    t("Тёмная"),
                    current == ThemeMode::Dark,
                    Some(ic::MOON),
                )
                .clicked()
                {
                    self.set_theme(ThemeMode::Dark);
                }
            });
        });
        ui.add_space(14.0);

        // ---- Output folder -------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.0);
            section_title(ui, p, ic::FOLDER, t("Папка загрузок"));
            ui.add_space(10.0);
            let path_text = self
                .settings_ui
                .draft
                .output_dir
                .to_string_lossy()
                .to_string();
            egui::Frame::new()
                .fill(p.surface2)
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin {
                    left: 12,
                    right: 12,
                    top: 9,
                    bottom: 9,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(rich(&path_text, 12.3, Weight::Medium, p.text)).truncate(),
                    );
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if Btn::new(t("Изменить…"))
                    .icon(ic::FOLDER_OPEN)
                    .kind(BtnKind::Secondary)
                    .height(34.0)
                    .font_size(12.5)
                    .show(ui, p)
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title(t("Выберите папку для загрузок"))
                        .pick_folder()
                    {
                        self.settings_ui.draft.output_dir = dir;
                        self.settings_ui.dirty = true;
                    }
                }
                if Btn::new(t("Открыть папку"))
                    .icon(ic::ARROW_SQUARE_OUT)
                    .kind(BtnKind::Ghost)
                    .height(34.0)
                    .font_size(12.5)
                    .show(ui, p)
                    .clicked()
                {
                    let dir = self.engine.settings().output_dir;
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(err) = open::that(&dir) {
                        self.toast(
                            ToastLevel::Error,
                            format!("{}: {err}", t("Не удалось открыть папку")),
                        );
                    }
                }
            });
        });
        ui.add_space(14.0);

        // ---- Downloads -----------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.0);
            section_title(ui, p, ic::DOWNLOAD_SIMPLE, t("Загрузки"));
            ui.add_space(10.0);
            ui.label(rich(t("Качество видео"), 13.0, Weight::Medium, p.text));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for q in [
                    Quality::Best,
                    Quality::P1080,
                    Quality::P720,
                    Quality::P480,
                    Quality::P360,
                ] {
                    if choice_chip(
                        ui,
                        p,
                        i18n::quality_label(q),
                        self.settings_ui.draft.quality == q,
                        None,
                    )
                    .clicked()
                    {
                        self.settings_ui.draft.quality = q;
                        self.settings_ui.dirty = true;
                    }
                }
            });
            ui.add_space(12.0);
            h_line(ui, p);
            ui.add_space(8.0);

            let mut workers = self.settings_ui.draft.concurrent_workers as u32;
            row_label(
                ui,
                p,
                t("Одновременно скачиваемых видео"),
                None,
                |ui| {
                    if stepper_u32(ui, p, Id::new("workers"), &mut workers, 1, 16, 1, "") {
                        self.settings_ui.draft.concurrent_workers = workers as u8;
                        self.settings_ui.dirty = true;
                    }
                },
            );
            let mut retries = self.settings_ui.draft.max_retries;
            row_label(
                ui,
                p,
                t("Повторных попыток при ошибке"),
                None,
                |ui| {
                    if stepper_u32(ui, p, Id::new("retries"), &mut retries, 1, 10, 1, "") {
                        self.settings_ui.draft.max_retries = retries;
                        self.settings_ui.dirty = true;
                    }
                },
            );
            let mut batch = self.settings_ui.draft.batch_size.clamp(100, 10_000) as u32;
            row_label(ui, p, t("Размер пакета"), None, |ui| {
                if stepper_u32(ui, p, Id::new("batch"), &mut batch, 100, 10_000, 100, "") {
                    self.settings_ui.draft.batch_size = batch as i64;
                    self.settings_ui.dirty = true;
                }
            });
            ui.add_space(8.0);
            let mut changed = false;
            changed |= toggle(
                ui,
                p,
                &mut self.settings_ui.draft.save_covers,
                t("Сохранять обложки"),
                None,
                true,
            )
            .changed();
            changed |= toggle(
                ui,
                p,
                &mut self.settings_ui.draft.save_captions,
                t("Сохранять описания и субтитры"),
                None,
                true,
            )
            .changed();
            changed |= toggle(
                ui,
                p,
                &mut self.settings_ui.draft.save_metadata_json,
                t("Оставлять info.json"),
                None,
                true,
            )
            .changed();
            changed |= toggle(
                ui,
                p,
                &mut self.settings_ui.draft.skip_existing,
                t("Пропускать уже скачанные файлы"),
                None,
                true,
            )
            .changed();
            changed |= toggle(
                ui,
                p,
                &mut self.settings_ui.draft.auto_remove_watermark,
                t("Убирать водяной знак сразу"),
                None,
                true,
            )
            .changed();
            if changed {
                self.settings_ui.dirty = true;
            }
        });
        ui.add_space(14.0);

        // ---- Auto update ---------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.0);
            section_title(ui, p, ic::ARROWS_CLOCKWISE, t("Автообновление"));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for mode in [
                    AutoUpdateMode::Disabled,
                    AutoUpdateMode::Pinned,
                    AutoUpdateMode::All,
                ] {
                    if choice_chip(
                        ui,
                        p,
                        i18n::auto_update_label(mode),
                        self.settings_ui.draft.auto_update == mode,
                        None,
                    )
                    .clicked()
                    {
                        self.settings_ui.draft.auto_update = mode;
                        self.settings_ui.dirty = true;
                    }
                }
            });
            ui.add_space(12.0);
            row_label(ui, p, t("Период проверки"), None, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for hours in [6u32, 12, 24, 48, 72] {
                        let label = t_seq("{} ч", &[&hours.to_string()]);
                        if choice_chip(
                            ui,
                            p,
                            &label,
                            self.settings_ui.draft.auto_update_interval_hours == hours,
                            Some(ic::CLOCK),
                        )
                        .clicked()
                        {
                            self.settings_ui.draft.auto_update_interval_hours = hours;
                            self.settings_ui.dirty = true;
                        }
                    }
                });
            });
        });
        ui.add_space(14.0);
    }

    fn settings_right(&mut self, ui: &mut Ui, p: &Palette, col_w: f32) {
        // ---- Network -------------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.0);
            section_title(ui, p, ic::GLOBE, t("Сеть и доступ"));
            ui.add_space(10.0);
            ui.label(rich(
                t("Прокси (необязательно)"),
                13.0,
                Weight::Medium,
                p.text,
            ));
            ui.add_space(6.0);
            let mut proxy = self.settings_ui.draft.proxy.clone().unwrap_or_default();
            if text_field(
                ui,
                p,
                Id::new("set-proxy"),
                &mut proxy,
                "socks5://127.0.0.1:1080",
                Some(ic::GLOBE),
                None,
                38.0,
            )
            .changed()
            {
                self.settings_ui.draft.proxy = if proxy.trim().is_empty() {
                    None
                } else {
                    Some(proxy.trim().to_string())
                };
                self.settings_ui.dirty = true;
            }
            ui.add_space(12.0);
            h_line(ui, p);
            ui.add_space(10.18);

            let browsers = [
                "chrome", "chromium", "edge", "brave", "firefox", "safari", "opera", "vivaldi",
            ];
            let current_browser = self
                .settings_ui
                .draft
                .cookies_browser
                .clone()
                .unwrap_or_default();
            let selected_label = if current_browser.is_empty() {
                t("Не использовать").to_string()
            } else {
                current_browser.clone()
            };
            row_label(ui, p, t("Cookies из браузера"), None, |ui| {
                egui::ComboBox::from_id_salt("cookies-browser-combo")
                    .selected_text(rich(selected_label.clone(), 12.8, Weight::Medium, p.text))
                    .width(166.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                current_browser.is_empty(),
                                rich(t("Не использовать"), 13.0, Weight::Regular, p.text),
                            )
                            .clicked()
                        {
                            self.settings_ui.draft.cookies_browser = None;
                            self.settings_ui.dirty = true;
                        }
                        for name in browsers {
                            let selected = current_browser == name;
                            if ui
                                .selectable_label(
                                    selected,
                                    rich(name, 13.0, Weight::Regular, p.text),
                                )
                                .clicked()
                            {
                                self.settings_ui.draft.cookies_browser = Some(name.to_string());
                                self.settings_ui.dirty = true;
                            }
                        }
                    });
            });
            ui.add_space(8.0);
            ui.label(rich(t("Файл cookies.txt"), 13.0, Weight::Medium, p.text));
            ui.add_space(6.0);
            let mut cookies_file = self
                .settings_ui
                .draft
                .cookies_file
                .clone()
                .unwrap_or_default();
            ui.horizontal(|ui| {
                let btn_w = 104.0;
                let field_w = (ui.available_width() - btn_w - 8.0).max(100.0);
                if text_field(
                    ui,
                    p,
                    Id::new("set-cookies-file"),
                    &mut cookies_file,
                    "cookies.txt",
                    Some(ic::FILE_TEXT),
                    Some(field_w),
                    38.0,
                )
                .changed()
                {
                    self.settings_ui.draft.cookies_file = if cookies_file.trim().is_empty() {
                        None
                    } else {
                        Some(cookies_file.trim().to_string())
                    };
                    self.settings_ui.dirty = true;
                }
                if Btn::new(t("Выбрать…"))
                    .kind(BtnKind::Secondary)
                    .height(38.0)
                    .width(btn_w)
                    .font_size(12.5)
                    .show(ui, p)
                    .clicked()
                {
                    if let Some(file) = rfd::FileDialog::new()
                        .set_title("cookies.txt")
                        .add_filter("cookies.txt", &["txt"])
                        .pick_file()
                    {
                        self.settings_ui.draft.cookies_file =
                            Some(file.to_string_lossy().to_string());
                        self.settings_ui.dirty = true;
                    }
                }
            });
            if self.settings_ui.draft.cookies_file.is_some() {
                if Btn::new(t("Очистить файл cookies"))
                    .icon(ic::X)
                    .kind(BtnKind::Link)
                    .height(24.0)
                    .font_size(12.0)
                    .show(ui, p)
                    .clicked()
                {
                    self.settings_ui.draft.cookies_file = None;
                    self.settings_ui.dirty = true;
                }
            }
        });
        ui.add_space(14.0);

        // ---- Tools ---------------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.0);
            section_title(ui, p, ic::WRENCH, t("Инструменты"));
            ui.add_space(10.0);
            let ytdlp_found = self.settings_ui.ytdlp_version.is_some();
            let ffmpeg_found = self.settings_ui.ffmpeg_version.is_some();
            let ytdlp_busy = self.settings_ui.installing_ytdlp;
            let ffmpeg_busy = self.settings_ui.installing_ffmpeg;
            let busy = ytdlp_busy || ffmpeg_busy;
            if !ytdlp_found || !ffmpeg_found {
                let width = ui.available_width();
                if Btn::new(if busy {
                    t("Устанавливаю…")
                } else {
                    t("Установить недостающие")
                })
                .icon(ic::DOWNLOAD_SIMPLE)
                .kind(BtnKind::Primary)
                .height(38.0)
                .width(width)
                .font_size(13.0)
                .enabled(!busy)
                .show(ui, p)
                .clicked()
                {
                    self.install_missing_tools();
                }
                ui.add_space(10.0);
                h_line(ui, p);
                ui.add_space(10.0);
            }
            tool_status(ui, p, "yt-dlp", self.settings_ui.ytdlp_version.as_deref());
            ui.add_space(7.0);
            if Btn::new(if ytdlp_busy {
                t("Устанавливаю…")
            } else {
                t("Установить / обновить")
            })
            .icon(ic::ARROW_CLOCKWISE)
            .kind(BtnKind::Secondary)
            .height(34.0)
            .font_size(12.4)
            .enabled(!ytdlp_busy)
            .show(ui, p)
            .clicked()
            {
                self.install_ytdlp_tool();
            }
            ui.add_space(10.0);
            h_line(ui, p);
            ui.add_space(10.0);
            tool_status(ui, p, "FFmpeg", self.settings_ui.ffmpeg_version.as_deref());
            ui.add_space(7.0);
            if Btn::new(if ffmpeg_busy {
                t("Устанавливаю…")
            } else {
                t("Установить / обновить")
            })
            .icon(ic::ARROW_CLOCKWISE)
            .kind(BtnKind::Secondary)
            .height(34.0)
            .font_size(12.4)
            .enabled(!ffmpeg_busy)
            .show(ui, p)
            .clicked()
            {
                self.install_ffmpeg_tool();
            }
            ui.add_space(12.0);
            ui.label(rich(t("Путь к yt-dlp"), 12.5, Weight::Medium, p.text2));
            ui.add_space(5.0);
            let mut ytdlp_path = self
                .settings_ui
                .draft
                .ytdlp_path
                .clone()
                .unwrap_or_default();
            if text_field(
                ui,
                p,
                Id::new("set-ytdlp-path"),
                &mut ytdlp_path,
                "/usr/local/bin/yt-dlp",
                Some(ic::LINK),
                None,
                36.0,
            )
            .changed()
            {
                self.settings_ui.draft.ytdlp_path = if ytdlp_path.trim().is_empty() {
                    None
                } else {
                    Some(ytdlp_path.trim().to_string())
                };
                self.settings_ui.dirty = true;
            }
            ui.add_space(9.0);
            ui.label(rich(t("Путь к ffmpeg"), 12.5, Weight::Medium, p.text2));
            ui.add_space(5.0);
            let mut ffmpeg_path = self
                .settings_ui
                .draft
                .ffmpeg_path
                .clone()
                .unwrap_or_default();
            if text_field(
                ui,
                p,
                Id::new("set-ffmpeg-path"),
                &mut ffmpeg_path,
                "/opt/homebrew/bin/ffmpeg",
                Some(ic::LINK),
                None,
                36.0,
            )
            .changed()
            {
                self.settings_ui.draft.ffmpeg_path = if ffmpeg_path.trim().is_empty() {
                    None
                } else {
                    Some(ffmpeg_path.trim().to_string())
                };
                self.settings_ui.dirty = true;
            }
        });
        ui.add_space(14.0);

        // ---- Data ----------------------------------------------------------
        card_frame(p).show(ui, |ui| {
            ui.set_width(col_w - 42.304);
            section_title(ui, p, ic::DATABASE, t("Данные"));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
                if Btn::new(t("Подписки JSON"))
                    .icon(ic::FILE_CODE)
                    .kind(BtnKind::Secondary)
                    .height(34.0)
                    .font_size(12.4)
                    .show(ui, p)
                    .clicked()
                {
                    self.export_action(ExportKind::SubscriptionsJson);
                }
                if Btn::new(t("Подписки CSV"))
                    .icon(ic::FILE_CSV)
                    .kind(BtnKind::Secondary)
                    .height(34.0)
                    .font_size(12.4)
                    .show(ui, p)
                    .clicked()
                {
                    self.export_action(ExportKind::SubscriptionsCsv);
                }
                if Btn::new(t("Библиотека CSV"))
                    .icon(ic::TABLE)
                    .kind(BtnKind::Secondary)
                    .height(34.0)
                    .font_size(12.4)
                    .show(ui, p)
                    .clicked()
                {
                    self.export_action(ExportKind::LibraryCsv);
                }
                if Btn::new(t("Резервная копия"))
                    .icon(ic::ARCHIVE)
                    .kind(BtnKind::Secondary)
                    .height(34.0)
                    .font_size(12.4)
                    .show(ui, p)
                    .clicked()
                {
                    self.export_action(ExportKind::Backup);
                }
            });
            ui.add_space(10.0);
            ui.add(
                egui::Label::new(rich(
                    t_seq(
                        "Данные: {}",
                        &[&self.engine.paths.data_dir.display().to_string()],
                    ),
                    11.6,
                    Weight::Regular,
                    p.text3,
                ))
                .truncate(),
            );
        });
        ui.add_space(14.0);
    }
}

fn section_title(ui: &mut Ui, p: &Palette, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(icon_rich(icon, 17.0, p.accent));
        ui.label(rich(title, 15.8, Weight::DisplaySemiBold, p.text));
    });
}

fn tool_status(ui: &mut Ui, p: &Palette, name: &str, located_path: Option<&str>) {
    let found = located_path.is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if found {
            badge(ui, p, "✓", p.success_soft, p.success, None);
        } else {
            badge(ui, p, "!", p.warning_soft, p.warning, None);
        }
        ui.label(rich(name, 13.5, Weight::SemiBold, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(path) = located_path {
                ui.add(
                    egui::Label::new(rich(
                        truncate_text(path, 40),
                        11.2,
                        Weight::Regular,
                        p.text3,
                    ))
                    .truncate(),
                );
            } else {
                ui.label(rich(t("не найден"), 11.8, Weight::Medium, p.warning));
            }
        });
    });
}
