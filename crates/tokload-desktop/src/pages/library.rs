use crate::app::{ExportKind, LibFilter, TikLoadApp, page_header, scroll_page};
use crate::i18n;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use tokload_core::{MediaItem, MediaStatus, SubscriptionKind, ToastLevel};

pub(crate) fn grid_cols(available: f32, min_card_w: f32, gap: f32) -> usize {
    (((available + gap) / (min_card_w + gap)).floor() as usize).clamp(2, 8)
}

/// Responsive grid of media cards. Clicking a card returns the clicked item so
/// the caller can open the inspector modal. Items are cloned up-front so
/// thumbnail loading may borrow the app mutably without aliasing the slice.
pub(crate) fn media_grid(
    app: &mut TikLoadApp,
    ui: &mut Ui,
    p: &Palette,
    min_card_w: f32,
    gap: f32,
) -> Option<MediaItem> {
    let items = app.data.library.clone();
    if items.is_empty() {
        return None;
    }
    let available = ui.available_width();
    let cols = grid_cols(available, min_card_w, gap);
    let card_w = ((available - gap * (cols.saturating_sub(1)) as f32) / cols as f32)
        .floor()
        .max(80.0);
    let mut clicked: Option<MediaItem> = None;
    for chunk in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in chunk {
                if media_card(ui, app, p, item, card_w) {
                    clicked = Some(item.clone());
                }
            }
        });
        ui.add_space(16.0);
    }
    clicked
}

fn media_card(
    ui: &mut Ui,
    app: &mut TikLoadApp,
    p: &Palette,
    item: &MediaItem,
    width: f32,
) -> bool {
    let cover_h = (width * 16.0 / 9.0).round();
    let text_h = 50.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, cover_h + text_h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let cover = Rect::from_min_size(rect.min, vec2(width, cover_h));

    let key = format!("cover:{}", item.platform_id);
    let local = item.cover_path.clone().map(PathBuf::from);
    let ctx = ui.ctx().clone();
    let tex = app.thumbs.texture(
        &key,
        local,
        item.cover_url.clone(),
        app.engine.paths.cover_path(&item.platform_id),
        &ctx,
    );
    let center_icon = if item.kind == "photo" {
        ic::IMAGE
    } else {
        ic::PLAY
    };
    draw_cover(
        ui,
        p,
        cover,
        14.0,
        tex.as_ref(),
        &item.platform_id,
        center_icon,
    );

    // Top-left status / favorite badges.
    let mut left_x = cover.left() + 8.0;
    let top_y = cover.top() + 8.0;
    if item.is_favorite {
        let b = Rect::from_min_size(pos2(left_x, top_y), vec2(24.0, 24.0));
        ui.painter()
            .rect_filled(b, CornerRadius::same(8), Color32::from_black_alpha(155));
        ui.painter().text(
            b.center(),
            Align2::CENTER_CENTER,
            ic::HEART,
            icon_font(13.0),
            p.accent,
        );
        left_x += 28.0;
    }
    if item.watermark_removed {
        let b = Rect::from_min_size(pos2(left_x, top_y), vec2(24.0, 24.0));
        ui.painter()
            .rect_filled(b, CornerRadius::same(8), Color32::from_black_alpha(155));
        ui.painter().text(
            b.center(),
            Align2::CENTER_CENTER,
            ic::SPARKLE,
            icon_font(13.0),
            p.teal,
        );
    }

    match item.status {
        MediaStatus::Done => {
            if item.duration_ms.unwrap_or(0) > 0 {
                let label = format_duration(item.duration_ms);
                if label != "—" {
                    let b =
                        Rect::from_min_size(pos2(cover.right() - 52.0, top_y), vec2(44.0, 22.0));
                    ui.painter().rect_filled(
                        b,
                        CornerRadius::same(7),
                        Color32::from_black_alpha(165),
                    );
                    ui.painter().text(
                        b.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font(11.0, Weight::SemiBold),
                        Color32::WHITE,
                    );
                }
            }
        }
        MediaStatus::Downloading | MediaStatus::Queued => {
            let overlay = Rect::from_min_max(pos2(cover.left(), cover.bottom() - 46.0), cover.max);
            let tint = if p.dark {
                Color32::from_black_alpha(160)
            } else {
                Color32::from_black_alpha(145)
            };
            ui.painter().rect_filled(
                overlay,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 14,
                    se: 14,
                },
                tint,
            );
            let text = if item.status == MediaStatus::Queued {
                crate::i18n::t("В очереди").to_string()
            } else {
                format!("{:.0}%", item.progress * 100.0)
            };
            ui.painter().text(
                pos2(cover.left() + 11.0, cover.bottom() - 26.0),
                Align2::LEFT_CENTER,
                text,
                font(11.5, Weight::SemiBold),
                Color32::WHITE,
            );
            if item.status == MediaStatus::Downloading {
                let track = Rect::from_min_max(
                    pos2(cover.left() + 11.0, cover.bottom() - 13.0),
                    pos2(cover.right() - 11.0, cover.bottom() - 8.0),
                );
                paint_progress(
                    ui.painter(),
                    track,
                    p,
                    Some(item.progress as f32),
                    5.0,
                    p.accent,
                    0.0,
                );
            }
        }
        MediaStatus::Failed => {
            let b = Rect::from_min_size(pos2(cover.left() + 8.0, top_y), vec2(72.0, 24.0));
            ui.painter().rect_filled(b, CornerRadius::same(8), p.danger);
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                crate::i18n::t("Ошибка"),
                font(11.0, Weight::SemiBold),
                p.white,
            );
        }
        MediaStatus::Pending => {
            let b = Rect::from_min_size(pos2(cover.left() + 8.0, top_y), vec2(76.0, 24.0));
            ui.painter()
                .rect_filled(b, CornerRadius::same(8), Color32::from_black_alpha(165));
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                crate::i18n::t("Ожидает"),
                font(11.0, Weight::SemiBold),
                Color32::WHITE,
            );
        }
        MediaStatus::Skipped => {}
    }

    if hovered {
        let tint = if p.dark {
            Color32::from_black_alpha(70)
        } else {
            Color32::from_black_alpha(45)
        };
        ui.painter()
            .rect_filled(cover, CornerRadius::same(14), tint);
        let c = cover.center();
        ui.painter()
            .circle_filled(c, 23.0, with_alpha(Color32::WHITE, 238));
        let icon = match item.status {
            MediaStatus::Done => ic::PLAY,
            MediaStatus::Failed | MediaStatus::Pending | MediaStatus::Skipped => {
                ic::DOWNLOAD_SIMPLE
            }
            _ => ic::CLOCK,
        };
        ui.painter()
            .text(c, Align2::CENTER_CENTER, icon, icon_font(19.0), p.text);
        ui.painter().rect_stroke(
            cover.shrink(1.0),
            CornerRadius::same(13),
            Stroke::new(2.0, with_alpha(p.accent, 170)),
            StrokeKind::Inside,
        );
    }

    // Caption + meta.
    let title_y = cover.bottom() + 14.0;
    let max_chars = ((width - 2.0) / 6.6).max(8.0) as usize;
    let title = truncate_text(item.display_title(), max_chars);
    ui.painter().text(
        pos2(rect.left() + 1.0, title_y),
        Align2::LEFT_CENTER,
        title,
        font(12.8, Weight::Medium),
        if hovered { p.accent } else { p.text },
    );
    let sub_label = match item.subscription_kind {
        Some(SubscriptionKind::User) => {
            format!("@{}", item.subscription_name.clone().unwrap_or_default())
        }
        Some(SubscriptionKind::Hashtag) => {
            format!("#{}", item.subscription_name.clone().unwrap_or_default())
        }
        _ => item
            .author_name
            .as_ref()
            .map(|a| format!("@{a}"))
            .unwrap_or_else(|| {
                item.subscription_title
                    .clone()
                    .unwrap_or_else(|| crate::i18n::t("Видео").into())
            }),
    };
    let meta = format!("{} · {}", sub_label, format_date(item.create_time));
    let meta = truncate_text(&meta, ((width - 2.0) / 6.0).max(8.0) as usize);
    ui.painter().text(
        pos2(rect.left() + 1.0, title_y + 19.0),
        Align2::LEFT_CENTER,
        meta,
        font(11.2, Weight::Regular),
        p.text3,
    );

    resp.clicked()
}

impl TikLoadApp {
    pub(crate) fn page_library(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-library", |ui| {
            page_header(
                ui,
                p,
                crate::i18n::t("Библиотека"),
                crate::i18n::t("Сохранённые видео и фото."),
                |ui| {
                    if Btn::new(crate::i18n::t("Экспорт CSV"))
                        .icon(ic::EXPORT)
                        .kind(BtnKind::Secondary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        self.export_action(ExportKind::LibraryCsv);
                    }
                    if Btn::new(crate::i18n::t("Открыть папку"))
                        .icon(ic::FOLDER_OPEN)
                        .kind(BtnKind::Secondary)
                        .height(38.0)
                        .show(ui, p)
                        .clicked()
                    {
                        let dir = self.engine.settings().output_dir;
                        let _ = std::fs::create_dir_all(&dir);
                        if let Err(err) = open::that(&dir) {
                            self.toast(
                                ToastLevel::Error,
                                format!("{}: {err}", crate::i18n::t("Не удалось открыть папку")),
                            );
                        }
                    }
                },
            );

            // Toolbar: search + status chips + sort cycle.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().item_spacing.y = 8.0;
                let r = search_field(
                    ui,
                    p,
                    eframe::egui::Id::new("library-search"),
                    &mut self.library_ui.search,
                    crate::i18n::t("Поиск по описанию, автору, тегу…"),
                    Some(286.0),
                );
                if r.changed() {
                    self.data_dirty = true;
                }
                for filter in [
                    LibFilter::All,
                    LibFilter::Done,
                    LibFilter::Active,
                    LibFilter::Failed,
                    LibFilter::Favorites,
                ] {
                    let icon = match filter {
                        LibFilter::All => None,
                        LibFilter::Done => Some(ic::CHECK_CIRCLE),
                        LibFilter::Active => Some(ic::ARROWS_CLOCKWISE),
                        LibFilter::Failed => Some(ic::WARNING),
                        LibFilter::Favorites => Some(ic::HEART),
                    };
                    if choice_chip(
                        ui,
                        p,
                        filter.label(),
                        self.library_ui.filter == filter,
                        icon,
                    )
                    .clicked()
                    {
                        self.library_ui.filter = filter;
                        self.data_dirty = true;
                    }
                }
                let sort_label =
                    crate::i18n::t_seq("Сортировка: {}", &[self.library_ui.sort.label()]);
                if choice_chip(ui, p, &sort_label, false, Some(ic::SORT_ASCENDING)).clicked() {
                    self.library_ui.sort = self.library_ui.sort.next();
                    self.data_dirty = true;
                }
            });
            ui.add_space(14.0);

            if self.data.stats.media_total == 0 {
                if empty_card(
                    ui,
                    p,
                    ic::FILM_STRIP,
                    crate::i18n::t("Библиотека пока пуста"),
                    crate::i18n::t("Добавьте подписку — видео появятся здесь."),
                    Some((crate::i18n::t("Добавить подписку"), ic::PLUS)),
                ) {
                    self.add_dialog.open = true;
                    self.add_dialog.focus_pending = true;
                }
            } else if self.data.library.is_empty() {
                if empty_card(
                    ui,
                    p,
                    ic::MAGNIFYING_GLASS,
                    crate::i18n::t("Ничего не найдено"),
                    crate::i18n::t("Попробуйте изменить запрос или сбросить фильтры."),
                    Some((
                        crate::i18n::t("Сбросить фильтры"),
                        ic::ARROW_COUNTER_CLOCKWISE,
                    )),
                ) {
                    self.library_ui.search.clear();
                    self.library_ui.filter = LibFilter::All;
                    self.data_dirty = true;
                }
            } else {
                let clicked = media_grid(self, ui, p, 150.0, 16.0);
                if let Some(item) = clicked {
                    self.open_media(&item);
                }
                ui.add_space(2.0);
                ui.label(rich(
                    crate::i18n::t_seq(
                        "Показано {} из {}",
                        &[
                            &format_count(self.data.library.len() as i64),
                            &i18n::plural(self.data.stats.media_total, "video"),
                        ],
                    ),
                    12.0,
                    Weight::Regular,
                    p.text3,
                ));
            }
        });
    }
}
