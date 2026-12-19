use crate::app::{ConfirmAction, ConfirmState, TikLoadApp, page_header, scroll_page};
use crate::i18n::{self, t, t_seq};
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Layout, Margin, Sense, Stroke, StrokeKind, Ui,
    vec2,
};
use egui_phosphor::regular as ic;
use tokload_core::{SubscriptionKind, ToastLevel};

impl TikLoadApp {
    pub(crate) fn page_account(&mut self, ui: &mut Ui, p: &Palette) {
        scroll_page(ui, "page-account", |ui| {
            let account = self.engine.account();
            let subtitle = if account.is_some() {
                t("Понравившиеся и сохранённые видео вашего аккаунта.")
            } else {
                t("Войдите в TikTok, чтобы скачивать понравившиеся и сохранённые видео.")
            };
            page_header(ui, p, t("Аккаунт TikTok"), subtitle, |_ui| {});
            if let Some(acc) = account {
                self.account_profile(ui, p, &acc);
            } else {
                self.account_login(ui, p);
            }
        });
    }

    fn account_login(&mut self, ui: &mut Ui, p: &Palette) {
        let browser_missing = tokload_core::account::find_chromium_binary().is_none();
        let mut start = false;
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(vec2(540.0, 0.0), Layout::top_down(Align::Min), |ui| {
                card_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (tile, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                    icon_tile(ui, tile, ic::USER_CIRCLE, p.accent, p.accent_soft, 24.0);
                    ui.add_space(12.0);
                    ui.label(rich(t("Вход в TikTok"), 22.0, Weight::DisplayBold, p.text));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(rich(
                            t("Введите имя аккаунта и войдите в открывшемся окне браузера. Пароль вводится только на сайте TikTok."),
                            13.0,
                            Weight::Regular,
                            p.text2,
                        ))
                        .wrap(),
                    );
                    ui.add_space(16.0);
                    ui.label(rich(t("Имя аккаунта"), 12.5, Weight::Medium, p.text2));
                    ui.add_space(4.0);
                    let edit_id = Id::new("account-username");
                    let resp = text_field(
                        ui,
                        p,
                        edit_id.with("edit"),
                        &mut self.account_ui.username_input,
                        "@username",
                        Some(ic::AT),
                        None,
                        46.0,
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if browser_missing {
                        ui.add_space(10.0);
                        danger_note(
                            ui,
                            p,
                            t("Не найден Chrome, Chromium, Microsoft Edge или Brave. Установите один из браузеров или укажите cookies.txt в настройках."),
                        );
                    }
                    if let Some(err) = self.account_ui.last_error.clone() {
                        ui.add_space(10.0);
                        danger_note(ui, p, &err);
                    }
                    ui.add_space(14.0);
                    if self.account_ui.login_in_progress {
                        egui::Frame::new()
                            .fill(p.accent_soft)
                            .corner_radius(CornerRadius::same(13))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    spinner(ui, p, 18.0);
                                    ui.add(
                                        egui::Label::new(rich(
                                            t("Окно входа открыто в браузере. Войдите в аккаунт — окно закроется автоматически."),
                                            13.0,
                                            Weight::Medium,
                                            p.accent,
                                        ))
                                        .wrap(),
                                    );
                                });
                            });
                        ui.add_space(10.0);
                        if Btn::new(t("Отмена")).icon(ic::X).kind(BtnKind::Secondary).height(42.0).show(ui, p).clicked() {
                            self.cancel_account_login();
                        }
                    } else {
                        let can_login = !self.account_ui.username_input.trim().is_empty() && !browser_missing;
                        if Btn::new(t("Войти в TikTok"))
                            .icon(ic::ARROW_SQUARE_OUT)
                            .kind(BtnKind::Primary)
                            .height(46.0)
                            .enabled(can_login)
                            .show(ui, p)
                            .clicked()
                            || (enter && can_login)
                        {
                            start = true;
                        }
                    }
                });
            });
        });
        if start {
            self.start_account_login();
        }
    }

    fn account_profile(&mut self, ui: &mut Ui, p: &Palette, acc: &tokload_core::TikTokAccount) {
        // Profile header card.
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Session actions sit in their own row above the identity block so
            // long translations never overlap the account badges.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if Btn::new(t("Выйти"))
                    .icon(ic::SIGN_OUT)
                    .kind(BtnKind::DangerSoft)
                    .height(38.0)
                    .show(ui, p)
                    .clicked()
                {
                    self.confirm = Some(ConfirmState {
                        title: t("Выйти из аккаунта TikTok?").into(),
                        message: t("Сохранённые cookies будут удалены с этого компьютера. Скачанные видео и подписки останутся.").into(),
                        confirm_label: t("Выйти").into(),
                        danger: true,
                        delete_files: false,
                        action: ConfirmAction::LogoutAccount,
                    });
                }
                let label = if self.account_ui.checking {
                    t("Проверяю…")
                } else {
                    t("Проверить сессию")
                };
                if Btn::new(label)
                    .icon(ic::ARROW_CLOCKWISE)
                    .kind(BtnKind::Secondary)
                    .height(38.0)
                    .enabled(!self.account_ui.checking)
                    .show(ui, p)
                    .clicked()
                {
                    self.start_account_check();
                }
            });
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (rect, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                let (bg, accent) = seed_color(&acc.username, p.dark);
                ui.painter().circle_filled(rect.center(), 28.0, bg);
                let letter = acc
                    .username
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "T".into());
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    letter,
                    font(23.0, Weight::Bold),
                    accent,
                );
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(rich(
                        format!("@{}", acc.username),
                        22.0,
                        Weight::DisplayBold,
                        p.text,
                    ));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        let (label, bg, fg, icon) = match self.account_ui.check_result {
                            Some(true) => (
                                t("Сессия активна"),
                                p.success_soft,
                                p.success,
                                ic::CHECK_CIRCLE,
                            ),
                            Some(false) => (
                                t("Сессия истекла"),
                                p.danger_soft,
                                p.danger,
                                ic::WARNING,
                            ),
                            None => (
                                t("Аккаунт подключён"),
                                p.teal_soft,
                                p.teal,
                                ic::USER_CIRCLE,
                            ),
                        };
                        badge(ui, p, label, bg, fg, Some(icon));
                        if let Some(uid) = acc.user_id.as_deref() {
                            badge(ui, p, &format!("ID {uid}"), p.surface2, p.text2, None);
                        }
                        badge(
                            ui,
                            p,
                            &t_seq("Вход: {}", &[&format_datetime(Some(acc.logged_in_at))]),
                            p.surface2,
                            p.text2,
                            Some(ic::CLOCK),
                        );
                    });
                });
            });
        });

        ui.add_space(18.0);
        ui.label(rich(
            t("Видео аккаунта"),
            18.0,
            Weight::DisplaySemiBold,
            p.text,
        ));
        ui.add_space(10.0);

        let avail = ui.available_width();
        let gap = 14.0;
        let card_w = ((avail - gap) / 2.0).floor().max(260.0);
        let mut to_download: Option<SubscriptionKind> = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if collection_card(
                ui,
                p,
                card_w,
                &self.data.subscriptions,
                &acc.username,
                SubscriptionKind::Liked,
            )
            .0
            {
                to_download = Some(SubscriptionKind::Liked);
            }
            if collection_card(
                ui,
                p,
                card_w,
                &self.data.subscriptions,
                &acc.username,
                SubscriptionKind::Favorites,
            )
            .0
            {
                to_download = Some(SubscriptionKind::Favorites);
            }
        });
        if let Some(kind) = to_download {
            self.download_account_collection(kind);
        }
    }
}

fn danger_note(ui: &mut Ui, p: &Palette, text: &str) {
    let text = i18n::backend_text(text);
    egui::Frame::new()
        .fill(p.danger_soft)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(icon_rich(ic::WARNING, 15.1, p.danger));
                ui.add(egui::Label::new(rich(text, 12.2, Weight::Regular, p.danger)).wrap());
            });
        });
}

/// Draw one collection card. Returns `(download_requested, exists)`.
fn collection_card(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    subs: &[tokload_core::SubscriptionView],
    username: &str,
    kind: SubscriptionKind,
) -> (bool, bool) {
    let (title, description, icon, fg, bg) = match kind {
        SubscriptionKind::Liked => (
            t("Понравившиеся"),
            t("Видео, которые вы лайкнули в TikTok."),
            ic::HEART,
            p.accent,
            p.accent_soft,
        ),
        _ => (
            t("Сохранённые"),
            t("Видео, которые вы сохранили в TikTok."),
            ic::BOOKMARK,
            p.teal,
            p.teal_soft,
        ),
    };
    let existing = subs.iter().find(|v| {
        v.subscription.kind == kind && v.subscription.name.eq_ignore_ascii_case(username)
    });
    let mut clicked = false;
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(width - 42.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (tile, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                icon_tile(ui, tile, icon, fg, bg, 19.0);
                ui.label(rich(title, 17.0, Weight::DisplaySemiBold, p.text));
            });
            ui.add_space(8.0);
            ui.label(rich(description, 12.5, Weight::Regular, p.text2));
            ui.add_space(12.0);
            if let Some(view) = existing {
                ui.horizontal(|ui| {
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
                        &t_seq("Готово {}", &[&format_count(view.done)]),
                        p.success_soft,
                        p.success,
                        Some(ic::CHECK_CIRCLE),
                    );
                });
                ui.add_space(10.0);
                if Btn::new(t("Обновить"))
                    .icon(ic::ARROWS_CLOCKWISE)
                    .kind(BtnKind::Secondary)
                    .height(38.0)
                    .show(ui, p)
                    .clicked()
                {
                    clicked = true;
                }
            } else {
                if Btn::new(t("Скачать"))
                    .icon(ic::DOWNLOAD_SIMPLE)
                    .kind(BtnKind::Primary)
                    .height(38.0)
                    .show(ui, p)
                    .clicked()
                {
                    clicked = true;
                }
            }
        });
    });
    (clicked, existing.is_some())
}

// Keep unused imports referenced when this module is compiled on its own.
#[allow(dead_code)]
fn _unused(_: &mut Ui) {
    let _ = (
        i18n::language(),
        Color32::WHITE,
        Stroke::new(1.0, Color32::WHITE),
        StrokeKind::Inside,
        Sense::hover(),
        ToastLevel::Info,
    );
}
