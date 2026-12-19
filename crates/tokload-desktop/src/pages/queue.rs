use crate::app::{ConfirmAction, ConfirmState, Page, TikLoadApp, page_header, scroll_page};
use crate::i18n;
use crate::pages::dashboard::job_titles;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use tokload_core::{JobKind, JobState, QueueJob, ToastLevel};

enum JobAction {
    Cancel(i64),
    Retry(i64),
    OpenFolder(PathBuf),
    Details(String),
}

impl TikLoadApp {
    pub(crate) fn page_queue(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-queue", |ui| {
            let paused = self.engine.queue_paused();
            let stats = self.data.queue_stats.clone();
            let speed = self.live_speed();
            let active_count = stats.queued + stats.running;
            let finished_count = stats.done + stats.failed + stats.cancelled;
            page_header(
                ui,
                p,
                crate::i18n::t("Очередь"),
                crate::i18n::t("Активные и завершённые задания."),
                |ui| {
                    let pause_label = if paused {
                        crate::i18n::t("Продолжить")
                    } else {
                        crate::i18n::t("Пауза")
                    };
                    let pause_icon = if paused { ic::PLAY } else { ic::PAUSE };
                    if Btn::new(pause_label)
                        .icon(pause_icon)
                        .kind(if paused {
                            BtnKind::Primary
                        } else {
                            BtnKind::Secondary
                        })
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.toggle_queue_pause();
                    }
                    if Btn::new(crate::i18n::t("Очистить завершённые"))
                        .icon(ic::TRASH)
                        .kind(BtnKind::Secondary)
                        .height(38.0)
                        .enabled(finished_count > 0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.confirm = Some(ConfirmState {
                        title: crate::i18n::t("Очистить историю очереди?").into(),
                        message: crate::i18n::t("Завершённые, отменённые и неудавшиеся задания будут убраны из списка. Скачанные видео и подписки останутся на месте.").into(),
                        confirm_label: crate::i18n::t("Очистить").into(),
                        danger: false,
                        delete_files: false,
                        action: ConfirmAction::ClearFinished,
                    });
                    }
                },
            );

            if paused {
                egui::Frame::new()
                    .fill(p.warning_soft)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 14,
                        top: 10,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(icon_rich(ic::PAUSE, 18.0, p.warning));
                            ui.label(rich(
                                crate::i18n::t("Очередь на паузе"),
                                13.0,
                                Weight::Medium,
                                p.warning,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if Btn::new(crate::i18n::t("Продолжить"))
                                    .icon(ic::PLAY)
                                    .kind(BtnKind::Primary)
                                    .height(34.0)
                                    .show(ui, p)
                                    .clicked()
                                {
                                    self.toggle_queue_pause();
                                }
                            });
                        });
                    });
                ui.add_space(14.0);
            }

            // Queue statistics.
            let gap = 14.0;
            let w = ((ui.available_width() - gap * 3.0) / 4.0)
                .floor()
                .max(150.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                queue_stat(
                    ui,
                    p,
                    w,
                    ic::CLOCK,
                    p.teal,
                    p.teal_soft,
                    crate::i18n::t("В очереди"),
                    &format_count(stats.queued),
                    "",
                );
                queue_stat(
                    ui,
                    p,
                    w,
                    ic::ARROWS_CLOCKWISE,
                    p.accent,
                    p.accent_soft,
                    crate::i18n::t("Выполняется"),
                    &format_count(stats.running),
                    &if stats.running > 0 {
                        format!(
                            "{} · {}",
                            i18n::plural(stats.running, "stream"),
                            format_speed(speed)
                        )
                    } else {
                        String::new()
                    },
                );
                queue_stat(
                    ui,
                    p,
                    w,
                    ic::CHECK_CIRCLE,
                    p.success,
                    p.success_soft,
                    crate::i18n::t("Завершено"),
                    &format_count(stats.done),
                    "",
                );
                queue_stat(
                    ui,
                    p,
                    w,
                    ic::WARNING,
                    p.danger,
                    p.danger_soft,
                    crate::i18n::t("Ошибки"),
                    &format_count(stats.failed),
                    "",
                );
            });
            ui.add_space(18.0);

            // Tabs.
            let jobs_all_count = active_count + finished_count;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if choice_chip(
                    ui,
                    p,
                    &crate::i18n::t_seq("Активные · {}", &[&format_count(active_count)]),
                    !self.queue_show_finished,
                    Some(ic::ARROWS_CLOCKWISE),
                )
                .clicked()
                {
                    self.queue_show_finished = false;
                    self.data_dirty = true;
                }
                if choice_chip(
                    ui,
                    p,
                    &crate::i18n::t_seq("Все · {}", &[&format_count(jobs_all_count)]),
                    self.queue_show_finished,
                    Some(ic::LIST_BULLETS),
                )
                .clicked()
                {
                    self.queue_show_finished = true;
                    self.data_dirty = true;
                }
            });
            ui.add_space(10.0);

            let jobs: Vec<QueueJob> = self.data.jobs.clone();
            if jobs.is_empty() {
                let (title, subtitle, action) = if self.queue_show_finished {
                    (
                        crate::i18n::t("Завершённых заданий пока нет"),
                        crate::i18n::t("Здесь появится история загрузок."),
                        Some((crate::i18n::t("Новая подписка"), ic::PLUS)),
                    )
                } else if finished_count > 0 {
                    (
                        crate::i18n::t("Нет активных заданий"),
                        crate::i18n::t("Завершённые задания — во вкладке «Все»."),
                        None,
                    )
                } else {
                    (
                        crate::i18n::t("Очередь пуста"),
                        crate::i18n::t("Добавьте подписку, чтобы начать загрузку."),
                        Some((crate::i18n::t("Новая подписка"), ic::PLUS)),
                    )
                };
                if empty_card(ui, p, ic::LIST_CHECKS, title, subtitle, action) {
                    self.add_dialog.open = true;
                    self.add_dialog.focus_pending = true;
                }
            } else {
                let time = ui.input(|i| i.time);
                let mut action: Option<JobAction> = None;
                for job in &jobs {
                    if let Some(a) = job_row(ui, self, p, job, time) {
                        action = Some(a);
                    }
                    ui.add_space(8.0);
                }
                if let Some(action) = action {
                    match action {
                        JobAction::Cancel(id) => {
                            match self.engine.cancel_job(id) {
                                Ok(true) => {
                                    self.toast(ToastLevel::Info, crate::i18n::t("Задание отменено"))
                                }
                                Ok(false) => self.toast(
                                    ToastLevel::Warning,
                                    crate::i18n::t("Задание уже выполняется — отменить его нельзя"),
                                ),
                                Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                            }
                            self.data_dirty = true;
                        }
                        JobAction::Retry(id) => {
                            match self.engine.retry_job(id) {
                                Ok(true) => self.toast(
                                    ToastLevel::Info,
                                    crate::i18n::t("Задание возвращено в очередь"),
                                ),
                                _ => {}
                            }
                            self.data_dirty = true;
                        }
                        JobAction::OpenFolder(path) => {
                            if let Err(err) = open::that(path) {
                                self.toast(
                                    ToastLevel::Error,
                                    format!(
                                        "{}: {err}",
                                        crate::i18n::t("Не удалось открыть папку")
                                    ),
                                );
                            }
                        }
                        JobAction::Details(id) => self.open_media_by_id(&id),
                    }
                }
            }
            let _ = Page::Queue;
        });
    }
}

fn queue_stat(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    icon: &str,
    fg: Color32,
    bg: Color32,
    label: &str,
    value: &str,
    hint: &str,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 98.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(16), p.surface);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(16),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let tile = Rect::from_min_size(
        pos2(rect.left() + 16.0, rect.top() + 15.0),
        vec2(32.0, 32.0),
    );
    icon_tile(ui, tile, icon, fg, bg, 16.0);
    ui.painter().text(
        pos2(rect.left() + 56.0, rect.top() + 25.0),
        Align2::LEFT_CENTER,
        label,
        font(12.3, Weight::Medium),
        p.text2,
    );
    ui.painter().text(
        pos2(rect.left() + 56.0, rect.top() + 46.0),
        Align2::LEFT_CENTER,
        truncate_text(value, 16),
        font(23.0, Weight::DisplayBold),
        p.text,
    );
    if !hint.is_empty() {
        ui.painter().text(
            pos2(rect.left() + 17.0, rect.bottom() - 18.0),
            Align2::LEFT_CENTER,
            truncate_text(hint, 42),
            font(11.2, Weight::Regular),
            p.text3,
        );
    }
}

fn state_style(state: JobState, p: &Palette) -> (&'static str, Color32) {
    match state {
        JobState::Queued => (crate::i18n::t("В очереди"), p.text2),
        JobState::Running => (crate::i18n::t("Выполняется"), p.accent),
        JobState::Done => (crate::i18n::t("Готово"), p.success),
        JobState::Failed => (crate::i18n::t("Ошибка"), p.danger),
        JobState::Cancelled => (crate::i18n::t("Отменено"), p.text3),
    }
}

fn job_row(
    ui: &mut Ui,
    app: &mut TikLoadApp,
    p: &Palette,
    job: &QueueJob,
    time: f64,
) -> Option<JobAction> {
    let width = ui.available_width();
    let (card, resp) = ui.allocate_exact_size(vec2(width, 84.0), Sense::hover());
    if ui.is_rect_visible(card) {
        let bg = if resp.hovered() { p.hover } else { p.surface };
        ui.painter().rect_filled(card, CornerRadius::same(16), bg);
        ui.painter().rect_stroke(
            card.shrink(0.5),
            CornerRadius::same(16),
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );

        // Thumbnail / kind tile.
        let thumb_rect = Rect::from_min_size(
            pos2(card.left() + 14.0, card.center().y - 27.0),
            vec2(44.0, 54.0),
        );
        if job.kind == JobKind::Download {
            let platform_or_job = job
                .media_id
                .clone()
                .unwrap_or_else(|| format!("job-{}", job.id));
            let key = format!("cover-job:{}", platform_or_job);
            let cover = job.cover_url.clone();
            let local = None;
            let dest = app
                .engine
                .paths
                .covers_dir
                .join(format!("job-{}.jpg", platform_or_job));
            let ctx = ui.ctx().clone();
            let tex = if cover.is_some() {
                app.thumbs.texture(&key, local, cover, dest, &ctx)
            } else {
                None
            };
            draw_cover(
                ui,
                p,
                thumb_rect,
                10.0,
                tex.as_ref(),
                &platform_or_job,
                ic::PLAY,
            );
        } else {
            let (icon, fg, bg) = match job.kind {
                JobKind::Sync => (ic::ARROWS_CLOCKWISE, p.accent, p.accent_soft),
                JobKind::Watermark => (ic::SPARKLE, p.teal, p.teal_soft),
                _ => (ic::GEAR, p.text2, p.surface2),
            };
            icon_tile(ui, thumb_rect, icon, fg, bg, 20.0);
        }

        let text_x = card.left() + 72.0;
        let buttons_w = 74.0;
        let text_w = (card.width() - 72.0 - buttons_w - 26.0).max(180.0);
        let (title, base_sub) = job_titles(job);
        let (state_label, state_color) = state_style(job.state, p);
        ui.painter().text(
            pos2(text_x, card.top() + 24.0),
            Align2::LEFT_CENTER,
            truncate_text(&title, (text_w / 6.9).max(12.0) as usize),
            font(13.8, Weight::SemiBold),
            p.text,
        );

        // State + kind + target.
        let meta_x = text_x;
        let state_w = ui
            .painter()
            .layout_no_wrap(
                state_label.to_string(),
                font(11.8, Weight::SemiBold),
                state_color,
            )
            .size()
            .x;
        ui.painter()
            .circle_filled(pos2(meta_x + 4.0, card.top() + 45.0), 3.5, state_color);
        ui.painter().text(
            pos2(meta_x + 12.0, card.top() + 44.5),
            Align2::LEFT_CENTER,
            state_label,
            font(11.8, Weight::SemiBold),
            state_color,
        );
        ui.painter().text(
            pos2(meta_x + state_w + 22.0, card.top() + 44.5),
            Align2::LEFT_CENTER,
            truncate_text(
                &base_sub,
                ((text_w - state_w - 30.0) / 5.9).max(8.0) as usize,
            ),
            font(11.8, Weight::Regular),
            p.text2,
        );

        let is_active_download = job.kind == JobKind::Download
            && matches!(job.state, JobState::Running | JobState::Queued);
        let bottom_y = card.bottom() - 19.0;
        if is_active_download {
            let label_w = 120.0;
            let bar_w = (text_w - label_w - 10.0).max(60.0);
            let track = Rect::from_min_size(pos2(text_x, bottom_y - 3.0), vec2(bar_w, 6.0));
            let fraction = if job.state == JobState::Running {
                Some(job.progress as f32)
            } else {
                Some(0.0)
            };
            paint_progress(ui.painter(), track, p, fraction, 6.0, p.accent, time);
            let label = if job.state == JobState::Queued {
                crate::i18n::t("ждёт поток").to_string()
            } else if job.speed_bps > 0 {
                format!(
                    "{:.0}% · {}",
                    job.progress * 100.0,
                    format_speed(job.speed_bps)
                )
            } else {
                format!("{:.0}%", job.progress * 100.0)
            };
            ui.painter().text(
                pos2(text_x + text_w, bottom_y),
                Align2::RIGHT_CENTER,
                label,
                font(11.3, Weight::SemiBold),
                if job.state == JobState::Running {
                    p.accent
                } else {
                    p.text3
                },
            );
        } else if job.kind == JobKind::Sync && job.state == JobState::Running {
            let bar_w = (text_w * 0.55).max(80.0);
            let track = Rect::from_min_size(pos2(text_x, bottom_y - 3.0), vec2(bar_w, 6.0));
            paint_progress(ui.painter(), track, p, None, 6.0, p.accent, time);
            ui.painter().text(
                pos2(text_x + bar_w + 10.0, bottom_y),
                Align2::LEFT_CENTER,
                crate::i18n::t("собираю список видео…"),
                font(11.2, Weight::Regular),
                p.text3,
            );
        } else if job.state == JobState::Failed {
            let err = job
                .error
                .clone()
                .unwrap_or_else(|| crate::i18n::t("Неизвестная ошибка").into());
            ui.painter().text(
                pos2(text_x, bottom_y),
                Align2::LEFT_CENTER,
                truncate_text(&err, (text_w / 5.9).max(12.0) as usize),
                font(11.5, Weight::Regular),
                p.danger,
            );
        } else if let Some(msg) = job.message.as_deref().filter(|m| !m.is_empty()) {
            ui.painter().text(
                pos2(text_x, bottom_y),
                Align2::LEFT_CENTER,
                truncate_text(msg, (text_w / 5.9).max(12.0) as usize),
                font(11.5, Weight::Regular),
                if job.state == JobState::Cancelled {
                    p.text3
                } else {
                    p.text3
                },
            );
        }

        // Action buttons, placed over the card's right side in a child UI.
        let action_rect = Rect::from_min_size(
            pos2(card.right() - 12.0 - buttons_w, card.center().y - 16.0),
            vec2(buttons_w, 32.0),
        );
        let mut clicked: Option<JobAction> = None;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(action_rect)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                match job.state {
                    JobState::Queued => {
                        if icon_btn(
                            ui,
                            p,
                            ic::X,
                            30.0,
                            BtnKind::Ghost,
                            crate::i18n::t("Отменить задание"),
                            true,
                        )
                        .clicked()
                        {
                            clicked = Some(JobAction::Cancel(job.id));
                        }
                    }
                    JobState::Failed | JobState::Cancelled => {
                        if icon_btn(
                            ui,
                            p,
                            ic::ARROW_CLOCKWISE,
                            30.0,
                            BtnKind::Soft,
                            crate::i18n::t("Повторить задание"),
                            true,
                        )
                        .clicked()
                        {
                            clicked = Some(JobAction::Retry(job.id));
                        }
                    }
                    JobState::Done => {
                        if job.kind == JobKind::Download {
                            if let Some(path) = job
                                .file_path
                                .as_ref()
                                .map(PathBuf::from)
                                .filter(|p| p.is_file())
                            {
                                if icon_btn(
                                    ui,
                                    p,
                                    ic::FOLDER_OPEN,
                                    30.0,
                                    BtnKind::Ghost,
                                    crate::i18n::t("Показать файл в папке"),
                                    true,
                                )
                                .clicked()
                                {
                                    clicked = Some(JobAction::OpenFolder(path));
                                }
                            }
                        }
                    }
                    JobState::Running => {}
                }
                if let Some(mid) = job.media_id.as_ref().filter(|_| job.kind != JobKind::Sync) {
                    if icon_btn(
                        ui,
                        p,
                        ic::INFO,
                        30.0,
                        BtnKind::Ghost,
                        crate::i18n::t("Подробнее о видео"),
                        true,
                    )
                    .clicked()
                    {
                        clicked = Some(JobAction::Details(mid.clone()));
                    }
                }
            },
        );
        if let Some(action) = clicked {
            return Some(action);
        }
    }
    None
}
