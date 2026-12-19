use crate::app::{Page, TikLoadApp, page_header, scroll_page};
use crate::i18n;
use crate::pages::library::media_grid;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Rect, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use egui_phosphor::regular as ic;
use tokload_core::{AutoUpdateMode, JobKind, JobState, QueueJob, SubscriptionKind};

impl TikLoadApp {
    pub(crate) fn page_dashboard(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-dashboard", |ui| {
            let paused = self.engine.queue_paused();
            page_header(
                ui,
                p,
                crate::i18n::t("Обзор"),
                crate::i18n::t("Личный архив TikTok — без ограничений и лишних движений."),
                |ui| {
                    if Btn::new(crate::i18n::t("Новая подписка"))
                        .icon(ic::PLUS)
                        .kind(BtnKind::Primary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.add_dialog.open = true;
                        self.add_dialog.focus_pending = true;
                    }
                    let active_or_queued = self.active_jobs() > 0 || paused;
                    if active_or_queued {
                        let label = if paused {
                            crate::i18n::t("Продолжить")
                        } else {
                            crate::i18n::t("Пауза")
                        };
                        let icon = if paused { ic::PLAY } else { ic::PAUSE };
                        if Btn::new(label)
                            .icon(icon)
                            .kind(BtnKind::Secondary)
                            .height(38.0)
                            .show(ui, p)
                            .clicked()
                        {
                            self.toggle_queue_pause();
                        }
                    } else if Btn::new(crate::i18n::t("Обновить всё"))
                        .icon(ic::ARROWS_CLOCKWISE)
                        .kind(BtnKind::Secondary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.sync_all(false);
                    }
                },
            );

            let empty = self.data.stats.subscriptions == 0
                && self.data.stats.media_total == 0
                && self.data.history.is_empty();
            if empty {
                self.onboarding(ui, p);
                return;
            }

            self.quick_add_card(ui, p);
            ui.add_space(16.0);
            self.stats_row(ui, p);
            ui.add_space(20.0);

            let active: Vec<QueueJob> = self
                .data
                .jobs
                .iter()
                .filter(|j| matches!(j.state, JobState::Running | JobState::Queued))
                .take(3)
                .cloned()
                .collect();
            if !active.is_empty() || paused {
                self.active_downloads(ui, p, &active, paused);
                ui.add_space(22.0);
            }

            // Recent library.
            ui.horizontal(|ui| {
                ui.label(rich(
                    crate::i18n::t("Недавние видео"),
                    18.0,
                    Weight::DisplaySemiBold,
                    p.text,
                ));
                ui.label(rich(
                    format!("· {}", i18n::plural(self.data.stats.media_done, "file")),
                    12.5,
                    Weight::Regular,
                    p.text3,
                ));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if Btn::new(crate::i18n::t("Вся библиотека"))
                        .icon(ic::ARROW_RIGHT)
                        .kind(BtnKind::Link)
                        .height(28.0)
                        .font_size(13.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.navigate(Page::Library);
                    }
                });
            });
            ui.add_space(10.0);
            if self.data.library.is_empty() {
                Frame::new().fill(p.surface).corner_radius(CornerRadius::same(16)).stroke(Stroke::new(1.0, p.border)).inner_margin(egui::Margin::same(22)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(icon_rich(ic::INFO, 18.0, p.text3));
                        ui.label(rich(crate::i18n::t("В библиотеке пока нет видео. Добавьте подписку или импортируйте базу 4K Tokkit."), 13.0, Weight::Regular, p.text2));
                    });
                });
            } else {
                let clicked = media_grid(self, ui, p, 148.0, 16.0);
                if let Some(item) = clicked {
                    self.open_media(&item);
                }
            }
        });
    }

    fn quick_add_card(&mut self, ui: &mut Ui, p: &Palette) {
        card_frame(p)
            .inner_margin(egui::Margin {
                left: 14,
                right: 14,
                top: 14,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let btn_w = Btn::new(crate::i18n::t("Скачать"))
                    .icon(ic::DOWNLOAD_SIMPLE)
                    .kind(BtnKind::Primary)
                    .height(46.0)
                    .natural_width(ui, p);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let field_w = (ui.available_width() - btn_w - 8.0).max(160.0);
                    let resp = text_field(
                        ui,
                        p,
                        Id::new("dash-quick-input"),
                        &mut self.dashboard_ui.quick_input,
                        crate::i18n::t("Ссылка, @ник или #хэштег"),
                        Some(ic::LINK),
                        Some(field_w),
                        46.0,
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if Btn::new(crate::i18n::t("Скачать"))
                        .icon(ic::DOWNLOAD_SIMPLE)
                        .kind(BtnKind::Primary)
                        .height(46.0)
                        .show(ui, p)
                        .clicked()
                        || enter
                    {
                        let input = self.dashboard_ui.quick_input.trim().to_string();
                        if input.is_empty() {
                            self.dashboard_ui.quick_error =
                                Some(crate::i18n::t("Вставьте ссылку, @ник или #хэштег").into());
                        } else {
                            match tokload_core::target::parse_target(&input) {
                                Ok(_) => {
                                    self.dashboard_ui.quick_error = None;
                                    self.dashboard_ui.quick_input.clear();
                                    self.quick_add(&input, false, true);
                                }
                                Err(err) => {
                                    self.dashboard_ui.quick_error = Some(format!("{err:#}"))
                                }
                            }
                        }
                    }
                });
                if let Some(err) = &self.dashboard_ui.quick_error {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(icon_rich(ic::WARNING, 13.0, p.danger));
                        ui.label(rich(err, 12.2, Weight::Regular, p.danger));
                    });
                }
            });
    }

    fn stats_row(&mut self, ui: &mut Ui, p: &Palette) {
        let gap = 14.0;
        let w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
        let stats = self.data.stats.clone();
        let speed = self.live_speed();
        let queued = self.data.queue_stats.queued;
        let running = self.data.queue_stats.running;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let (icon, fg, bg) = (ic::USER_SQUARE, p.teal, p.teal_soft);
            let hint = crate::i18n::t_seq("{} закреплено", &[&format_count(stats.pinned)]);
            if stat_card(
                ui,
                p,
                w,
                icon,
                fg,
                bg,
                crate::i18n::t("Подписки"),
                &format_count(stats.subscriptions),
                &hint,
            ) {
                self.navigate(Page::Subscriptions);
            }
            let (icon, fg, bg) = (ic::FILM_STRIP, p.accent, p.accent_soft);
            let hint = crate::i18n::t_seq(
                "{} готово · {} в работе",
                &[
                    &format_count(stats.media_done),
                    &format_count(stats.media_pending),
                ],
            );
            if stat_card(
                ui,
                p,
                w,
                icon,
                fg,
                bg,
                crate::i18n::t("В библиотеке"),
                &format_count(stats.media_total),
                &hint,
            ) {
                self.navigate(Page::Library);
            }
            let (icon, fg, bg) = (
                ic::HARD_DRIVES,
                Color32::from_rgb(0x2E, 0x6F, 0xD9),
                if p.dark {
                    Color32::from_rgb(0x18, 0x2A, 0x47)
                } else {
                    Color32::from_rgb(0xDC, 0xEA, 0xFF)
                },
            );
            let hint = if running > 0 || queued > 0 {
                crate::i18n::t_seq("{} · {} ждут", &[&format_speed(speed), &queued.to_string()])
            } else {
                crate::i18n::t("Очередь свободна").to_string()
            };
            if stat_card(
                ui,
                p,
                w,
                icon,
                fg,
                bg,
                crate::i18n::t("На диске"),
                &format_bytes(stats.storage_bytes),
                &hint,
            ) {
                self.navigate(Page::Queue);
            }
            let (icon, fg, bg) = (ic::ARROWS_CLOCKWISE, p.warning, p.warning_soft);
            let mode = match stats.auto_update_mode {
                AutoUpdateMode::Disabled => crate::i18n::t("Выкл"),
                AutoUpdateMode::Pinned => crate::i18n::t("Закреплённые"),
                AutoUpdateMode::All => crate::i18n::t("Все"),
            };
            let hint =
                crate::i18n::t_seq("Проверка: {}", &[&format_relative(stats.last_checked_at)]);
            if stat_card(
                ui,
                p,
                w,
                icon,
                fg,
                bg,
                crate::i18n::t("Автообновление"),
                mode,
                &hint,
            ) {
                self.navigate(Page::Settings);
            }
        });
    }

    fn active_downloads(&mut self, ui: &mut Ui, p: &Palette, active: &[QueueJob], paused: bool) {
        ui.horizontal(|ui| {
            ui.label(rich(
                if paused {
                    crate::i18n::t("Очередь на паузе")
                } else {
                    crate::i18n::t("Сейчас в работе")
                },
                18.0,
                Weight::DisplaySemiBold,
                p.text,
            ));
            if !paused {
                ui.label(rich(
                    format!("· {}", format_speed(self.live_speed())),
                    12.8,
                    Weight::SemiBold,
                    p.accent,
                ));
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if Btn::new(crate::i18n::t("Открыть очередь"))
                    .icon(ic::ARROW_RIGHT)
                    .kind(BtnKind::Link)
                    .height(28.0)
                    .font_size(13.0)
                    .show(ui, p)
                    .clicked()
                {
                    self.navigate(Page::Queue);
                }
            });
        });
        ui.add_space(8.0);
        card_frame(p)
            .inner_margin(egui::Margin {
                left: 6,
                right: 12,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if active.is_empty() {
                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(icon_rich(ic::PAUSE, 15.0, p.warning));
                        ui.label(rich(
                            crate::i18n::t("Новые загрузки не начнутся, пока вы не снимете паузу."),
                            13.0,
                            Weight::Regular,
                            p.text2,
                        ));
                    });
                    ui.add_space(7.0);
                } else {
                    let time = ui.input(|i| i.time);
                    for job in active {
                        compact_job_row(ui, p, job, time);
                    }
                }
            });
    }

    fn onboarding(&mut self, ui: &mut Ui, p: &Palette) {
        card_frame(p)
            .inner_margin(egui::Margin {
                left: 30,
                right: 30,
                top: 28,
                bottom: 28,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 28.0;
                    let right_w = 248.0;
                    let left_w = (ui.available_width() - right_w - 28.0).max(360.0);
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ui.label(rich(
                            crate::i18n::t("Весь TikTok —\nв вашей библиотеке."),
                            34.0,
                            Weight::DisplayBold,
                            p.text,
                        ));
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(rich(
                                crate::i18n::t("Скачивайте видео аккаунтов, хэштегов и звуков в лучшем качестве."),
                                13.8,
                                Weight::Regular,
                                p.text2,
                            ))
                            .wrap(),
                        );
                        ui.add_space(18.0);
                        let btn_w = Btn::new(crate::i18n::t("Скачать"))
                            .icon(ic::DOWNLOAD_SIMPLE)
                            .kind(BtnKind::Primary)
                            .height(48.0)
                            .natural_width(ui, p);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let field_w = (ui.available_width() - btn_w - 8.0).max(180.0);
                            let resp = text_field(
                                ui,
                                p,
                                Id::new("onboarding-input"),
                                &mut self.dashboard_ui.quick_input,
                                crate::i18n::t("Ссылка, @ник или #хэштег"),
                                Some(ic::LINK),
                                Some(field_w),
                                48.0,
                            );
                            let enter = resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if Btn::new(crate::i18n::t("Скачать"))
                                .icon(ic::DOWNLOAD_SIMPLE)
                                .kind(BtnKind::Primary)
                                .height(48.0)
                                .show(ui, p)
                                .clicked()
                                || enter
                            {
                                let input = self.dashboard_ui.quick_input.trim().to_string();
                                if input.is_empty() {
                                    self.dashboard_ui.quick_error = Some(crate::i18n::t(
                                        "Вставьте ссылку, @ник или #хэштег",
                                    )
                                    .into());
                                } else {
                                    match tokload_core::target::parse_target(&input) {
                                        Ok(_) => {
                                            self.dashboard_ui.quick_error = None;
                                            self.dashboard_ui.quick_input.clear();
                                            self.quick_add(&input, false, true);
                                        }
                                        Err(err) => {
                                            self.dashboard_ui.quick_error =
                                                Some(format!("{err:#}"))
                                        }
                                    }
                                }
                            }
                        });
                        if let Some(err) = &self.dashboard_ui.quick_error {
                            ui.add_space(4.0);
                            ui.label(rich(err, 12.2, Weight::Regular, p.danger));
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.label(rich(
                                crate::i18n::t("Уже пользуетесь 4K Tokkit?"),
                                12.8,
                                Weight::Regular,
                                p.text2,
                            ));
                            if Btn::new(crate::i18n::t("Импортировать базу →"))
                                .kind(BtnKind::Link)
                                .height(26.0)
                                .font_size(12.8)
                                .show(ui, p)
                                .clicked()
                            {
                                self.navigate(Page::Import);
                            }
                        });
                    });
                    // Decorative native preview stack.
                    let (art, _) = ui.allocate_exact_size(vec2(right_w, 300.0), Sense::hover());
                    paint_hero_art(ui, p, art);
                });
            });
    }
}

fn stat_card(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    icon: &str,
    icon_fg: Color32,
    icon_bg: Color32,
    label: &str,
    value: &str,
    hint: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 108.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(16),
            if hovered { p.hover } else { p.surface },
        );
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            CornerRadius::same(16),
            Stroke::new(1.0, if hovered { p.border_strong } else { p.border }),
            StrokeKind::Inside,
        );
        let tile = Rect::from_min_size(
            pos2(rect.left() + 16.0, rect.top() + 16.0),
            vec2(34.0, 34.0),
        );
        icon_tile(ui, tile, icon, icon_fg, icon_bg, 17.0);
        ui.painter().text(
            pos2(rect.left() + 58.0, rect.top() + 26.0),
            Align2::LEFT_CENTER,
            label,
            font(12.4, Weight::Medium),
            p.text2,
        );
        ui.painter().text(
            pos2(rect.left() + 58.0, rect.top() + 47.0),
            Align2::LEFT_CENTER,
            truncate_text(value, 18),
            font(24.0, Weight::DisplayBold),
            p.text,
        );
        ui.painter().text(
            pos2(rect.left() + 17.0, rect.bottom() - 19.0),
            Align2::LEFT_CENTER,
            truncate_text(hint, 40),
            font(11.4, Weight::Regular),
            p.text3,
        );
    }
    resp.clicked()
}

fn feature_card(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    icon: &str,
    fg: Color32,
    bg: Color32,
    title: &str,
    text: &str,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 142.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(16), p.surface);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(16),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let tile = Rect::from_min_size(
        pos2(rect.left() + 18.0, rect.top() + 18.0),
        vec2(36.0, 36.0),
    );
    icon_tile(ui, tile, icon, fg, bg, 18.0);
    ui.painter().text(
        pos2(rect.left() + 18.0, rect.top() + 72.0),
        Align2::LEFT_CENTER,
        truncate_text(title, 28),
        font(14.0, Weight::SemiBold),
        p.text,
    );
    // Two-line hand-wrapped description from the painter.
    let max_chars = ((width - 36.0) / 6.1).max(16.0) as usize;
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut lines = vec![String::new()];
    for word in words {
        let idx = lines.len() - 1;
        let current_len = lines[idx].chars().count();
        if !lines[idx].is_empty() && current_len + 1 + word.chars().count() > max_chars {
            if lines.len() == 1 {
                lines.push(word.to_string());
            } else {
                if lines[idx].chars().count() + 1 <= max_chars {
                    lines[idx].push('…');
                }
                break;
            }
        } else {
            if !lines[idx].is_empty() {
                lines[idx].push(' ');
            }
            lines[idx].push_str(word);
        }
    }
    for (i, line) in lines.iter().take(2).enumerate() {
        ui.painter().text(
            pos2(rect.left() + 18.0, rect.top() + 95.0 + i as f32 * 17.0),
            Align2::LEFT_CENTER,
            line,
            font(12.0, Weight::Regular),
            p.text2,
        );
    }
}

fn paint_hero_art(ui: &mut Ui, p: &Palette, rect: Rect) {
    let painter = ui.painter();
    // Soft backdrop blob (contained rounded square so it never overlaps text).
    let back = Rect::from_center_size(
        rect.center(),
        vec2(rect.width() * 0.88, rect.height() * 0.88),
    );
    painter.rect_filled(
        back,
        CornerRadius::same(36),
        if p.dark { p.surface2 } else { p.accent_soft },
    );
    // Back cards.
    let card_w = 152.0;
    let card_h = 270.0;
    let c = rect.center();
    let c1 = Rect::from_center_size(c + vec2(-30.0, 6.0), vec2(card_w, card_h));
    painter.rect_filled(
        c1,
        CornerRadius::same(18),
        if p.dark {
            p.surface3
        } else {
            Color32::from_rgb(0xE9, 0xE3, 0xDA)
        },
    );
    let c2 = Rect::from_center_size(c + vec2(8.0, -8.0), vec2(card_w, card_h));
    painter.rect_filled(c2, CornerRadius::same(18), p.surface);
    painter.rect_stroke(
        c2.shrink(0.5),
        CornerRadius::same(18),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    // Main cover shape inside the front card.
    let cover = Rect::from_min_size(
        c2.min + vec2(12.0, 12.0),
        vec2(card_w - 24.0, card_h - 64.0),
    );
    let (bg, accent) = seed_color("tikload-hero", p.dark);
    painter.rect_filled(cover, CornerRadius::same(13), bg);
    painter.circle_filled(
        pos2(cover.right() - 12.0, cover.top() + 22.0),
        40.0,
        with_alpha(accent, if p.dark { 36 } else { 26 }),
    );
    painter.circle_filled(
        pos2(cover.left() + 10.0, cover.bottom() - 20.0),
        34.0,
        with_alpha(accent, if p.dark { 28 } else { 22 }),
    );
    painter.rect_filled(
        Rect::from_center_size(cover.center() - vec2(0.0, 8.0), vec2(52.0, 52.0)),
        CornerRadius::same(16),
        accent,
    );
    painter.text(
        cover.center() - vec2(0.0, 8.0),
        Align2::CENTER_CENTER,
        ic::PLAY,
        icon_font(25.0),
        Color32::WHITE,
    );
    painter.rect_filled(
        Rect::from_min_size(
            pos2(cover.left() + 10.0, cover.bottom() - 26.0),
            vec2(cover.width() - 20.0, 5.0),
        ),
        CornerRadius::same(3),
        p.white,
    );
    painter.rect_filled(
        Rect::from_min_size(
            pos2(cover.left() + 10.0, cover.bottom() - 26.0),
            vec2((cover.width() - 20.0) * 0.62, 5.0),
        ),
        CornerRadius::same(3),
        accent,
    );
    painter.text(
        pos2(c2.left() + 14.0, c2.bottom() - 30.0),
        Align2::LEFT_CENTER,
        "TikTok",
        font(12.0, Weight::SemiBold),
        p.text,
    );
    painter.text(
        pos2(c2.left() + 14.0, c2.bottom() - 16.0),
        Align2::LEFT_CENTER,
        "@your.favorite",
        font(10.0, Weight::Regular),
        p.text3,
    );

    // Floating chips.
    let chip1 = Rect::from_min_size(
        pos2(rect.left() + 2.0, rect.top() + 18.0),
        vec2(166.0, 34.0),
    );
    painter.rect_filled(chip1, CornerRadius::same(17), p.surface);
    painter.rect_stroke(
        chip1.shrink(0.5),
        CornerRadius::same(17),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(chip1.left() + 14.0, chip1.center().y),
        Align2::LEFT_CENTER,
        ic::SPARKLE,
        icon_font(14.0),
        p.teal,
    );
    painter.text(
        pos2(chip1.left() + 34.0, chip1.center().y - 0.3),
        Align2::LEFT_CENTER,
        crate::i18n::t("Без водяных знаков"),
        font(11.2, Weight::SemiBold),
        p.text,
    );
    let chip2 = Rect::from_min_size(
        pos2(rect.right() - 158.0, rect.top() + 62.0),
        vec2(150.0, 34.0),
    );
    painter.rect_filled(chip2, CornerRadius::same(17), p.surface);
    painter.rect_stroke(
        chip2.shrink(0.5),
        CornerRadius::same(17),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(chip2.left() + 14.0, chip2.center().y),
        Align2::LEFT_CENTER,
        ic::CHECK_CIRCLE,
        icon_font(14.0),
        p.accent,
    );
    painter.text(
        pos2(chip2.left() + 34.0, chip2.center().y - 0.3),
        Align2::LEFT_CENTER,
        crate::i18n::t("Автообновление"),
        font(11.2, Weight::SemiBold),
        p.text,
    );
}

pub(crate) fn compact_job_row(ui: &mut Ui, p: &Palette, job: &QueueJob, time: f64) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 50.0), Sense::hover());
    let icon = match job.kind {
        JobKind::Sync => ic::ARROWS_CLOCKWISE,
        JobKind::Download => ic::DOWNLOAD_SIMPLE,
        JobKind::Watermark => ic::SPARKLE,
        _ => ic::GEAR,
    };
    let tile = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 16.0),
        vec2(32.0, 32.0),
    );
    icon_tile(
        ui,
        tile,
        icon,
        if job.state == JobState::Running {
            p.accent
        } else {
            p.text2
        },
        if job.state == JobState::Running {
            p.accent_soft
        } else {
            p.surface2
        },
        16.0,
    );
    let (title, sub) = job_titles(job);
    let right_w = 210.0;
    let text_x = tile.right() + 11.0;
    let max_chars = (((width - text_x - rect.left() - right_w) / 6.5).max(12.0)) as usize;
    ui.painter().text(
        pos2(text_x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        truncate_text(&title, max_chars),
        font(12.8, Weight::SemiBold),
        p.text,
    );
    ui.painter().text(
        pos2(text_x, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        truncate_text(&sub, max_chars + 8),
        font(11.2, Weight::Regular),
        p.text3,
    );
    // Progress cluster on the right.
    let bar_w = 128.0;
    let bar_x = rect.right() - bar_w - 62.0;
    let is_download_progress = job.kind == JobKind::Download && job.state == JobState::Running;
    let fraction = if job.state == JobState::Queued {
        None
    } else if is_download_progress {
        Some(job.progress as f32)
    } else if job.kind == JobKind::Download {
        Some(job.progress as f32)
    } else {
        None
    };
    let track = Rect::from_min_size(pos2(bar_x, rect.center().y - 3.0), vec2(bar_w, 6.0));
    paint_progress(
        ui.painter(),
        track,
        p,
        fraction,
        6.0,
        if job.state == JobState::Queued {
            p.text3
        } else {
            p.accent
        },
        time,
    );
    let label = if job.state == JobState::Queued {
        crate::i18n::t("В очереди").to_string()
    } else if job.kind == JobKind::Download {
        format!("{:.0}%", job.progress * 100.0)
    } else {
        "…".to_string()
    };
    ui.painter().text(
        pos2(rect.right() - 8.0, rect.center().y - 0.2),
        Align2::RIGHT_CENTER,
        label,
        font(12.0, Weight::SemiBold),
        if job.state == JobState::Queued {
            p.text2
        } else {
            p.accent
        },
    );
    if job.state == JobState::Running && is_download_progress {
        let speed = if job.speed_bps > 0 {
            format!(" · {}", format_speed(job.speed_bps))
        } else {
            String::new()
        };
        ui.painter().text(
            pos2(bar_x, rect.center().y + 15.0),
            Align2::LEFT_CENTER,
            format!("{}{}", format_bytes(job.downloaded_bytes), speed),
            font(10.6, Weight::Regular),
            p.text3,
        );
    }
}

pub(crate) fn job_titles(job: &QueueJob) -> (String, String) {
    let sub_label = match (job.subscription_name.as_deref(), job.subscription_kind) {
        (Some(name), Some(SubscriptionKind::User)) => format!("@{name}"),
        (Some(name), Some(SubscriptionKind::Hashtag)) => format!("#{name}"),
        (Some(name), Some(kind)) if !name.is_empty() => {
            format!("{} {name}", crate::i18n::kind_label(kind))
        }
        (Some(name), None) if !name.is_empty() => name.to_string(),
        _ => crate::i18n::t("Подписка").to_string(),
    };
    match job.kind {
        JobKind::Sync => (
            crate::i18n::t_seq("Обновление · {}", &[&sub_label]),
            format!(
                "{} · {}",
                crate::i18n::job_kind(job.kind),
                crate::i18n::t("синхронизация ленты")
            ),
        ),
        JobKind::Download => (
            job.display_title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .map(|s| truncate_text(s.as_str(), 70))
                .unwrap_or_else(|| crate::i18n::t("Загрузка видео").into()),
            format!("{} · {sub_label}", crate::i18n::job_kind(job.kind)),
        ),
        JobKind::Watermark => (
            job.display_title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .map(|s| truncate_text(s.as_str(), 70))
                .unwrap_or_else(|| crate::i18n::t("Удаление водяного знака").into()),
            format!("{} · {sub_label}", crate::i18n::job_kind(job.kind)),
        ),
        _ => (crate::i18n::job_kind(job.kind).to_string(), sub_label),
    }
}
