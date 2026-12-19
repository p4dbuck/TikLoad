use crate::app::{ConfirmAction, ConfirmState, DetailFilter, TikLoadApp, page_header, scroll_page};
use crate::i18n;
use crate::modals::kind_visual;
use crate::pages::library::media_grid;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Margin, Rect, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use egui_phosphor::regular as ic;
use tokload_core::{AutoUpdateMode, Settings, SubscriptionKind, SubscriptionView, ToastLevel};

impl TikLoadApp {
    pub(crate) fn page_subscriptions(&mut self, ui: &mut Ui, p: &Palette) {
        if let Some(id) = self.subs_ui.detail_id.clone() {
            if self.selected_subscription().is_some() {
                scroll_page(ui, "page-subscription-detail", |ui| {
                    self.detail_view(ui, p, &id);
                });
                return;
            }
            self.subs_ui.detail_id = None;
        }

        // Fixed-height list page with virtualized rows for large subscription sets.
        egui::Frame::NONE
            .inner_margin(Margin {
                left: 30,
                right: 30,
                top: 24,
                bottom: 16,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                page_header(
                    ui,
                    p,
                    crate::i18n::t("Подписки"),
                    crate::i18n::t("Ваши подписки и коллекции."),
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
                        if Btn::new(crate::i18n::t("Обновить все"))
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

                // Filter bar.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().item_spacing.y = 8.0;
                    search_field(
                        ui,
                        p,
                        Id::new("subs-search"),
                        &mut self.subs_ui.search,
                        crate::i18n::t("Поиск по названию или @имени…"),
                        Some(286.0),
                    );
                    if choice_chip(
                        ui,
                        p,
                        crate::i18n::t("Все"),
                        self.subs_ui.kind_filter.is_none(),
                        None,
                    )
                    .clicked()
                    {
                        self.subs_ui.kind_filter = None;
                    }
                    for kind in [
                        SubscriptionKind::User,
                        SubscriptionKind::Hashtag,
                        SubscriptionKind::Sound,
                        SubscriptionKind::Video,
                        SubscriptionKind::Collection,
                    ] {
                        let (icon, _, label) = kind_visual(kind);
                        let text = match kind {
                            SubscriptionKind::User => crate::i18n::t("Аккаунты"),
                            SubscriptionKind::Hashtag => crate::i18n::t("Хэштеги"),
                            SubscriptionKind::Sound => crate::i18n::t("Звуки"),
                            SubscriptionKind::Video => crate::i18n::t("Видео"),
                            SubscriptionKind::Collection => crate::i18n::t("Подборки"),
                            _ => crate::i18n::kind_label(kind),
                        };
                        if choice_chip(
                            ui,
                            p,
                            text,
                            self.subs_ui.kind_filter == Some(kind),
                            Some(icon),
                        )
                        .clicked()
                        {
                            self.subs_ui.kind_filter = if self.subs_ui.kind_filter == Some(kind) {
                                None
                            } else {
                                Some(kind)
                            };
                        }
                        let _ = label;
                    }
                });
                ui.add_space(12.0);

                let query = self.subs_ui.search.trim().to_lowercase();
                let kind_filter = self.subs_ui.kind_filter;
                let filtered: Vec<SubscriptionView> = self
                    .data
                    .subscriptions
                    .iter()
                    .filter(|v| {
                        if let Some(k) = kind_filter {
                            if v.subscription.kind != k {
                                return false;
                            }
                        }
                        if query.is_empty() {
                            return true;
                        }
                        v.subscription.name.to_lowercase().contains(&query)
                            || v.subscription.title.to_lowercase().contains(&query)
                            || v.subscription.folder_name.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect();

                if self.data.subscriptions.is_empty() {
                    if empty_card(
                        ui,
                        p,
                        ic::USER_SQUARE,
                        crate::i18n::t("Пока нет подписок"),
                        crate::i18n::t("Добавьте аккаунт, хэштег, звук или ссылку на видео."),
                        Some((crate::i18n::t("Добавить подписку"), ic::PLUS)),
                    ) {
                        self.add_dialog.open = true;
                        self.add_dialog.focus_pending = true;
                    }
                } else if filtered.is_empty() {
                    if empty_card(
                        ui,
                        p,
                        ic::MAGNIFYING_GLASS,
                        crate::i18n::t("Подписки не найдены"),
                        crate::i18n::t("Измените поисковый запрос или выберите другой тип."),
                        Some((
                            crate::i18n::t("Сбросить фильтры"),
                            ic::ARROW_COUNTER_CLOCKWISE,
                        )),
                    ) {
                        self.subs_ui.search.clear();
                        self.subs_ui.kind_filter = None;
                    }
                } else {
                    ui.label(rich(
                        crate::i18n::t_seq(
                            "Показано {} из {}",
                            &[
                                &format_count(filtered.len() as i64),
                                &i18n::plural(self.data.subscriptions.len() as i64, "subscription"),
                            ],
                        ),
                        12.0,
                        Weight::Regular,
                        p.text3,
                    ));
                    ui.add_space(8.0);
                    let row_h = 108.0;
                    let mut clicked_id: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("subs-list-scroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, filtered.len(), |ui, range| {
                            for idx in range {
                                if let Some(view) = filtered.get(idx) {
                                    if subscription_row(ui, self, p, view, row_h) {
                                        clicked_id = Some(view.subscription.id.clone());
                                    }
                                }
                            }
                        });
                    if let Some(id) = clicked_id {
                        self.subs_ui.detail_id = Some(id);
                        self.subs_ui.detail_filter = DetailFilter::All;
                        self.subs_ui.detail_search.clear();
                        self.data_dirty = true;
                    }
                }
            });
    }

    fn detail_view(&mut self, ui: &mut Ui, p: &Palette, id: &str) {
        let Some(view) = self.selected_subscription().cloned() else {
            return;
        };
        let sub = view.subscription.clone();

        // Back navigation.
        if Btn::new(crate::i18n::t("Все подписки"))
            .icon(ic::ARROW_LEFT)
            .kind(BtnKind::Ghost)
            .height(32.0)
            .font_size(13.0)
            .show(ui, p)
            .clicked()
        {
            self.subs_ui.detail_id = None;
            self.subs_ui.detail_search.clear();
            self.subs_ui.detail_filter = DetailFilter::All;
            self.data_dirty = true;
        }
        ui.add_space(8.0);

        // Header card.
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Action buttons live in their own top row so they never collide
            // with profile text at narrow widths or with long translations.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if icon_btn(
                    ui,
                    p,
                    ic::TRASH,
                    34.0,
                    BtnKind::DangerSoft,
                    crate::i18n::t("Удалить подписку"),
                    true,
                )
                .clicked()
                {
                    let name = view.display_name();
                    self.confirm = Some(ConfirmState {
                        title: crate::i18n::t("Удалить подписку?").into(),
                        message: crate::i18n::t_seq(
                            "Подписка {} и её записи в библиотеке будут удалены. Скачанные файлы останутся на диске.",
                            &[&name],
                        ),
                        confirm_label: crate::i18n::t("Удалить").into(),
                        danger: true,
                        delete_files: false,
                        action: ConfirmAction::DeleteSubscription(id.to_string()),
                    });
                }
                let pin_kind = if sub.pinned {
                    BtnKind::Soft
                } else {
                    BtnKind::Ghost
                };
                if icon_btn(
                    ui,
                    p,
                    ic::PUSH_PIN,
                    34.0,
                    pin_kind,
                    if sub.pinned {
                        crate::i18n::t("Открепить")
                    } else {
                        crate::i18n::t("Закрепить и обновлять автоматически")
                    },
                    true,
                )
                .clicked()
                {
                    match self.engine.toggle_pinned(id) {
                        Ok(value) => {
                            self.toast(
                                ToastLevel::Info,
                                if value {
                                    crate::i18n::t("Подписка закреплена")
                                } else {
                                    crate::i18n::t("Подписка откреплена")
                                },
                            );
                            self.data_dirty = true;
                        }
                        Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                    }
                }
                if icon_btn(
                    ui,
                    p,
                    ic::ARROW_SQUARE_OUT,
                    34.0,
                    BtnKind::Ghost,
                    crate::i18n::t("Открыть в TikTok"),
                    true,
                )
                .clicked()
                {
                    let _ = open::that(&sub.url);
                }
                if icon_btn(
                    ui,
                    p,
                    ic::FOLDER_OPEN,
                    34.0,
                    BtnKind::Ghost,
                    crate::i18n::t("Открыть папку подписки"),
                    true,
                )
                .clicked()
                {
                    let dir = self.engine.settings().output_dir.join(&sub.folder_name);
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(err) = open::that(&dir) {
                        self.toast(
                            ToastLevel::Error,
                            format!(
                                "{}: {err}",
                                crate::i18n::t("Не удалось открыть папку")
                            ),
                        );
                    }
                }
            });
            ui.add_space(10.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let avatar_key = format!("avatar:{}", sub.id);
                let tex = self.thumbs.texture(
                    &avatar_key,
                    None,
                    sub.avatar_url.clone(),
                    self.engine.paths.avatar_path(&sub.id),
                    ui.ctx(),
                );
                let name_for_avatar = sub.name.clone();
                let seed = sub.id.clone();
                let tex_ref = tex.as_ref();
                subscription_avatar(ui, p, sub.kind, &seed, &name_for_avatar, 72.0, tex_ref);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(rich(view.display_name(), 23.5, Weight::DisplayBold, p.text));
                        let (icon, color, label) = kind_visual(sub.kind);
                        badge(ui, p, label, with_alpha(color, 26), color, Some(icon));
                        if sub.pinned {
                            badge(
                                ui,
                                p,
                                crate::i18n::t("Закреплена"),
                                p.accent_soft,
                                p.accent,
                                Some(ic::PUSH_PIN),
                            );
                        }
                        let (text, bg, fg, pill_icon) =
                            header_status(&view, p, self.engine.settings().auto_update);
                        badge(ui, p, &text, bg, fg, Some(pill_icon));
                    });
                    if !sub.title.trim().is_empty()
                        && sub.title.to_lowercase() != view.display_name().to_lowercase()
                    {
                        ui.add_space(2.0);
                        ui.label(rich(truncate_text(&sub.title, 90), 13.2, Weight::Medium, p.text2));
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(icon_rich(ic::LINK, 13.0, p.text3));
                        if Btn::new(&truncate_text(&sub.url, 72))
                            .kind(BtnKind::Link)
                            .height(22.0)
                            .font_size(12.2)
                            .show(ui, p)
                            .clicked()
                        {
                            let _ = open::that(&sub.url);
                        }
                        if icon_btn(
                            ui,
                            p,
                            ic::COPY,
                            24.0,
                            BtnKind::Ghost,
                            crate::i18n::t("Копировать ссылку"),
                            true,
                        )
                        .clicked()
                        {
                            ui.ctx().copy_text(sub.url.clone());
                            self.toast(ToastLevel::Info, crate::i18n::t("Ссылка скопирована"));
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spacing_mut().item_spacing.y = 6.0;
                        badge(
                            ui,
                            p,
                            &i18n::plural(view.total, "video"),
                            p.surface2,
                            p.text2,
                            Some(ic::FILM_STRIP),
                        );
                        badge(
                            ui,
                            p,
                            &crate::i18n::t_seq("Готово {}", &[&format_count(view.done)]),
                            p.success_soft,
                            p.success,
                            Some(ic::CHECK_CIRCLE),
                        );
                        if view.active > 0 {
                            badge(
                                ui,
                                p,
                                &crate::i18n::t_seq("В работе {}", &[&format_count(view.active)]),
                                p.accent_soft,
                                p.accent,
                                Some(ic::DOWNLOAD_SIMPLE),
                            );
                        } else if view.pending > 0 {
                            badge(
                                ui,
                                p,
                                &crate::i18n::t_seq("Ожидает {}", &[&format_count(view.pending)]),
                                p.surface2,
                                p.text2,
                                Some(ic::CLOCK),
                            );
                        }
                        if view.failed > 0 {
                            badge(
                                ui,
                                p,
                                &crate::i18n::t_seq("Ошибки {}", &[&format_count(view.failed)]),
                                p.danger_soft,
                                p.danger,
                                Some(ic::WARNING),
                            );
                        }
                        if view.size_bytes > 0 {
                            badge(
                                ui,
                                p,
                                &format_bytes(view.size_bytes),
                                p.surface2,
                                p.text2,
                                Some(ic::HARD_DRIVES),
                            );
                        }
                        badge(
                            ui,
                            p,
                            &crate::i18n::t_seq(
                                "Проверено: {}",
                                &[&format_relative(sub.last_checked_at)],
                            ),
                            p.surface2,
                            p.text2,
                            Some(ic::CLOCK),
                        );
                    });
                });
            });

            if let Some(err) = sub.last_error.as_deref().filter(|e| !e.trim().is_empty()) {
                ui.add_space(12.0);
                egui::Frame::new().fill(p.danger_soft).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        ui.label(icon_rich(ic::WARNING, 15.0, p.danger));
                        ui.add(egui::Label::new(rich(crate::i18n::t_seq("Ошибка обновления: {}", &[err]), 12.2, Weight::Regular, p.danger)).wrap());
                    });
                });
            }

            ui.add_space(14.0);
            h_line(ui, p);
            ui.add_space(12.0);

            // Progress summary.
            ui.horizontal(|ui| {
                let label = if view.active > 25 {
                    crate::i18n::t("Идёт загрузка").to_string()
                } else if view.pending > 0 {
                    crate::i18n::t_seq("Ожидают загрузки: {}", &[&format_count(view.pending)])
                } else if view.total == 0 {
                    crate::i18n::t("Видео ещё не загружены").to_string()
                } else if view.failed > 0 {
                    crate::i18n::t_seq("Готово {} · ошибок {}", &[&format_count(view.done), &format_count(view.failed)])
                } else {
                    crate::i18n::t("Все видео сохранены").to_string()
                };
                ui.label(rich(label, 12.8, Weight::SemiBold, p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(rich(format!("{:.0}%", view.progress() * 100.0), 12.8, Weight::SemiBold, p.accent));
                    if view.total > 0 {
                        ui.label(rich(crate::i18n::t_seq("{} из {}", &[&format_count(view.done), &format_count(view.total)]), 12.2, Weight::Regular, p.text2));
                    }
                });
            });
            ui.add_space(6.0);
            let bar_w = ui.available_width();
            if view.active > 0 {
                progress_bar(ui, p, view.progress(), bar_w, 8.0, p.accent);
            } else {
                progress_bar(ui, p, view.progress(), bar_w, 8.0, if view.failed > 0 { p.warning } else { p.success });
            }

            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().item_spacing.y = 8.0;
                if Btn::new(crate::i18n::t("Обновить")).icon(ic::ARROWS_CLOCKWISE).kind(BtnKind::Primary).height(38.0).show(ui, p).clicked() {
                    match self.engine.sync_subscription(id, false) {
                        Ok(_) => {
                            self.toast(ToastLevel::Info, crate::i18n::t_seq("Обновляю {}…", &[&view.display_name()]));
                            self.data_dirty = true;
                        }
                        Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                    }
                }
                if view.pending > 0 {
                    let batch = self.engine.settings().batch_size.max(1) as usize;
                    let next = (view.pending as usize).min(batch);
                    let label = crate::i18n::t_seq("Скачать ещё {}", &[&format_count(next as i64)]);
                    if Btn::new(&label).icon(ic::DOWNLOAD_SIMPLE).kind(BtnKind::Secondary).height(38.0).show(ui, p).clicked() {
                        match self.engine.download_pending(id, Some(next), 90) {
                            Ok(n) => {
                                self.toast(ToastLevel::Info, crate::i18n::t_seq("В очередь добавлено: {}", &[&i18n::plural(n as i64, "video")]));
                                self.data_dirty = true;
                            }
                            Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                        }
                    }
                    if Btn::new(crate::i18n::t("Скачать всё")).icon(ic::DOWNLOAD).kind(BtnKind::Secondary).height(38.0).show(ui, p).clicked() {
                        match self.engine.download_pending(id, None, 95) {
                            Ok(n) => {
                                self.toast(ToastLevel::Info, if n > 5 { crate::i18n::t_seq("Загружаю оставшиеся видео: {}", &[&format_count(n as i64)]) } else { crate::i18n::t("Загружаю всё доступное").into() });
                                self.data_dirty = true;
                            }
                            Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                        }
                    }
                }
                let uninterrupted = sub.download_without_interruptions;
                if choice_chip(ui, p, crate::i18n::t("Без пауз"), uninterrupted, Some(ic::LIGHTNING)).clicked() {
                    match self.engine.set_download_without_interruptions(id, !uninterrupted) {
                        Ok(_) => {
                            self.toast(ToastLevel::Info, if !uninterrupted { crate::i18n::t("Подписка будет скачиваться без пауз") } else { crate::i18n::t("Включены паузы после каждого пакета видео") });
                            self.data_dirty = true;
                        }
                        Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                    }
                }
                if view.total > 0 {
                    // Batch info is quiet, secondary text aligned right.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(rich(crate::i18n::t_seq("Папка: {}", &[&sub.folder_name]), 12.0, Weight::Regular, p.text3));
                    });
                }
            });
        });

        ui.add_space(14.0);

        // Filters for this subscription's media.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.spacing_mut().item_spacing.y = 8.0;
            let filters = [
                DetailFilter::All,
                DetailFilter::Done,
                DetailFilter::Pending,
                DetailFilter::Failed,
                DetailFilter::Photos,
                DetailFilter::Favorites,
            ];
            for f in filters {
                let (label, icon) = match f {
                    DetailFilter::All => (
                        crate::i18n::t_seq("Все · {}", &[&format_count(view.total)]),
                        None,
                    ),
                    DetailFilter::Done => (
                        crate::i18n::t_seq("Готовые · {}", &[&format_count(view.done)]),
                        Some(ic::CHECK_CIRCLE),
                    ),
                    DetailFilter::Pending => (
                        crate::i18n::t_seq("Ожидают · {}", &[&format_count(view.pending)]),
                        Some(ic::CLOCK),
                    ),
                    DetailFilter::Failed => (
                        crate::i18n::t_seq("Ошибки · {}", &[&format_count(view.failed)]),
                        Some(ic::WARNING),
                    ),
                    DetailFilter::Photos => (crate::i18n::t("Фото").to_string(), Some(ic::IMAGE)),
                    DetailFilter::Favorites => {
                        (crate::i18n::t("Избранное").to_string(), Some(ic::HEART))
                    }
                };
                if choice_chip(ui, p, &label, self.subs_ui.detail_filter == f, icon).clicked() {
                    self.subs_ui.detail_filter = f;
                    self.data_dirty = true;
                }
            }
            let r = search_field(
                ui,
                p,
                Id::new("detail-search"),
                &mut self.subs_ui.detail_search,
                crate::i18n::t("Поиск в подписке…"),
                Some(230.0),
            );
            if r.changed() {
                self.data_dirty = true;
            }
        });
        ui.add_space(14.0);

        if self.data.library.is_empty() {
            if view.total == 0 {
                if empty_card(
                    ui,
                    p,
                    ic::DOWNLOAD_SIMPLE,
                    crate::i18n::t("Видео ещё не загружены"),
                    crate::i18n::t("Нажмите «Обновить», чтобы загрузить видео."),
                    Some((crate::i18n::t("Обновить сейчас"), ic::ARROWS_CLOCKWISE)),
                ) {
                    match self.engine.sync_subscription(id, false) {
                        Ok(_) => {
                            self.toast(
                                ToastLevel::Info,
                                crate::i18n::t_seq("Обновляю {}…", &[&view.display_name()]),
                            );
                            self.data_dirty = true;
                        }
                        Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                    }
                }
            } else {
                if empty_card(
                    ui,
                    p,
                    ic::MAGNIFYING_GLASS,
                    crate::i18n::t("В этой подборке ничего нет"),
                    crate::i18n::t("Нет видео по выбранному фильтру."),
                    Some((
                        crate::i18n::t("Сбросить фильтр"),
                        ic::ARROW_COUNTER_CLOCKWISE,
                    )),
                ) {
                    self.subs_ui.detail_filter = DetailFilter::All;
                    self.subs_ui.detail_search.clear();
                    self.data_dirty = true;
                }
            }
        } else {
            let clicked = media_grid(self, ui, p, 146.0, 15.0);
            if let Some(item) = clicked {
                self.open_media(&item);
            }
            if view.total > 500 {
                ui.label(rich(
                    crate::i18n::t_seq(
                        "Показаны последние 500 из {}",
                        &[&format_count(view.total)],
                    ),
                    12.0,
                    Weight::Regular,
                    p.text3,
                ));
            }
        }
    }
}

fn subscription_row(
    ui: &mut Ui,
    app: &mut TikLoadApp,
    p: &Palette,
    view: &SubscriptionView,
    row_h: f32,
) -> bool {
    let width = ui.available_width();
    let card = Rect::from_min_size(ui.cursor().min, vec2(width, row_h - 10.0));
    ui.allocate_rect(
        Rect::from_min_size(card.min, vec2(width, row_h)),
        Sense::hover(),
    );
    let resp = ui
        .interact(
            card,
            Id::new(("sub-row", &view.subscription.id)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let sub = &view.subscription;
    if ui.is_rect_visible(card) {
        ui.painter().rect_filled(
            card,
            CornerRadius::same(16),
            if hovered { p.hover } else { p.surface },
        );
        ui.painter().rect_stroke(
            card.shrink(0.5),
            CornerRadius::same(16),
            Stroke::new(1.0, if hovered { p.border_strong } else { p.border }),
            StrokeKind::Inside,
        );

        // Avatar (cached remote image or initial letter).
        let avatar_key = format!("avatar:{}", sub.id);
        let tex = app.thumbs.texture(
            &avatar_key,
            None,
            sub.avatar_url.clone(),
            app.engine.paths.avatar_path(&sub.id),
            &ui.ctx().clone(),
        );
        let avatar_rect = Rect::from_min_size(
            pos2(card.left() + 20.0, card.center().y - 26.0),
            vec2(52.0, 52.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(avatar_rect), |ui| {
            subscription_avatar(ui, p, sub.kind, &sub.id, &sub.name, 52.0, tex.as_ref());
        });

        let text_x = card.left() + 88.0;
        let right_block = 178.0;
        let text_w = (card.width() - 88.0 - right_block - 26.0).max(120.0);

        // Title line: pin + @name + optional title.
        let mut x = text_x;
        if sub.pinned {
            let pin_rect = Rect::from_min_size(pos2(x, card.top() + 15.0), vec2(18.0, 20.0));
            ui.painter().text(
                pin_rect.center(),
                Align2::CENTER_CENTER,
                ic::PUSH_PIN,
                icon_font(13.5),
                p.accent,
            );
            x += 20.0;
        }
        let display = view.display_name();
        let display = truncate_text(&display, ((text_w - (x - text_x)) / 8.2).max(8.0) as usize);
        let title_galley =
            ui.painter()
                .layout_no_wrap(display.clone(), font(15.5, Weight::SemiBold), p.text);
        let title_w = title_galley.size().x;
        ui.painter()
            .galley(pos2(x, card.top() + 14.5), title_galley, p.text);
        x += title_w + 9.0;
        let secondary = sub.title.trim();
        if !secondary.is_empty()
            && secondary.to_lowercase() != view.display_name().to_lowercase()
            && x < text_x + text_w - 50.0
        {
            let room = ((text_x + text_w - x) / 6.3).max(4.0) as usize;
            ui.painter().text(
                pos2(x, card.top() + 25.5),
                Align2::LEFT_CENTER,
                truncate_text(secondary, room),
                font(12.5, Weight::Regular),
                p.text2,
            );
        }

        // Meta line.
        let meta_y = card.top() + 48.0;
        let meta = if let Some(err) = sub.last_error.as_deref().filter(|e| !e.trim().is_empty()) {
            format!(
                "{} · {}",
                crate::i18n::kind_label(sub.kind),
                truncate_text(err, 54)
            )
        } else {
            let mut parts: Vec<String> = vec![crate::i18n::kind_label(sub.kind).to_string()];
            parts.push(i18n::plural(view.total, "video"));
            if view.active > 0 {
                parts.push(crate::i18n::t_seq(
                    "в работе {}",
                    &[&view.active.to_string()],
                ));
            } else if view.done > 0 || view.total > 0 {
                parts.push(crate::i18n::t_seq("готово {}", &[&format_count(view.done)]));
            }
            if view.size_bytes > 0 {
                parts.push(format_bytes(view.size_bytes));
            }
            parts.push(format_relative(sub.last_checked_at));
            parts.join(" · ")
        };
        let meta_color = if sub.last_error.is_some() {
            p.danger
        } else {
            p.text2
        };
        ui.painter().text(
            pos2(text_x, meta_y),
            Align2::LEFT_CENTER,
            truncate_text(&meta, (text_w / 6.2).max(12.0) as usize),
            font(12.3, Weight::Regular),
            meta_color,
        );

        // Progress line.
        let bar_y = card.bottom() - 21.0;
        let bar_rect = Rect::from_min_max(
            pos2(text_x, bar_y - 3.0),
            pos2(text_x + text_w, bar_y + 3.0),
        );
        let color = if view.failed > 0 && view.active == 0 {
            p.warning
        } else if view.active > 0 {
            p.accent
        } else {
            p.success
        };
        paint_progress(
            ui.painter(),
            bar_rect,
            p,
            Some(view.progress()),
            6.0,
            color,
            ui.input(|i| i.time),
        );

        // Right status block.
        let (status_text, bg, fg, icon) = row_status(view, p);
        let fnt = font(11.8, Weight::SemiBold);
        let tw = ui
            .painter()
            .layout_no_wrap(status_text.clone(), fnt.clone(), fg)
            .size()
            .x;
        let bw = tw + 16.0 + 19.0;
        let pill = Rect::from_min_size(
            pos2(card.right() - 48.0 - bw, card.top() + 18.0),
            vec2(bw, 26.0),
        );
        ui.painter().rect_filled(pill, CornerRadius::same(13), bg);
        ui.painter().text(
            pos2(pill.left() + 15.0, pill.center().y),
            Align2::CENTER_CENTER,
            icon,
            icon_font(13.0),
            fg,
        );
        ui.painter().text(
            pos2(pill.left() + 25.0, pill.center().y - 0.2),
            Align2::LEFT_CENTER,
            status_text,
            fnt,
            fg,
        );
        ui.painter().text(
            pos2(card.right() - 26.0, card.center().y),
            Align2::CENTER_CENTER,
            if hovered {
                ic::ARROW_RIGHT
            } else {
                ic::CARET_RIGHT
            },
            icon_font(15.0),
            if hovered { p.accent } else { p.text3 },
        );
    }
    resp.clicked()
}

fn kind_label(kind: SubscriptionKind) -> &'static str {
    match kind {
        SubscriptionKind::User => crate::i18n::t("Аккаунт"),
        SubscriptionKind::Hashtag => crate::i18n::t("Хэштег"),
        SubscriptionKind::Sound => crate::i18n::t("Звук"),
        SubscriptionKind::Video => crate::i18n::t("Видео"),
        SubscriptionKind::Collection => crate::i18n::t("Подборка"),
        SubscriptionKind::Liked => crate::i18n::t("Понравившиеся"),
        SubscriptionKind::Favorites => crate::i18n::t("Избранное"),
        SubscriptionKind::Trending => crate::i18n::t("Тренды"),
    }
}

fn row_status(view: &SubscriptionView, p: &Palette) -> (String, Color32, Color32, &'static str) {
    let sub = &view.subscription;
    if sub
        .last_error
        .as_deref()
        .map(|e| !e.trim().is_empty())
        .unwrap_or(false)
        && view.active == 0
    {
        (
            crate::i18n::t("Ошибка").into(),
            p.danger_soft,
            p.danger,
            ic::WARNING,
        )
    } else if view.active > 0 {
        (
            crate::i18n::t_seq("Загрузка · {}", &[&format_count(view.active)]),
            p.accent_soft,
            p.accent,
            ic::DOWNLOAD_SIMPLE,
        )
    } else if view.total == 0 {
        (
            crate::i18n::t("Ожидает").into(),
            p.surface2,
            p.text2,
            ic::CLOCK,
        )
    } else if view.pending > 0 || view.failed > 0 {
        (
            crate::i18n::t_seq("Пауза · {}", &[&format_count(view.pending + view.failed)]),
            p.surface2,
            p.text2,
            ic::PAUSE,
        )
    } else if sub.fully_downloaded || view.done >= view.total {
        (
            crate::i18n::t("Готово").into(),
            p.success_soft,
            p.success,
            ic::CHECK_CIRCLE,
        )
    } else {
        (
            crate::i18n::t("Ожидает").into(),
            p.surface2,
            p.text2,
            ic::CLOCK,
        )
    }
}

fn header_status(
    view: &SubscriptionView,
    p: &Palette,
    mode: AutoUpdateMode,
) -> (String, Color32, Color32, &'static str) {
    let sub = &view.subscription;
    if sub
        .last_error
        .as_deref()
        .map(|e| !e.trim().is_empty())
        .unwrap_or(false)
        && view.active == 0
    {
        return (
            crate::i18n::t("Ошибка обновления").into(),
            p.danger_soft,
            p.danger,
            ic::WARNING,
        );
    }
    if view.active > 0 {
        return (
            crate::i18n::t_seq("Загружается · {}", &[&format_count(view.active)]),
            p.accent_soft,
            p.accent,
            ic::DOWNLOAD_SIMPLE,
        );
    }
    if sub.pinned && mode != AutoUpdateMode::Disabled {
        return (
            crate::i18n::t("Автообновление включено").into(),
            p.teal_soft,
            p.teal,
            ic::ARROWS_CLOCKWISE,
        );
    }
    if sub.auto_update == Some(true) && mode != AutoUpdateMode::Disabled {
        return (
            crate::i18n::t("Автообновление включено").into(),
            p.teal_soft,
            p.teal,
            ic::ARROWS_CLOCKWISE,
        );
    }
    (
        crate::i18n::t("Готово").into(),
        p.success_soft,
        p.success,
        ic::CHECK_CIRCLE,
    )
}

// Keep imports used by future settings-aware helpers from flagging as unused.
#[allow(dead_code)]
fn _keep(_s: &Settings) {}
