//! Centered modal dialogs: add subscription, media inspector and confirmation.

use crate::i18n;

use crate::app::{ConfirmState, TikLoadApp};
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Rect, Sense,
    Stroke, Ui, pos2, vec2,
};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use tokload_core::{
    JobState, MediaItem, MediaStatus, SubscriptionKind, ToastLevel, target::parse_target,
};

fn modal_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::same(24))
        .shadow(p.modal_shadow())
}

fn modal_title(ui: &mut Ui, p: &Palette, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(rich(title, 21.0, Weight::DisplayBold, p.text));
            if let Some(sub) = subtitle {
                ui.add_space(1.0);
                ui.label(rich(sub, 12.8, Weight::Regular, p.text2));
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Add subscription dialog
// ---------------------------------------------------------------------------

pub fn add_dialog(app: &mut TikLoadApp, ctx: &Context, p: &Palette) {
    if !app.add_dialog.open {
        return;
    }
    let mut close = false;
    let mut submit = false;
    egui::Modal::new(Id::new("tikload-add-modal"))
        .frame(modal_frame(p))
        .backdrop_color(p.overlay)
        .show(ctx, |ui| {
            ui.set_width(540.0);
            ui.horizontal(|ui| {
                ui.label(rich(
                    crate::i18n::t("Новая подписка"),
                    22.0,
                    Weight::DisplayBold,
                    p.text,
                ));
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if icon_btn(
                        ui,
                        p,
                        ic::X,
                        30.0,
                        BtnKind::Ghost,
                        crate::i18n::t("Закрыть"),
                        true,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.add_space(18.0);

            let field_id = Id::new("tikload-add-input");
            let resp = text_field(
                ui,
                p,
                field_id.with("edit"),
                &mut app.add_dialog.input,
                crate::i18n::t("https://tiktok.com/@…  ·  @ник  ·  #хэштег"),
                Some(ic::LINK),
                None,
                48.0,
            );
            if app.add_dialog.focus_pending {
                resp.request_focus();
                app.add_dialog.focus_pending = false;
            }
            let parsed = if app.add_dialog.input.trim().is_empty() {
                None
            } else {
                parse_target(&app.add_dialog.input).ok()
            };
            ui.add_space(8.0);
            let mut enter_submit = false;
            if !app.add_dialog.input.trim().is_empty() {
                match &parsed {
                    Some(target) => {
                        let (icon, color, _label) = kind_visual(target.kind);
                        badge(
                            ui,
                            p,
                            &format!(
                                "{} · {}",
                                i18n::kind_label(target.kind),
                                target.display_name()
                            ),
                            with_alpha(color, 26),
                            color,
                            Some(icon),
                        );
                    }
                    None => {
                        ui.horizontal(|ui| {
                            badge(
                                ui,
                                p,
                                crate::i18n::t("Не удалось распознать"),
                                p.danger_soft,
                                p.danger,
                                Some(ic::WARNING),
                            );
                            ui.label(rich(
                                crate::i18n::t("Проверьте ссылку или введите @ник / #хэштег"),
                                12.0,
                                Weight::Regular,
                                p.text2,
                            ));
                        });
                    }
                }
            }
            ui.add_space(12.0);
            h_line_inline(ui, p);
            ui.add_space(4.0);
            toggle(
                ui,
                p,
                &mut app.add_dialog.uninterrupted,
                crate::i18n::t("Скачивать без пауз"),
                None,
                true,
            );
            toggle(
                ui,
                p,
                &mut app.add_dialog.pinned,
                crate::i18n::t("Закрепить и обновлять"),
                None,
                true,
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = parsed.is_some();
                if Btn::new(crate::i18n::t("Добавить и скачать"))
                    .icon(ic::DOWNLOAD_SIMPLE)
                    .kind(BtnKind::Primary)
                    .height(42.0)
                    .enabled(ok)
                    .show(ui, p)
                    .clicked()
                {
                    submit = true;
                }
                if Btn::new(crate::i18n::t("Отмена"))
                    .kind(BtnKind::Secondary)
                    .height(42.0)
                    .show(ui, p)
                    .clicked()
                {
                    close = true;
                }
                if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter_submit = true;
                }
            });
            if enter_submit && parsed.is_some() {
                submit = true;
            }
        });
    if close {
        app.add_dialog.open = false;
        app.add_dialog.input.clear();
    }
    if submit {
        let input = app.add_dialog.input.clone();
        let uninterrupted = app.add_dialog.uninterrupted;
        let pinned = app.add_dialog.pinned;
        app.add_dialog.open = false;
        app.add_dialog.input.clear();
        app.quick_add(&input, uninterrupted, pinned);
    }
}

fn h_line_inline(ui: &mut Ui, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.border);
}

pub fn kind_visual(kind: SubscriptionKind) -> (&'static str, Color32, &'static str) {
    match kind {
        SubscriptionKind::User => (
            ic::USER,
            Color32::from_rgb(0x2E, 0x6F, 0xD9),
            crate::i18n::t("Аккаунт"),
        ),
        SubscriptionKind::Hashtag => (
            ic::HASH,
            Color32::from_rgb(0x0E, 0xA5, 0x9C),
            crate::i18n::t("Хэштег"),
        ),
        SubscriptionKind::Sound => (
            ic::MUSIC_NOTE,
            Color32::from_rgb(0x7C, 0x5C, 0xE8),
            crate::i18n::t("Звук"),
        ),
        SubscriptionKind::Video => (
            ic::PLAY_CIRCLE,
            Color32::from_rgb(0xFE, 0x2C, 0x55),
            crate::i18n::t("Видео"),
        ),
        SubscriptionKind::Collection => (
            ic::STACK,
            Color32::from_rgb(0xDD, 0x84, 0x18),
            crate::i18n::t("Подборка"),
        ),
        SubscriptionKind::Liked => (
            ic::HEART,
            Color32::from_rgb(0xD1, 0x3E, 0x3E),
            crate::i18n::t("Понравившиеся"),
        ),
        SubscriptionKind::Favorites => (
            ic::BOOKMARK,
            Color32::from_rgb(0xDD, 0x84, 0x18),
            crate::i18n::t("Избранное"),
        ),
        SubscriptionKind::Trending => (
            ic::FIRE,
            Color32::from_rgb(0xDD, 0x84, 0x18),
            crate::i18n::t("Тренды"),
        ),
    }
}

// ---------------------------------------------------------------------------
// Confirmation dialog
// ---------------------------------------------------------------------------

pub fn confirm_dialog(app: &mut TikLoadApp, ctx: &Context, p: &Palette) {
    let Some(mut state) = app.confirm.take() else {
        return;
    };
    let mut confirmed = false;
    let mut cancelled = false;
    let show_files_toggle = matches!(
        state.action,
        crate::app::ConfirmAction::DeleteSubscription(_)
            | crate::app::ConfirmAction::DeleteMedia(_)
    );
    let button_label = if state.confirm_label.is_empty() {
        crate::i18n::t("Удалить").to_string()
    } else {
        state.confirm_label.clone()
    };
    let title = state.title.clone();
    let message = state.message.clone();
    let danger = state.danger;
    egui::Modal::new(Id::new("tikload-confirm-modal"))
        .frame(modal_frame(p))
        .backdrop_color(p.overlay)
        .show(ctx, |ui| {
            ui.set_width(420.0);
            let (rect, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
            let (fg, bg, icon) = if danger {
                (p.danger, p.danger_soft, ic::WARNING)
            } else {
                (p.warning, p.warning_soft, ic::QUESTION)
            };
            icon_tile(ui, rect, icon, fg, bg, 23.0);
            ui.add_space(12.0);
            ui.label(rich(&title, 19.5, Weight::DisplayBold, p.text));
            ui.add_space(5.0);
            ui.add(egui::Label::new(rich(&message, 13.2, Weight::Regular, p.text2)).wrap());
            if show_files_toggle {
                ui.add_space(10.0);
                let label = if matches!(
                    state.action,
                    crate::app::ConfirmAction::DeleteSubscription(_)
                ) {
                    crate::i18n::t("Удалить также папку с видео этой подписки")
                } else {
                    crate::i18n::t("Удалить сам файл с диска")
                };
                toggle(ui, p, &mut state.delete_files, label, None, true);
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Btn::new(&button_label)
                        .icon(ic::TRASH)
                        .kind(if danger {
                            BtnKind::Danger
                        } else {
                            BtnKind::Primary
                        })
                        .height(40.0)
                        .show(ui, p)
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if Btn::new(crate::i18n::t("Отмена"))
                        .kind(BtnKind::Secondary)
                        .height(40.0)
                        .show(ui, p)
                        .clicked()
                    {
                        cancelled = true;
                    }
                });
            });
        });
    if confirmed {
        app.execute_confirm(state);
    } else if !cancelled {
        app.confirm = Some(state);
    }
}

// ---------------------------------------------------------------------------
// Media inspector
// ---------------------------------------------------------------------------

enum MediaAction {
    Play,
    OpenFolder,
    ToggleFavorite,
    EnqueueDownload,
    RemoveWatermark,
    CopyCaption,
    Delete,
}

pub fn media_modal(app: &mut TikLoadApp, ctx: &Context, p: &Palette) {
    let Some(item) = app.media_modal.clone() else {
        return;
    };
    let mut close = false;
    let mut action: Option<MediaAction> = None;

    let cover_key = format!("cover:{}", item.platform_id);
    let local = item.cover_path.clone().map(PathBuf::from);
    let tex = app.thumbs.texture(
        &cover_key,
        local,
        item.cover_url.clone(),
        app.engine.paths.cover_path(&item.platform_id),
        ctx,
    );
    let thread = app
        .data
        .jobs
        .iter()
        .find(|j| {
            j.media_id.as_deref() == Some(item.id.as_str())
                && matches!(j.state, JobState::Running | JobState::Queued)
        })
        .cloned();
    let exists = item.exists_on_disk();

    egui::Modal::new(Id::new("tikload-media-modal"))
        .frame(modal_frame(p))
        .backdrop_color(p.overlay)
        .show(ctx, |ui| {
            ui.set_width(800.0);
            // Header
            ui.horizontal(|ui| {
                let (icon, color, label) = match item.subscription_kind.unwrap_or(SubscriptionKind::Video) {
                    SubscriptionKind::Video | SubscriptionKind::Collection | SubscriptionKind::Liked | SubscriptionKind::Favorites | SubscriptionKind::Trending => (ic::PLAY_CIRCLE, p.accent, if item.kind == "photo" { crate::i18n::t("Фото") } else { crate::i18n::t("Видео") }),
                    SubscriptionKind::User => (ic::USER, Color32::from_rgb(0x2E, 0x6F, 0xD9), crate::i18n::t("Аккаунт")),
                    SubscriptionKind::Hashtag => (ic::HASH, p.teal, crate::i18n::t("Хэштег")),
                    SubscriptionKind::Sound => (ic::MUSIC_NOTE, Color32::from_rgb(0x7C, 0x5C, 0xE8), crate::i18n::t("Звук")),
                };
                badge(ui, p, label, with_alpha(color, 26), color, Some(icon));
                ui.label(rich(format_date(item.create_time), 12.8, Weight::Medium, p.text2));
                if item.is_favorite {
                    badge(ui, p, crate::i18n::t("В избранном"), p.warning_soft, p.warning, Some(ic::HEART));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_btn(ui, p, ic::X, 32.0, BtnKind::Ghost, crate::i18n::t("Закрыть"), true).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(14.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                // Cover preview 9:16
                let cover_w = 250.0;
                let cover_h = cover_w * 16.0 / 9.0;
                let (cover_rect, _) = ui.allocate_exact_size(vec2(cover_w, cover_h), Sense::hover());
                draw_cover(ui, p, cover_rect, 16.0, tex.as_ref(), &item.platform_id, if item.kind == "photo" { ic::IMAGE } else { ic::PLAY });
                // Status overlays
                if matches!(item.status, MediaStatus::Downloading | MediaStatus::Queued) {
                    let overlay = Rect::from_min_max(pos2(cover_rect.left(), cover_rect.bottom() - 58.0), cover_rect.max);
                    ui.painter().rect_filled(overlay, CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 }, Color32::from_black_alpha(150));
                    let track = Rect::from_min_max(pos2(cover_rect.left() + 14.0, cover_rect.bottom() - 20.0), pos2(cover_rect.right() - 14.0, cover_rect.bottom() - 14.0));
                    paint_progress(ui.painter(), track, p, if item.status == MediaStatus::Queued { Some(0.0) } else { Some(item.progress as f32) }, 6.0, p.accent, ui.input(|i| i.time));
                    ui.painter().text(pos2(cover_rect.left() + 14.0, cover_rect.bottom() - 34.0), Align2::LEFT_CENTER, if item.status == MediaStatus::Queued { crate::i18n::t("В очереди") } else { crate::i18n::t("Скачивается") }, font(12.0, Weight::SemiBold), Color32::WHITE);
                    ui.painter().text(pos2(cover_rect.right() - 14.0, cover_rect.bottom() - 34.0), Align2::RIGHT_CENTER, format!("{:.0}%", item.progress * 100.0), font(12.0, Weight::SemiBold), Color32::WHITE);
                } else if item.status == MediaStatus::Done && !exists {
                    let overlay = Rect::from_min_max(pos2(cover_rect.left(), cover_rect.bottom() - 40.0), cover_rect.max);
                    ui.painter().rect_filled(overlay, CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 }, Color32::from_black_alpha(165));
                    ui.painter().text(pos2(cover_rect.center().x, cover_rect.bottom() - 20.0), Align2::CENTER_CENTER, crate::i18n::t("Файл не найден на диске"), font(12.0, Weight::SemiBold), Color32::WHITE);
                } else if item.duration_ms.unwrap_or(0) > 0 {
                    let b = Rect::from_min_size(pos2(cover_rect.right() - 58.0, cover_rect.top() + 10.0), vec2(48.0, 22.0));
                    ui.painter().rect_filled(b, CornerRadius::same(7), Color32::from_black_alpha(160));
                    ui.painter().text(b.center(), Align2::CENTER_CENTER, format_duration(item.duration_ms), font(11.5, Weight::SemiBold), Color32::WHITE);
                }

                // Right column
                ui.vertical(|ui| {
                    let col_w = 480.0;
                    ui.set_width(col_w);
                    ui.label(rich(item.subscription_title.clone().unwrap_or_else(|| item.subscription_name.clone().unwrap_or_else(|| crate::i18n::t("Видео").into())), 12.8, Weight::SemiBold, p.accent));
                    ui.add_space(3.0);
                    // Description in a bounded scroll area.
                    egui::ScrollArea::vertical().id_salt("media-modal-desc").max_height(118.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.set_width(col_w - 8.0);
                        let text = if item.description.trim().is_empty() { crate::i18n::t("Без описания") } else { item.description.trim() };
                        ui.add(egui::Label::new(rich(text, 14.2, Weight::Medium, p.text)).wrap());
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(author) = item.author_name.as_deref().filter(|s| !s.is_empty()) {
                            badge(ui, p, &format!("@{author}"), p.surface2, p.text2, Some(ic::AT));
                        }
                        if !item.web_url.is_empty() {
                            if Btn::new(crate::i18n::t("Открыть в TikTok")).icon(ic::ARROW_SQUARE_OUT).kind(BtnKind::Link).height(24.0).font_size(12.0).show(ui, p).clicked() {
                                let _ = open::that(&item.web_url);
                            }
                        }
                    });
                    ui.add_space(10.0);
                    // Stats from metadata.
                    if let Some(stats) = item.metadata.get("stats") {
                        let views = stats.get("views").and_then(|v| v.as_i64()).unwrap_or(0);
                        let likes = stats.get("likes").and_then(|v| v.as_i64()).unwrap_or(0);
                        let comments = stats.get("comments").and_then(|v| v.as_i64()).unwrap_or(0);
                        if views > 0 || likes > 0 || comments > 0 {
                            ui.horizontal_wrapped(|ui| {
                                if views > 0 { badge(ui, p, &crate::i18n::t_seq("{} просмотров", &[&compact_number(views)]), p.surface2, p.text2, Some(ic::EYE)); }
                                if likes > 0 { badge(ui, p, &crate::i18n::t_seq("{} лайков", &[&compact_number(likes)]), p.surface2, p.text2, Some(ic::HEART)); }
                                if comments > 0 { badge(ui, p, &crate::i18n::t_seq("{} комментариев", &[&compact_number(comments)]), p.surface2, p.text2, Some(ic::CHAT_CIRCLE)); }
                            });
                            ui.add_space(8.0);
                        }
                    }
                    // Details table.
                    Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(13)).show(ui, |ui| {
                        ui.set_width(col_w - 26.0);
                        detail_row(ui, p, crate::i18n::t("Статус"), &status_text(&item), status_color(&item, p));
                        detail_row(ui, p, crate::i18n::t("Размер"), &item.file_size.map(format_bytes).unwrap_or_else(|| "—".into()), p.text);
                        detail_row(ui, p, crate::i18n::t("Разрешение"), item.resolution.as_deref().unwrap_or("—"), p.text);
                        detail_row(ui, p, crate::i18n::t("Длительность"), &format_duration(item.duration_ms), p.text);
                        detail_row(ui, p, crate::i18n::t("Скачано"), &format_datetime(item.downloaded_at), p.text);
                        if item.watermark_removed {
                            detail_row(ui, p, crate::i18n::t("Водяной знак"), crate::i18n::t("Удалён"), p.success);
                        } else if item.status == MediaStatus::Done {
                            detail_row(ui, p, crate::i18n::t("Водяной знак"), if item.has_watermark { crate::i18n::t("Есть") } else { crate::i18n::t("Отсутствует") }, if item.has_watermark { p.warning } else { p.success });
                        }
                        if let Some(name) = item.file_name.as_deref() {
                            detail_row(ui, p, crate::i18n::t("Файл"), &truncate_text(name, 42), p.text2);
                        }
                    });
                    if matches!(item.status, MediaStatus::Downloading | MediaStatus::Queued) {
                        ui.add_space(10.0);
                        let fraction = if item.status == MediaStatus::Queued { 0.0 } else { item.progress as f32 };
                        ui.horizontal(|ui| {
                            ui.label(rich(if item.status == MediaStatus::Queued { crate::i18n::t("Ожидает свободного потока").to_string() } else { format!("{:.0}%", item.progress * 100.0) }, 12.5, Weight::SemiBold, p.accent));
                            let sp = thread.as_ref().map(|j| j.speed_bps).unwrap_or(0);
                            if sp > 0 {
                                ui.label(rich(format!("· {}", format_speed(sp)), 12.5, Weight::Regular, p.text2));
                            }
                            if let (Some(done), Some(total)) = (Some(item.downloaded_bytes), item.total_bytes) {
                                if total > 0 {
                                    ui.label(rich(crate::i18n::t_seq("· {} из {}", &[&format_bytes(done), &format_bytes(total)]), 12.5, Weight::Regular, p.text2));
                                }
                            }
                        });
                        ui.add_space(4.0);
                        progress_bar(ui, p, fraction, col_w, 7.0, p.accent);
                    }
                    if let Some(err) = item.error.as_deref().filter(|e| !e.trim().is_empty()) {
                        ui.add_space(10.0);
                        Frame::new().fill(p.danger_soft).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(ui, |ui| {
                            ui.set_width(col_w - 20.0);
                            ui.horizontal_top(|ui| {
                                ui.label(icon_rich(ic::WARNING, 15.0, p.danger));
                                ui.add(egui::Label::new(rich(err, 12.0, Weight::Regular, p.danger)).wrap());
                            });
                        });
                    }
                    ui.add_space(12.0);
                    // Caption copy + folder link.
                    ui.horizontal(|ui| {
                        if Btn::new(crate::i18n::t("Копировать описание")).icon(ic::COPY).kind(BtnKind::Link).height(26.0).font_size(12.3).enabled(!item.description.trim().is_empty()).show(ui, p).clicked() {
                            action = Some(MediaAction::CopyCaption);
                        }
                        if exists {
                            if Btn::new(crate::i18n::t("Показать в папке")).icon(ic::FOLDER_OPEN).kind(BtnKind::Link).height(26.0).font_size(12.3).show(ui, p).clicked() {
                                action = Some(MediaAction::OpenFolder);
                            }
                        }
                    });
                });
            });
            ui.add_space(16.0);
            h_line_inline(ui, p);
            ui.add_space(12.0);

            // Action bar
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().item_spacing.y = 8.0;
                match item.status {
                    MediaStatus::Done if exists => {
                        if Btn::new(crate::i18n::t("Открыть видео")).icon(ic::PLAY).kind(BtnKind::Primary).height(40.0).show(ui, p).clicked() {
                            action = Some(MediaAction::Play);
                        }
                    }
                    MediaStatus::Done => {
                        if Btn::new(crate::i18n::t("Скачать заново")).icon(ic::ARROW_CLOCKWISE).kind(BtnKind::Primary).height(40.0).show(ui, p).clicked() {
                            action = Some(MediaAction::EnqueueDownload);
                        }
                    }
                    MediaStatus::Pending | MediaStatus::Failed | MediaStatus::Skipped => {
                        let label = if item.status == MediaStatus::Failed { crate::i18n::t("Повторить загрузку") } else { crate::i18n::t("Скачать сейчас") };
                        if Btn::new(label).icon(ic::DOWNLOAD_SIMPLE).kind(BtnKind::Primary).height(40.0).show(ui, p).clicked() {
                            action = Some(MediaAction::EnqueueDownload);
                        }
                    }
                    MediaStatus::Queued | MediaStatus::Downloading => {
                        ui.add_space(4.0);
                        spinner(ui, p, 16.0);
                        ui.label(rich(crate::i18n::t("Загрузка идёт…"), 13.0, Weight::Medium, p.text2));
                        ui.add_space(6.0);
                    }
                }
                let fav_label = if item.is_favorite { crate::i18n::t("Убрать из избранного") } else { crate::i18n::t("В избранное") };
                if Btn::new(fav_label).icon(if item.is_favorite { ic::HEART } else { ic::HEART }).kind(BtnKind::Secondary).height(40.0).show(ui, p).clicked() {
                    action = Some(MediaAction::ToggleFavorite);
                }
                if item.status == MediaStatus::Done && exists && !item.watermark_removed {
                    if Btn::new(crate::i18n::t("Убрать водяной знак")).icon(ic::SPARKLE).kind(BtnKind::Secondary).height(40.0).tooltip(crate::i18n::t("Обработка через FFmpeg (delogo). Оригинал сохранится рядом с очищенной копией.")).show(ui, p).clicked() {
                        action = Some(MediaAction::RemoveWatermark);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Btn::new(crate::i18n::t("Удалить")).icon(ic::TRASH).kind(BtnKind::DangerSoft).height(40.0).show(ui, p).clicked() {
                        action = Some(MediaAction::Delete);
                    }
                });
            });
        });

    if close {
        app.media_modal = None;
        return;
    }
    match action {
        Some(MediaAction::Play) => {
            if let Some(path) = item.file_path.as_deref() {
                if let Err(err) = open::that(path) {
                    app.toast(
                        ToastLevel::Error,
                        format!("{}: {err}", crate::i18n::t("Не удалось открыть видео")),
                    );
                }
            }
        }
        Some(MediaAction::OpenFolder) => {
            if let Some(path) = item
                .file_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).parent())
            {
                if let Err(err) = open::that(path) {
                    app.toast(
                        ToastLevel::Error,
                        format!("{}: {err}", crate::i18n::t("Не удалось открыть папку")),
                    );
                }
            }
        }
        Some(MediaAction::ToggleFavorite) => match app.engine.toggle_favorite(&item.id) {
            Ok(value) => {
                let mut updated = item.clone();
                updated.is_favorite = value;
                app.media_modal = Some(updated);
                app.data_dirty = true;
            }
            Err(err) => app.toast(ToastLevel::Error, format!("{err:#}")),
        },
        Some(MediaAction::EnqueueDownload) => match app.engine.retry_media(&item.id) {
            Ok(_) => {
                app.toast(
                    ToastLevel::Info,
                    crate::i18n::t("Видео поставлено в очередь"),
                );
                app.media_modal = None;
                app.data_dirty = true;
            }
            Err(err) => app.toast(ToastLevel::Error, format!("{err:#}")),
        },
        Some(MediaAction::RemoveWatermark) => {
            match app.engine.enqueue_watermark(&[item.id.clone()], 95) {
                Ok(0) => app.toast(
                    ToastLevel::Info,
                    crate::i18n::t("Это видео уже обработано или ещё не скачано"),
                ),
                Ok(_) => {
                    app.toast(
                        ToastLevel::Info,
                        crate::i18n::t(
                            "Удаление водяного знака поставлено в очередь (нужен FFmpeg)",
                        ),
                    );
                    app.media_modal = None;
                    app.data_dirty = true;
                }
                Err(err) => app.toast(ToastLevel::Error, format!("{err:#}")),
            }
        }
        Some(MediaAction::CopyCaption) => {
            ctx.copy_text(item.description.clone());
            app.toast(
                ToastLevel::Info,
                crate::i18n::t("Описание скопировано в буфер обмена"),
            );
        }
        Some(MediaAction::Delete) => {
            app.media_modal = None;
            app.confirm = Some(ConfirmState {
                title: crate::i18n::t("Удалить видео из библиотеки?").into(),
                message: crate::i18n::t_seq(
                    "Запись «{}» будет удалена. Файл на диске можно оставить или удалить вместе с записью.",
                    &[&truncate_text(item.display_title(), 80)],
                ),
                confirm_label: crate::i18n::t("Удалить").into(),
                danger: true,
                delete_files: true,
                action: crate::app::ConfirmAction::DeleteMedia(item.id.clone()),
            });
        }
        None => {}
    }
}

fn detail_row(ui: &mut Ui, p: &Palette, label: &str, value: &str, value_color: Color32) {
    ui.horizontal(|ui| {
        ui.set_height(23.0);
        ui.label(rich(label, 12.3, Weight::Regular, p.text3));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(rich(
                    truncate_text(value, 44),
                    12.3,
                    Weight::Medium,
                    value_color,
                ))
                .truncate(),
            );
        });
    });
}

fn status_text(item: &MediaItem) -> String {
    match item.status {
        MediaStatus::Done => crate::i18n::t("Готово").into(),
        MediaStatus::Downloading => crate::i18n::t_seq(
            "Скачивается · {}%",
            &[&format!("{:.0}", item.progress * 100.0)],
        ),
        MediaStatus::Queued => crate::i18n::t("В очереди").into(),
        MediaStatus::Pending => crate::i18n::t("Ожидает загрузки").into(),
        MediaStatus::Failed => crate::i18n::t("Ошибка").into(),
        MediaStatus::Skipped => crate::i18n::t("Пропущено").into(),
    }
}

fn status_color(item: &MediaItem, p: &Palette) -> Color32 {
    match item.status {
        MediaStatus::Done => p.success,
        MediaStatus::Downloading | MediaStatus::Queued => p.accent,
        MediaStatus::Pending => p.text2,
        MediaStatus::Failed => p.danger,
        MediaStatus::Skipped => p.text3,
    }
}

fn compact_number(n: i64) -> String {
    if n >= 1_000_000_000 {
        crate::i18n::t_seq("{} млрд", &[&format!("{:.1}", n as f64 / 1_000_000_000.0)])
    } else if n >= 1_000_000 {
        crate::i18n::t_seq("{} млн", &[&format!("{:.1}", n as f64 / 1_000_000.0)])
    } else if n >= 10_000 {
        crate::i18n::t_seq("{} тыс.", &[&format!("{:.0}", n as f64 / 1_000.0)])
    } else if n >= 1_000 {
        crate::i18n::t_seq("{} тыс.", &[&format!("{:.1}", n as f64 / 1_000.0)])
    } else {
        n.to_string()
    }
}
