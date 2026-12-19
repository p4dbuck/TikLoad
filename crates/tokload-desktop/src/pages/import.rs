use crate::app::{Page, TikLoadApp, page_header, scroll_page};
use crate::i18n;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, Sense, Ui, pos2, vec2,
};
use egui_phosphor::regular as ic;
use tokload_core::{
    ImportHistoryEntry, ImportPreview, ImportSourceKind, ImportSummary, LegacyTableInfo,
};

pub(crate) fn source_icon(kind: ImportSourceKind) -> &'static str {
    match kind {
        ImportSourceKind::TokkitSqlite | ImportSourceKind::TikLoadBackup => ic::DATABASE,
        ImportSourceKind::TokkitJson | ImportSourceKind::TikLoadJson => ic::FILE_CODE,
        ImportSourceKind::TokkitCsv => ic::FILE_CSV,
        ImportSourceKind::Unknown => ic::FILE,
    }
}

impl TikLoadApp {
    pub(crate) fn page_import(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-import", |ui| {
            page_header(
                ui,
                p,
                crate::i18n::t("Импорт из 4K Tokkit"),
                crate::i18n::t("Подписки и готовые файлы из 4K Tokkit."),
                |ui| {
                    if Btn::new(crate::i18n::t("Выбрать файл…"))
                        .icon(ic::FOLDER_OPEN)
                        .kind(BtnKind::Primary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.choose_import_file();
                    }
                },
            );

            ui.add_space(16.0);

            let gap = 18.0;
            let total_w = ui.available_width();
            if total_w < 920.0 {
                // Narrow window: stack the columns so labels, metric tiles and
                // option toggles keep their full text instead of truncating.
                ui.vertical(|ui| {
                    self.import_left_column(ui, p, total_w);
                    ui.add_space(gap);
                    self.import_right_column(ui, p, total_w);
                });
            } else {
                let left_w = ((total_w - gap) * 0.58).floor().max(420.0);
                let right_w = (total_w - gap - left_w).max(300.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        self.import_left_column(ui, p, left_w);
                    });
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        self.import_right_column(ui, p, right_w);
                    });
                });
            }
        });
    }

    fn import_left_column(&mut self, ui: &mut Ui, p: &Palette, width: f32) {
        // File selection / analysis status.
        card_frame(p).show(ui, |ui| {
            ui.set_width(width - 42.0);
            if let Some(path) = self.import.path.clone() {
                let (kind, inspecting) = match &self.import.preview {
                    Some(prev) => (prev.source_kind, self.import.inspecting),
                    None => (ImportSourceKind::Unknown, self.import.inspecting),
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    icon_tile(ui, tile, source_icon(kind), p.accent, p.accent_soft, 21.0);
                    ui.vertical(|ui| {
                        let file_name = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(crate::i18n::t("файл"))
                            .to_string();
                        ui.label(rich(
                            truncate_text(&file_name, 46),
                            14.2,
                            Weight::SemiBold,
                            p.text,
                        ));
                        ui.add_space(1.0);
                        let meta = match &self.import.preview {
                            Some(prev) => format!(
                                "{} · {}",
                                crate::i18n::source_kind_label(prev.source_kind),
                                format_bytes(prev.file_size)
                            ),
                            None if inspecting => crate::i18n::t("Анализирую файл…").to_string(),
                            None => crate::i18n::t("Файл выбран").to_string(),
                        };
                        ui.label(rich(meta, 12.2, Weight::Regular, p.text2));
                        ui.add_space(1.0);
                        ui.add(
                            egui::Label::new(rich(
                                truncate_text(&path.to_string_lossy(), 92),
                                11.2,
                                Weight::Regular,
                                p.text3,
                            ))
                            .truncate(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if Btn::new(crate::i18n::t("Другой файл"))
                            .icon(ic::FOLDER_OPEN)
                            .kind(BtnKind::Secondary)
                            .height(34.0)
                            .font_size(12.5)
                            .show(ui, p)
                            .clicked()
                        {
                            self.choose_import_file();
                        }
                    });
                });
                if inspecting {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        spinner(ui, p, 16.0);
                        ui.label(rich(
                            crate::i18n::t("Читаю таблицы и сопоставляю колонки…"),
                            12.8,
                            Weight::Medium,
                            p.text2,
                        ));
                    });
                }
            } else {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    let (tile, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    ui.painter()
                        .circle_filled(tile.center(), 32.0, p.accent_soft);
                    ui.painter().text(
                        tile.center(),
                        Align2::CENTER_CENTER,
                        ic::UPLOAD_SIMPLE,
                        icon_font(29.0),
                        p.accent,
                    );
                    ui.add_space(8.0);
                    ui.label(rich(
                        crate::i18n::t("Выберите базу или экспорт 4K Tokkit"),
                        17.5,
                        Weight::DisplaySemiBold,
                        p.text,
                    ));
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(rich(
                            crate::i18n::t(
                                "tokkit.sqlite, JSON или CSV. Файл можно перетащить в окно.",
                            ),
                            12.8,
                            Weight::Regular,
                            p.text2,
                        ))
                        .wrap(),
                    );
                    ui.add_space(14.0);
                    if Btn::new(crate::i18n::t("Выбрать файл…"))
                        .icon(ic::FOLDER_OPEN)
                        .kind(BtnKind::Primary)
                        .height(42.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.choose_import_file();
                    }
                    ui.add_space(8.0);
                });
            }
        });

        if let Some(err) = self.import.preview_error.clone() {
            ui.add_space(12.0);
            error_strip(
                ui,
                p,
                crate::i18n::t("Не удалось проанализировать файл"),
                &err,
            );
        }

        // Import result takes priority over preview/options.
        if let Some(result) = self.import.result.clone() {
            ui.add_space(14.0);
            self.import_result_card(ui, p, &result, width);
            if let Some(err) = self.import.result_error.clone() {
                ui.add_space(12.0);
                error_strip(ui, p, crate::i18n::t("Импорт не выполнен"), &err);
            }
            return;
        }

        if let Some(err) = self.import.result_error.clone() {
            ui.add_space(12.0);
            error_strip(ui, p, crate::i18n::t("Импорт не выполнен"), &err);
        }

        if let Some(preview) = self.import.preview.clone() {
            ui.add_space(14.0);
            preview_card(ui, p, &preview, width - 42.0);
        }
    }

    fn import_result_card(&mut self, ui: &mut Ui, p: &Palette, result: &ImportSummary, width: f32) {
        card_frame(p).show(ui, |ui| {
            ui.set_width(width - 42.0);
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                icon_tile(ui, tile, ic::CHECK_CIRCLE, p.success, p.success_soft, 23.0);
                ui.vertical(|ui| {
                    ui.label(rich(
                        crate::i18n::t("Импорт завершён"),
                        19.0,
                        Weight::DisplaySemiBold,
                        p.text,
                    ));
                    ui.add_space(1.0);
                    ui.label(rich(
                        format!(
                            "{} · {:.2} {}",
                            crate::i18n::source_kind_label(result.source_kind),
                            result.duration_ms as f64 / 1000.0,
                            crate::i18n::t("с")
                        ),
                        12.4,
                        Weight::Regular,
                        p.text2,
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Btn::new(crate::i18n::t("К подпискам"))
                        .icon(ic::ARROW_RIGHT)
                        .kind(BtnKind::Primary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.subs_ui.detail_id = None;
                        self.navigate(Page::Subscriptions);
                    }
                });
            });
            ui.add_space(14.0);
            let gap = 10.0;
            let tile_w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                metric_tile(
                    ui,
                    p,
                    tile_w,
                    ic::USER_PLUS,
                    p.accent,
                    p.accent_soft,
                    crate::i18n::t("Добавлено подписок"),
                    &format_count(result.subscriptions_added),
                );
                metric_tile(
                    ui,
                    p,
                    tile_w,
                    ic::FILM_STRIP,
                    p.teal,
                    p.teal_soft,
                    crate::i18n::t("Видео добавлено"),
                    &format_count(result.media_added),
                );
                metric_tile(
                    ui,
                    p,
                    tile_w,
                    ic::FOLDER_OPEN,
                    p.success,
                    p.success_soft,
                    crate::i18n::t("Файлов привязано"),
                    &format_count(result.files_linked),
                );
                metric_tile(
                    ui,
                    p,
                    tile_w,
                    ic::ARROWS_CLOCKWISE,
                    p.warning,
                    p.warning_soft,
                    crate::i18n::t("Файлов перенесено"),
                    &format_count(result.files_moved),
                );
            });
            ui.add_space(8.0);
            ui.label(rich(
                crate::i18n::t_seq(
                    "Подписок обновлено: {} · файлов с ошибкой: {}",
                    &[
                        &format_count(result.subscriptions_updated),
                        &format_count(result.files_failed),
                    ],
                ),
                12.2,
                Weight::Regular,
                p.text3,
            ));
            if result.subscriptions_skipped > 0 || result.media_skipped > 0 {
                ui.add_space(8.0);
                ui.label(rich(
                    crate::i18n::t_seq(
                        "Пропущено: {} подписок, {} медиа.",
                        &[
                            &result.subscriptions_skipped.to_string(),
                            &result.media_skipped.to_string(),
                        ],
                    ),
                    12.2,
                    Weight::Regular,
                    p.warning,
                ));
            }
            if !result.warnings.is_empty() {
                ui.add_space(10.0);
                h_line(ui, p);
                ui.add_space(10.0);
                ui.label(rich(
                    crate::i18n::t("Предупреждения"),
                    12.5,
                    Weight::SemiBold,
                    p.text2,
                ));
                ui.add_space(4.0);
                for warning in result.warnings.iter().take(8) {
                    warning_row(ui, p, warning);
                }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if Btn::new(crate::i18n::t("Импортировать ещё файл"))
                    .icon(ic::FOLDER_OPEN)
                    .kind(BtnKind::Secondary)
                    .height(36.0)
                    .show(ui, p)
                    .clicked()
                {
                    self.choose_import_file();
                }
                if Btn::new(crate::i18n::t("Открыть папку загрузок"))
                    .icon(ic::FOLDER)
                    .kind(BtnKind::Ghost)
                    .height(36.0)
                    .show(ui, p)
                    .clicked()
                {
                    let dir = self.engine.settings().output_dir;
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(&dir);
                }
            });
        });
    }

    fn import_right_column(&mut self, ui: &mut Ui, p: &Palette, width: f32) {
        let show_options = self.import.preview.is_some() && self.import.result.is_none();
        if show_options {
            let preview = self.import.preview.clone().unwrap();
            let has_media_table = preview.tables.iter().any(|t| t.role == "media");
            let is_sqlite = matches!(
                preview.source_kind,
                ImportSourceKind::TokkitSqlite | ImportSourceKind::TikLoadBackup
            );
            card_frame(p).show(ui, |ui| {
                ui.set_width(width - 42.0);
                ui.label(rich(
                    crate::i18n::t("Параметры импорта"),
                    16.5,
                    Weight::DisplaySemiBold,
                    p.text,
                ));
                ui.add_space(8.0);
                let mut import_subs = self.import.options.import_subscriptions;
                toggle(
                    ui,
                    p,
                    &mut import_subs,
                    crate::i18n::t("Импортировать подписки"),
                    None,
                    true,
                );
                self.import.options.import_subscriptions = import_subs;
                let mut import_media = self.import.options.import_media;
                toggle(
                    ui,
                    p,
                    &mut import_media,
                    crate::i18n::t("Импортировать медиа"),
                    None,
                    is_sqlite && has_media_table,
                );
                if is_sqlite && has_media_table {
                    self.import.options.import_media = import_media;
                } else {
                    self.import.options.import_media = false;
                }
                let mut link_existing = self.import.options.link_existing_files;
                if toggle(
                    ui,
                    p,
                    &mut link_existing,
                    crate::i18n::t("Связать уже скачанные файлы"),
                    None,
                    true,
                )
                .changed()
                {
                    self.import.options.link_existing_files = link_existing;
                    if !link_existing {
                        self.import.options.adopt_files = false;
                    }
                }
                let mut adopt =
                    self.import.options.adopt_files && self.import.options.link_existing_files;
                if toggle(
                    ui,
                    p,
                    &mut adopt,
                    crate::i18n::t("Переместить и переименовать файлы"),
                    None,
                    self.import.options.link_existing_files,
                )
                .changed()
                {
                    self.import.options.adopt_files = adopt;
                    if adopt {
                        self.import.options.link_existing_files = true;
                    }
                }
                toggle(
                    ui,
                    p,
                    &mut self.import.options.queue_sync,
                    crate::i18n::t("Обновить подписки после импорта"),
                    None,
                    true,
                );
                if self.import.options.link_existing_files {
                    ui.add_space(8.0);
                    if is_sqlite
                        || self.import.options.source_dir.is_some()
                        || self
                            .import
                            .preview
                            .as_ref()
                            .and_then(|p| p.source_dir.as_ref())
                            .is_some()
                    {
                        ui.label(rich(
                            crate::i18n::t("Папка с файлами 4K Tokkit"),
                            12.2,
                            Weight::Medium,
                            p.text3,
                        ));
                        ui.add_space(4.0);
                        let current = self
                            .import
                            .options
                            .source_dir
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| crate::i18n::t("не выбрана").into());
                        ui.horizontal(|ui| {
                            let btn_w = 104.0;
                            let (rect, _) = ui.allocate_exact_size(
                                vec2((ui.available_width() - btn_w - 8.0).max(80.0), 34.0),
                                Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(9), p.surface2);
                            ui.painter().text(
                                pos2(rect.left() + 11.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                ic::FOLDER,
                                icon_font(14.0),
                                p.text3,
                            );
                            ui.painter().text(
                                pos2(rect.left() + 31.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                truncate_text(&current, 34),
                                font(12.0, Weight::Regular),
                                p.text2,
                            );
                            if Btn::new(crate::i18n::t("Изменить…"))
                                .kind(BtnKind::Secondary)
                                .height(34.0)
                                .width(btn_w)
                                .font_size(12.3)
                                .show(ui, p)
                                .clicked()
                            {
                                if let Some(dir) = rfd::FileDialog::new()
                                    .set_title(crate::i18n::t("Папка с файлами 4K Tokkit"))
                                    .pick_folder()
                                {
                                    self.import.options.source_dir = Some(dir);
                                }
                            }
                        });
                        if self.import.options.adopt_files {
                            ui.add_space(8.0);
                            ui.label(rich(
                                crate::i18n::t("Папка назначения"),
                                12.2,
                                Weight::Medium,
                                p.text3,
                            ));
                            ui.add_space(4.0);
                            let dest = self.engine.settings().output_dir;
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 34.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, egui::CornerRadius::same(9), p.surface2);
                            ui.painter().text(
                                egui::pos2(rect.left() + 11.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                ic::FOLDER_OPEN,
                                icon_font(14.0),
                                p.text3,
                            );
                            ui.painter().text(
                                egui::pos2(rect.left() + 31.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                truncate_text(&dest.to_string_lossy(), 36),
                                font(12.0, Weight::Regular),
                                p.text2,
                            );
                        }
                    }
                }
                ui.add_space(12.0);
                h_line(ui, p);
                ui.add_space(12.0);
                let can_import = preview.can_import && !self.import.importing;
                let label = if self.import.importing {
                    crate::i18n::t("Импортирую…").to_string()
                } else {
                    crate::i18n::t("Импортировать").to_string()
                };
                let btn_w = ui.available_width();
                let btn = Btn::new(&label)
                    .icon(if self.import.importing {
                        ic::ARROWS_CLOCKWISE
                    } else {
                        ic::DOWNLOAD_SIMPLE
                    })
                    .kind(BtnKind::Primary)
                    .height(46.0)
                    .width(btn_w)
                    .enabled(can_import);
                if btn.show(ui, p).clicked() {
                    self.start_import();
                }
            });
            ui.add_space(14.0);
        } else if self.import.result.is_none() {
            card_frame(p).show(ui, |ui| {
                ui.set_width(width - 42.0);
                ui.label(rich(
                    crate::i18n::t("Поддерживаемые источники"),
                    16.5,
                    Weight::DisplaySemiBold,
                    p.text,
                ));
                ui.add_space(10.0);
                source_row(
                    ui,
                    p,
                    ic::DATABASE,
                    p.accent,
                    p.accent_soft,
                    "tokkit.sqlite, tokkit.app.sqlite, data.sqlite",
                    crate::i18n::t("База 4K Tokkit: подписки, медиа и папка с готовыми файлами."),
                );
                source_row(
                    ui,
                    p,
                    ic::FILE_CODE,
                    p.teal,
                    p.teal_soft,
                    crate::i18n::t("Экспорт подписок .json"),
                    crate::i18n::t("Новый формат 4K Tokkit и собственный экспорт TikLoad."),
                );
                source_row(
                    ui,
                    p,
                    ic::FILE_CSV,
                    Color32::from_rgb(0x2E, 0x6F, 0xD9),
                    if p.dark {
                        Color32::from_rgb(0x18, 0x2A, 0x47)
                    } else {
                        Color32::from_rgb(0xDC, 0xEA, 0xFF)
                    },
                    crate::i18n::t("Экспорт подписок .csv"),
                    crate::i18n::t("Старый табличный формат 4K Tokkit и TikLoad."),
                );
                source_row(
                    ui,
                    p,
                    ic::ARCHIVE,
                    p.warning,
                    p.warning_soft,
                    crate::i18n::t("Резервная копия TikLoad .sqlite"),
                    crate::i18n::t("Полный снимок базы: подписки, библиотека, настройки."),
                );
            });
            ui.add_space(14.0);
        }

        // Import history.
        card_frame(p).show(ui, |ui| {
            ui.set_width(width - 42.0);
            ui.horizontal(|ui| {
                ui.label(rich(crate::i18n::t("История импорта"), 16.5, Weight::DisplaySemiBold, p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.data.history.is_empty() {
                        badge(ui, p, &format!("{}", self.data.history.len()), p.surface2, p.text2, None);
                    }
                });
            });
            ui.add_space(8.0);
            if self.data.history.is_empty() {
                ui.add_space(6.0);
                ui.label(rich(crate::i18n::t("Импортов ещё не было. После первого переноса здесь появится сводка: сколько подписок, видео и файлов добавлено."), 12.5, Weight::Regular, p.text2));
                ui.add_space(8.0);
            } else {
                let history = self.data.history.clone();
                for entry in history.iter().take(7) {
                    history_row(ui, p, entry);
                    ui.add_space(6.0);
                }
            }
        });
    }
}

fn step_row(ui: &mut Ui, p: &Palette, number: &str, icon: &str, title: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 11.0;
        let (circle, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        ui.painter().circle_filled(
            circle.center(),
            15.0,
            if p.dark { p.surface3 } else { p.surface2 },
        );
        ui.painter().text(
            circle.center(),
            Align2::CENTER_CENTER,
            number,
            font(12.2, Weight::Bold),
            p.accent,
        );
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(icon_rich(icon, 14.0, p.text2));
                ui.label(rich(title, 13.5, Weight::SemiBold, p.text));
            });
            ui.add_space(1.0);
            ui.add(egui::Label::new(rich(text, 12.4, Weight::Regular, p.text2)).wrap());
        });
    });
    ui.add_space(11.0);
}

fn source_row(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    fg: Color32,
    bg: Color32,
    title: &str,
    text: &str,
) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 11.0;
        let (tile, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
        icon_tile(ui, tile, icon, fg, bg, 17.0);
        ui.vertical(|ui| {
            ui.label(rich(title, 13.0, Weight::SemiBold, p.text));
            ui.add_space(1.0);
            ui.add(egui::Label::new(rich(text, 12.0, Weight::Regular, p.text2)).wrap());
        });
    });
    ui.add_space(9.0);
}

fn preview_card(ui: &mut Ui, p: &Palette, preview: &ImportPreview, content_w: f32) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(content_w);
        ui.horizontal(|ui| {
            ui.label(rich(crate::i18n::t("Что найдено"), 16.5, Weight::DisplaySemiBold, p.text));
            badge(
                ui,
                p,
                crate::i18n::source_kind_label(preview.source_kind),
                p.accent_soft,
                p.accent,
                Some(source_icon(preview.source_kind)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(rich(
                    if preview.can_import {
                        crate::i18n::t("Готово к импорту")
                    } else {
                        crate::i18n::t("Нужна проверка")
                    },
                    12.2,
                    Weight::SemiBold,
                    if preview.can_import {
                        p.success
                    } else {
                        p.warning
                    },
                ));
            });
        });
        ui.add_space(12.0);

        let gap = 10.0;
        let tile_w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            metric_tile(
                ui,
                p,
                tile_w,
                ic::USER_SQUARE,
                p.accent,
                p.accent_soft,
                crate::i18n::t("Подписок найдено"),
                &format_count(preview.subscriptions_found),
            );
            metric_tile(
                ui,
                p,
                tile_w,
                ic::FILM_STRIP,
                p.teal,
                p.teal_soft,
                crate::i18n::t("Медиа найдено"),
                &format_count(preview.media_found),
            );
            metric_tile(
                ui,
                p,
                tile_w,
                ic::TABLE,
                p.warning,
                p.warning_soft,
                crate::i18n::t("Таблиц в базе"),
                &format_count(preview.tables.len() as i64),
            );
            metric_tile(
                ui,
                p,
                tile_w,
                ic::HARD_DRIVES,
                Color32::from_rgb(0x2E, 0x6F, 0xD9),
                if p.dark {
                    Color32::from_rgb(0x18, 0x2A, 0x47)
                } else {
                    Color32::from_rgb(0xDC, 0xEA, 0xFF)
                },
                crate::i18n::t("Размер файла"),
                &format_bytes(preview.file_size),
            );
        });

        if !preview.warnings.is_empty() {
            ui.add_space(10.0);
            for warning in preview.warnings.iter().take(5) {
                warning_row(ui, p, warning);
                ui.add_space(4.0);
            }
        }

        ui.add_space(12.0);
        h_line(ui, p);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(rich(crate::i18n::t("Распознанная схема"), 14.0, Weight::SemiBold, p.text));
            ui.add_space(8.0);
            ui.label(rich(
                if preview.tables.is_empty() {
                    crate::i18n::t("сопоставление полей")
                } else {
                    crate::i18n::t("таблицы и сопоставление колонок")
                },
                12.0,
                Weight::Regular,
                p.text3,
            ));
        });
        ui.add_space(8.0);

        if preview.tables.is_empty() {
            // JSON / CSV preview: show field mapping badges and a sample.
            if preview.detected_columns.is_empty() {
                ui.label(rich(
                    crate::i18n::t("Экспорт будет разобран построчно: каждая запись — ссылка или объект подписки."),
                    12.5,
                    Weight::Regular,
                    p.text2,
                ));
            } else {
                let mut shown = 0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (field, column) in &preview.detected_columns {
                        if shown >= 12 {
                            break;
                        }
                        badge(
                            ui,
                            p,
                            &format!("{field} ← {column}"),
                            p.surface2,
                            p.text2,
                            None,
                        );
                        shown += 1;
                    }
                });
            }
            ui.add_space(6.0);
            let path_hint = preview
                .source_dir
                .as_ref()
                .map(|d| crate::i18n::t_seq("Файлы для привязки ищутся в папке: {}", &[d]))
                .unwrap_or_else(|| {
                    crate::i18n::t("Папку с готовыми файлами можно указать в параметрах импорта.").into()
                });
            ui.add(egui::Label::new(rich(path_hint, 12.2, Weight::Regular, p.text2)).wrap());
        } else {
            let relevant: Vec<&LegacyTableInfo> = preview
                .tables
                .iter()
                .filter(|t| {
                    !t.mapped_columns.is_empty()
                        || matches!(t.role.as_str(), "subscriptions" | "media")
                })
                .collect();
            let other_count = preview.tables.len().saturating_sub(relevant.len());
            let mut shown = 0usize;
            for table in relevant.iter().take(8) {
                table_card(ui, p, table);
                ui.add_space(7.0);
                shown += 1;
            }
            if relevant.len() > shown {
                ui.label(rich(
                    crate::i18n::t_seq(
                        "Дополнительные таблицы с распознанными полями: {}",
                        &[&(relevant.len() - shown).to_string()],
                    ),
                    12.0,
                    Weight::Regular,
                    p.text3,
                ));
            }
            if other_count > 0 {
                ui.label(rich(
                    crate::i18n::t_seq(
                        "Служебные таблицы не затрагиваются импортом: {}",
                        &[&other_count.to_string()],
                    ),
                    12.0,
                    Weight::Regular,
                    p.text3,
                ));
            }
            if let Some(dir) = &preview.source_dir {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(rich(
                        crate::i18n::t_seq("Файлы для привязки по умолчанию ищутся здесь: {}", &[dir]),
                        12.0,
                        Weight::Regular,
                        p.text3,
                    ))
                    .wrap(),
                );
            }
        }
    });
}

fn table_card(ui: &mut Ui, p: &Palette, table: &LegacyTableInfo) {
    let (icon, fg, bg, role_label) = match table.role.as_str() {
        "subscriptions" => (
            ic::USER_SQUARE,
            p.accent,
            p.accent_soft,
            crate::i18n::t("Подписки"),
        ),
        "media" => (ic::FILM_STRIP, p.teal, p.teal_soft, crate::i18n::t("Медиа")),
        "settings" => (
            ic::GEAR,
            p.warning,
            p.warning_soft,
            crate::i18n::t("Настройки"),
        ),
        "internal" => (ic::GEAR, p.text3, p.surface3, crate::i18n::t("Служебная")),
        "legacy" => (ic::TABLE, p.text2, p.surface3, crate::i18n::t("Данные")),
        _ => (ic::TABLE, p.text3, p.surface2, crate::i18n::t("Другая")),
    };
    egui::Frame::new()
        .fill(p.surface2)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                icon_tile(ui, tile, icon, fg, bg, 14.5);
                ui.label(rich(&table.name, 13.2, Weight::SemiBold, p.text));
                badge(ui, p, role_label, with_alpha(fg, 26), fg, None);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rich(
                        crate::i18n::t_seq("{} строк", &[&format_count(table.row_count)]),
                        11.8,
                        Weight::Regular,
                        p.text3,
                    ));
                });
            });
            if !table.mapped_columns.is_empty() {
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                    for (i, (field, column)) in table.mapped_columns.iter().enumerate() {
                        if i >= 16 {
                            break;
                        }
                        let text = format!("{field} ← {column}");
                        if field == column {
                            badge(ui, p, &text, p.surface, p.text2, None);
                        } else {
                            badge(ui, p, &text, p.surface, p.text2, None);
                        }
                    }
                    if table.mapped_columns.len() > 16 {
                        badge(
                            ui,
                            p,
                            &format!("+{}", table.mapped_columns.len() - 16),
                            p.surface,
                            p.text3,
                            None,
                        );
                    }
                });
            }
        });
}

fn metric_tile(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    icon: &str,
    fg: Color32,
    bg: Color32,
    label: &str,
    value: &str,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 84.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(13), p.surface2);
    let tile_rect = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.top() + 12.0),
        vec2(27.0, 27.0),
    );
    icon_tile(ui, tile_rect, icon, fg, bg, 13.5);
    ui.painter().text(
        pos2(rect.left() + 13.0, rect.top() + 53.0),
        Align2::LEFT_CENTER,
        truncate_text(value, 16),
        font(20.0, Weight::DisplayBold),
        p.text,
    );
    ui.painter().text(
        pos2(rect.left() + 13.0, rect.bottom() - 13.0),
        Align2::LEFT_CENTER,
        truncate_text(label, 26),
        font(11.0, Weight::Regular),
        p.text2,
    );
}

fn warning_row(ui: &mut Ui, p: &Palette, text: &str) {
    let text = i18n::backend_text(text);
    egui::Frame::new()
        .fill(p.warning_soft)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 7,
            bottom: 7,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(icon_rich(ic::INFO, 14.0, p.warning));
                ui.add(egui::Label::new(rich(text, 12.0, Weight::Regular, p.warning)).wrap());
            });
        });
}

fn error_strip(ui: &mut Ui, p: &Palette, title: &str, text: &str) {
    let title = i18n::backend_text(title);
    let text = i18n::backend_text(text);
    egui::Frame::new()
        .fill(p.danger_soft)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(icon_rich(ic::WARNING, 17.0, p.danger));
                ui.vertical(|ui| {
                    ui.label(rich(title, 13.2, Weight::SemiBold, p.danger));
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(rich(text, 12.2, Weight::Regular, p.danger)).wrap());
                });
            });
        });
}

fn history_row(ui: &mut Ui, p: &Palette, entry: &ImportHistoryEntry) {
    egui::Frame::new()
        .fill(p.surface2)
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 9,
            bottom: 9,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                let name = std::path::Path::new(&entry.source_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&entry.source_path);
                let (tile, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                icon_tile(ui, tile, ic::DATABASE, p.accent, p.accent_soft, 15.0);
                ui.vertical(|ui| {
                    ui.label(rich(
                        truncate_text(name, 38),
                        12.8,
                        Weight::SemiBold,
                        p.text,
                    ));
                    ui.add_space(1.0);
                    let mut summary = format!(
                        "+{} · +{} · {}",
                        i18n::plural(entry.subscriptions_added, "subscription"),
                        i18n::plural(entry.media_added, "video"),
                        i18n::plural(entry.files_linked, "file"),
                    );
                    if entry.files_moved > 0 {
                        summary.push_str(" · ");
                        summary.push_str(&crate::i18n::t_seq(
                            "перенесено {}",
                            &[&entry.files_moved.to_string()],
                        ));
                    }
                    ui.add(egui::Label::new(rich(summary, 11.3, Weight::Regular, p.text2)).wrap());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rich(
                        format_relative(Some(entry.imported_at)),
                        11.2,
                        Weight::Regular,
                        p.text3,
                    ));
                });
            });
        });
}
