//! Hand-painted native widgets. Using egui's painter directly keeps the visual
//! language consistent across Windows, macOS and Linux (no OS-dependent web
//! chrome, no browser engine) and gives crisp rounded cards, buttons and cover
//! placeholders.

use crate::theme::*;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout, Margin,
    Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use egui_phosphor::regular as ic;

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(20))
        .shadow(p.card_shadow())
}

pub fn flat_card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(20))
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Soft,
    Ghost,
    Danger,
    DangerSoft,
    Link,
}

#[derive(Debug, Clone)]
pub struct Btn<'a> {
    label: &'a str,
    icon: Option<&'a str>,
    kind: BtnKind,
    height: f32,
    width: Option<f32>,
    font_size: f32,
    enabled: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            kind: BtnKind::Secondary,
            height: 38.0,
            width: None,
            font_size: 13.5,
            enabled: true,
            tooltip: None,
        }
    }
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn kind(mut self, kind: BtnKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Width the button will occupy with its current label/icon (or the explicit width).
    pub fn natural_width(&self, ui: &Ui, p: &Palette) -> f32 {
        if let Some(w) = self.width {
            return w;
        }
        let icon_only = self.label.is_empty() && self.icon.is_some();
        if icon_only {
            return self.height;
        }
        let fnt = font(self.font_size, Weight::SemiBold);
        let text_color = self.colors(p, false, false, false).1;
        let text_w = if self.label.is_empty() {
            0.0
        } else {
            ui.painter()
                .layout_no_wrap(self.label.to_string(), fnt, text_color)
                .size()
                .x
        };
        let icon_size = (self.height * 0.46).clamp(15.0, 19.0);
        let icon_w = if self.icon.is_some() {
            icon_size + if self.label.is_empty() { 0.0 } else { 7.0 }
        } else {
            0.0
        };
        let pad = match self.kind {
            BtnKind::Link | BtnKind::Ghost => 8.0,
            _ => 15.0,
        };
        icon_w + text_w + pad * 2.0
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let enabled = self.enabled;
        let icon_only = self.label.is_empty() && self.icon.is_some();
        let fnt = font(self.font_size, Weight::SemiBold);
        let text_color = self.colors(p, false, false, false).1;
        let galley = if self.label.is_empty() {
            None
        } else {
            Some(
                ui.painter()
                    .layout_no_wrap(self.label.to_string(), fnt.clone(), text_color),
            )
        };
        let icon_size = (self.height * 0.46).clamp(15.0, 19.0);
        let icon_w = if self.icon.is_some() {
            icon_size + if self.label.is_empty() { 0.0 } else { 7.0 }
        } else {
            0.0
        };
        let text_w = galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let pad = match self.kind {
            BtnKind::Link | BtnKind::Ghost => 8.0,
            _ => 15.0,
        };
        let natural_w = if icon_only {
            self.height
        } else {
            icon_w + text_w + pad * 2.0
        };
        let width = self
            .width
            .unwrap_or(natural_w)
            .max(if icon_only { self.height } else { 0.0 });
        let (rect, resp) = ui.allocate_exact_size(
            vec2(width, self.height),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let resp = if enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        };
        if ui.is_rect_visible(rect) {
            let hovered = enabled && resp.hovered();
            let pressed = enabled && resp.is_pointer_button_down_on();
            let (bg, fg, border) = self.colors(p, hovered, pressed, false);
            let (bg, fg) = if enabled {
                (bg, fg)
            } else {
                (
                    self.colors(p, false, false, true).0,
                    self.colors(p, false, false, true).1,
                )
            };
            if bg.a() > 0 {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same((self.height * 0.28).min(13.0) as u8),
                    bg,
                );
            }
            if border.a() > 0 {
                ui.painter().rect_stroke(
                    rect.shrink(0.5),
                    CornerRadius::same((self.height * 0.28).min(13.0) as u8),
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
            }
            let content_w = icon_w + text_w;
            let start_x = rect.center().x - content_w / 2.0;
            if let Some(icon) = self.icon {
                ui.painter().text(
                    pos2(start_x + icon_size / 2.0, rect.center().y + 0.2),
                    Align2::CENTER_CENTER,
                    icon,
                    icon_font(icon_size),
                    fg,
                );
            }
            if self.label.is_empty() && galley.is_none() {
                // icon-only button
            } else {
                let text_x = start_x + icon_w;
                ui.painter().text(
                    pos2(text_x, rect.center().y - 0.2),
                    Align2::LEFT_CENTER,
                    self.label,
                    fnt,
                    fg,
                );
            }
            if self.kind == BtnKind::Link && hovered {
                let line_y = rect.center().y + self.font_size * 0.62;
                ui.painter().line_segment(
                    [
                        pos2(start_x + icon_w, line_y),
                        pos2(start_x + content_w, line_y),
                    ],
                    Stroke::new(1.0, fg),
                );
            }
        }
        if let Some(tip) = self.tooltip {
            resp.on_hover_text_at_pointer(tip)
        } else {
            resp
        }
    }

    fn colors(
        &self,
        p: &Palette,
        hovered: bool,
        pressed: bool,
        disabled: bool,
    ) -> (Color32, Color32, Color32) {
        if disabled {
            return match self.kind {
                BtnKind::Primary | BtnKind::Danger => (p.surface3, p.text3, Color32::TRANSPARENT),
                BtnKind::Link => (Color32::TRANSPARENT, p.text3, Color32::TRANSPARENT),
                _ => (p.surface2, p.text3, p.border),
            };
        }
        match self.kind {
            BtnKind::Primary => {
                let bg = if pressed {
                    p.accent_pressed
                } else if hovered {
                    p.accent_hover
                } else {
                    p.accent
                };
                (bg, p.white, Color32::TRANSPARENT)
            }
            BtnKind::Secondary => {
                let bg = if pressed {
                    p.surface3
                } else if hovered {
                    p.hover
                } else {
                    p.surface
                };
                (bg, p.text, if hovered { p.border_strong } else { p.border })
            }
            BtnKind::Soft => {
                let bg = if pressed {
                    p.accent_soft2
                } else if hovered {
                    p.accent_soft2
                } else {
                    p.accent_soft
                };
                (bg, p.accent, Color32::TRANSPARENT)
            }
            BtnKind::Ghost => {
                let bg = if pressed {
                    p.surface3
                } else if hovered {
                    p.surface2
                } else {
                    Color32::TRANSPARENT
                };
                (
                    bg,
                    if hovered { p.text } else { p.text2 },
                    Color32::TRANSPARENT,
                )
            }
            BtnKind::Danger => {
                let bg = if pressed {
                    p.danger.gamma_multiply(0.85)
                } else if hovered {
                    p.danger.gamma_multiply(0.92)
                } else {
                    p.danger
                };
                (bg, p.white, Color32::TRANSPARENT)
            }
            BtnKind::DangerSoft => {
                let bg = if hovered || pressed {
                    p.danger_soft
                } else {
                    with_alpha(p.danger, 22)
                };
                (bg, p.danger, Color32::TRANSPARENT)
            }
            BtnKind::Link => (
                Color32::TRANSPARENT,
                if hovered { p.accent_hover } else { p.accent },
                Color32::TRANSPARENT,
            ),
        }
    }
}

/// Square icon-only button.
pub fn icon_btn(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    size: f32,
    kind: BtnKind,
    tooltip: &str,
    enabled: bool,
) -> Response {
    Btn::new("")
        .icon(icon)
        .kind(kind)
        .height(size)
        .width(size)
        .font_size(16.0)
        .tooltip(tooltip)
        .enabled(enabled)
        .show(ui, p)
}

// ---------------------------------------------------------------------------
// Badges and pills
// ---------------------------------------------------------------------------

pub fn badge(
    ui: &mut Ui,
    _p: &Palette,
    text: &str,
    bg: Color32,
    fg: Color32,
    icon: Option<&str>,
) -> Response {
    let fnt = font(11.5, Weight::SemiBold);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), fnt.clone(), fg);
    let icon_w = if icon.is_some() { 14.0 } else { 0.0 };
    let width = galley.size().x + icon_w + if icon.is_some() { 5.0 } else { 0.0 } + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width.max(24.0), 24.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
        let mut x = rect.left() + 8.0;
        if let Some(icon) = icon {
            ui.painter().text(
                pos2(x + 6.0, rect.center().y),
                Align2::CENTER_CENTER,
                icon,
                icon_font(12.5),
                fg,
            );
            x += 14.0 + 5.0;
        }
        ui.painter().text(
            pos2(x, rect.center().y - 0.2),
            Align2::LEFT_CENTER,
            text,
            fnt,
            fg,
        );
    }
    resp
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    resp
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

pub fn progress_bar(
    ui: &mut Ui,
    p: &Palette,
    fraction: f32,
    width: f32,
    height: f32,
    color: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    paint_progress(
        ui.painter(),
        rect,
        p,
        Some(fraction.clamp(0.0, 1.0)),
        height,
        color,
        0.0,
    );
    resp
}

pub fn paint_progress(
    painter: &egui::Painter,
    rect: Rect,
    p: &Palette,
    fraction: Option<f32>,
    height: f32,
    color: Color32,
    time: f64,
) {
    let radius = CornerRadius::same((height / 2.0).round().min(20.0) as u8);
    painter.rect_filled(rect, radius, if p.dark { p.surface3 } else { p.surface2 });
    let f = match fraction {
        Some(v) => v.clamp(0.0, 1.0),
        None => {
            // Indeterminate sweep (30% wide) bouncing across the track.
            let t = (time * 0.55).fract() as f32;
            let sweep = 0.32f32;
            let pos = t * (1.0 + sweep) - sweep;
            let left = pos.max(0.0);
            let right = (pos + sweep).min(1.0);
            if right <= left {
                return;
            }
            let x0 = rect.left() + rect.width() * left;
            let x1 = rect.left() + rect.width() * right;
            let sweep_rect = Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom()));
            painter.rect_filled(sweep_rect.intersect(rect), radius, color);
            return;
        }
    };
    if f > 0.0 {
        let w = (rect.width() * f).max(height);
        let fill = Rect::from_min_size(rect.min, vec2(w.min(rect.width()), height));
        painter.rect_filled(fill, radius, color);
    }
}

// ---------------------------------------------------------------------------
// Toggle switch
// ---------------------------------------------------------------------------

pub fn toggle(
    ui: &mut Ui,
    p: &Palette,
    value: &mut bool,
    label: &str,
    description: Option<&str>,
    enabled: bool,
) -> Response {
    let height = if description.is_some() { 46.0 } else { 32.0 };
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let hovered = enabled && resp.hovered();
    if ui.is_rect_visible(rect) {
        if hovered {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(9), p.hover);
        }
        let sw = Rect::from_min_size(
            pos2(rect.left() + 4.0, rect.center().y - 11.0),
            vec2(38.0, 22.0),
        );
        let (track, thumb_x) = if *value {
            (
                if enabled {
                    p.accent
                } else {
                    with_alpha(p.accent, 90)
                },
                sw.right() - 11.0,
            )
        } else {
            (
                if p.dark { p.surface3 } else { p.border_strong },
                sw.left() + 11.0,
            )
        };
        ui.painter().rect_filled(sw, CornerRadius::same(11), track);
        ui.painter()
            .circle_filled(pos2(thumb_x, sw.center().y), 8.0, p.white);
        let text_color = if enabled { p.text } else { p.text3 };
        let label_room = ((rect.width() - 66.0) / 7.2).max(8.0) as usize;
        ui.painter().text(
            pos2(
                rect.left() + 54.0,
                if description.is_some() {
                    rect.center().y - 9.0
                } else {
                    rect.center().y - 0.5
                },
            ),
            Align2::LEFT_CENTER,
            truncate_text(label, label_room),
            font(13.5, Weight::Medium),
            text_color,
        );
        if let Some(desc) = description {
            let desc_room = ((rect.width() - 66.0) / 6.35).max(10.0) as usize;
            ui.painter().text(
                pos2(rect.left() + 54.0, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                truncate_text(desc, desc_room),
                font(12.0, Weight::Regular),
                p.text3,
            );
        }
    }
    if resp.clicked() && enabled {
        *value = !*value;
    }
    resp
}

/// Small switch without a label, for inline rows. Returns true if toggled.
pub fn mini_switch(ui: &mut Ui, p: &Palette, value: &mut bool, id: Id) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let (track, thumb_x) = if *value {
            (p.accent, rect.right() - 11.0)
        } else {
            (
                if p.dark { p.surface3 } else { p.border_strong },
                rect.left() + 11.0,
            )
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(11), track);
        ui.painter()
            .circle_filled(pos2(thumb_x, rect.center().y), 8.0, p.white);
    }
    let _ = id;
    if resp.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// Chips / segmented choices
// ---------------------------------------------------------------------------

pub fn choice_chip(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    selected: bool,
    icon: Option<&str>,
) -> Response {
    choice_chip_sized(ui, p, label, selected, icon, 32.0)
}

pub fn choice_chip_sized(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    selected: bool,
    icon: Option<&str>,
    height: f32,
) -> Response {
    let fnt = font(12.8, Weight::SemiBold);
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        fnt.clone(),
        if selected { p.accent } else { p.text2 },
    );
    let icon_w = if icon.is_some() { 15.0 } else { 0.0 };
    let width = galley.size().x + icon_w + if icon.is_some() { 5.0 } else { 0.0 } + 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            p.accent_soft
        } else if resp.hovered() {
            p.hover
        } else {
            p.surface2
        };
        let border = if selected {
            with_alpha(p.accent, 70)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same((height / 2.0) as u8), bg);
        if border.a() > 0 {
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                CornerRadius::same((height / 2.0) as u8),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }
        let fg = if selected { p.accent } else { p.text2 };
        let total = icon_w + galley.size().x;
        let x = rect.center().x - total / 2.0;
        if let Some(icon) = icon {
            ui.painter().text(
                pos2(x + 7.5, rect.center().y),
                Align2::CENTER_CENTER,
                icon,
                icon_font(13.0),
                fg,
            );
        }
        ui.painter().text(
            pos2(x + icon_w, rect.center().y - 0.2),
            Align2::LEFT_CENTER,
            label,
            fnt,
            fg,
        );
    }
    resp
}

/// Small custom stepper: `[-] value [+]` with optional suffix.
pub fn stepper_u32(
    ui: &mut Ui,
    p: &Palette,
    id: Id,
    value: &mut u32,
    min: u32,
    max: u32,
    step: u32,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if icon_btn(
            ui,
            p,
            ic::MINUS,
            28.0,
            BtnKind::Secondary,
            crate::i18n::t("Уменьшить"),
            *value > min,
        )
        .clicked()
        {
            *value = value.saturating_sub(step).max(min);
            changed = true;
        }
        let text = if suffix.is_empty() {
            value.to_string()
        } else {
            format!("{value} {suffix}")
        };
        let (rect, _) = ui.allocate_exact_size(vec2(82.0, 28.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), p.surface2);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font(13.0, Weight::SemiBold),
            p.text,
        );
        if icon_btn(
            ui,
            p,
            ic::PLUS,
            28.0,
            BtnKind::Secondary,
            crate::i18n::t("Увеличить"),
            *value < max,
        )
        .clicked()
        {
            *value = value.saturating_add(step).min(max);
            changed = true;
        }
        let _ = id;
    });
    changed
}

// ---------------------------------------------------------------------------
// Text inputs
// ---------------------------------------------------------------------------

pub fn text_field(
    ui: &mut Ui,
    p: &Palette,
    id: Id,
    value: &mut String,
    hint: &str,
    icon: Option<&str>,
    width: Option<f32>,
    height: f32,
) -> Response {
    let width = width.unwrap_or_else(|| ui.available_width()).max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let radius = CornerRadius::same((height * 0.26).clamp(8.0, 13.0) as u8);
    // Background is painted first; the border is painted after the TextEdit so
    // the focus ring sits on top of the text.
    let base_bg = if p.dark { p.surface2 } else { p.surface2 };
    ui.painter().rect_filled(rect, radius, base_bg);
    let left_pad = if icon.is_some() { 36.0 } else { 14.0 };
    if let Some(icon) = icon {
        ui.painter().text(
            pos2(rect.left() + 19.0, rect.center().y + 0.3),
            Align2::CENTER_CENTER,
            icon,
            icon_font(15.5),
            p.text3,
        );
    }
    let inner = Rect::from_min_max(
        pos2(rect.left() + left_pad, rect.center().y - 12.0),
        pos2(rect.right() - 12.0, rect.center().y + 12.0),
    );
    let edit = TextEdit::singleline(value)
        .id(id)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(inner.width())
        .font(font(14.0, Weight::Regular))
        .text_color(p.text)
        .hint_text(
            egui::RichText::new(hint)
                .font(font(14.0, Weight::Regular))
                .color(p.text3),
        );
    let response = ui.put(inner, edit);
    let any_hover = ui.rect_contains_pointer(rect);
    let focused = response.has_focus();
    let stroke_color = if focused {
        p.accent
    } else if any_hover {
        p.border_strong
    } else {
        p.border
    };
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(if focused { 1.6 } else { 1.0 }, stroke_color),
        StrokeKind::Inside,
    );
    response
}

pub fn search_field(
    ui: &mut Ui,
    p: &Palette,
    id: Id,
    value: &mut String,
    hint: &str,
    width: Option<f32>,
) -> Response {
    let h = 38.0;
    let field_w = width.unwrap_or_else(|| ui.available_width()).max(40.0);
    // Lay the field out inside its own fixed-size cell. `TextEdit` is placed
    // with `put` at an absolute rect, which would otherwise confuse wrapping
    // toolbars and let the next chip touch the field's right border.
    let mut out: Option<Response> = None;
    ui.allocate_ui_with_layout(
        vec2(field_w, h),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(field_w);
            let resp = text_field(
                ui,
                p,
                id.with("edit"),
                value,
                hint,
                Some(ic::MAGNIFYING_GLASS),
                Some(field_w),
                h,
            );
            if !value.is_empty() {
                // Draw a small clear button inside the field on the right.
                let rect = resp.rect;
                let clear_rect = Rect::from_center_size(
                    pos2(rect.right() - 20.0, rect.center().y),
                    vec2(24.0, 24.0),
                );
                let r = ui.put(
                    clear_rect,
                    egui::Button::new(
                        egui::RichText::new(ic::X)
                            .font(icon_font(12.0))
                            .color(p.text3),
                    )
                    .frame(false),
                );
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    value.clear();
                }
            }
            out = Some(resp);
        },
    );
    out.expect("search field closure always runs")
}

// ---------------------------------------------------------------------------
// Covers / placeholders
// ---------------------------------------------------------------------------

/// Paint a cover image clipped to rounded corners, or a tasteful native
/// placeholder when no thumbnail has been downloaded yet. Must be called with a
/// painter/ui whose shape order is after the card background.
pub fn draw_cover(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    radius: f32,
    texture: Option<&TextureHandle>,
    seed: &str,
    icon: &str,
) {
    let cr = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    let (bg, accent) = seed_color(seed, p.dark);
    ui.painter().rect_filled(rect, cr, bg);
    // Decorative contained circles, drawn before the image (hidden by it).
    let w = rect.width();
    let h = rect.height();
    ui.painter().circle_filled(
        pos2(rect.right() - w * 0.08, rect.top() + h * 0.12),
        w * 0.36,
        with_alpha(accent, if p.dark { 26 } else { 22 }),
    );
    ui.painter().circle_filled(
        pos2(rect.left() + w * 0.06, rect.bottom() - h * 0.08),
        w * 0.30,
        with_alpha(accent, if p.dark { 20 } else { 18 }),
    );
    let side = w.min(h) * 0.30;
    let icon_rect = Rect::from_center_size(rect.center(), vec2(side, side));
    ui.painter()
        .rect_filled(icon_rect, CornerRadius::same((side * 0.30) as u8), accent);
    ui.painter().text(
        icon_rect.center(),
        Align2::CENTER_CENTER,
        icon,
        icon_font(side * 0.48),
        p.white,
    );

    if let Some(tex) = texture {
        let image = egui::Image::from_texture((tex.id(), rect.size()))
            .corner_radius(cr)
            .fit_to_exact_size(rect.size());
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.add(image);
        });
    }
}

pub fn avatar_circle(
    ui: &mut Ui,
    p: &Palette,
    name: &str,
    seed: &str,
    size: f32,
    texture: Option<&TextureHandle>,
) {
    let letter = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "T".into());
    avatar_impl(ui, p, Some(&letter), None, seed, size, texture);
}

/// Avatar for a subscription: users get their initial, other kinds get a
/// semantic icon (hash, note, play, stack...). Remote avatars replace both.
pub fn subscription_avatar(
    ui: &mut Ui,
    p: &Palette,
    kind: tokload_core::SubscriptionKind,
    seed: &str,
    letter_source: &str,
    size: f32,
    texture: Option<&TextureHandle>,
) {
    use tokload_core::SubscriptionKind as K;
    let icon = match kind {
        K::Hashtag => Some(ic::HASH),
        K::Sound => Some(ic::MUSIC_NOTE),
        K::Video => Some(ic::PLAY),
        K::Collection => Some(ic::STACK),
        K::Liked => Some(ic::HEART),
        K::Favorites => Some(ic::BOOKMARK),
        K::Trending => Some(ic::FIRE),
        K::User => None,
    };
    if icon.is_some() {
        avatar_impl(ui, p, None, icon, seed, size, texture);
    } else {
        avatar_circle(ui, p, letter_source, seed, size, texture);
    }
}

fn avatar_impl(
    ui: &mut Ui,
    p: &Palette,
    text: Option<&str>,
    icon: Option<&str>,
    seed: &str,
    size: f32,
    texture: Option<&TextureHandle>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (bg, accent) = seed_color(seed, p.dark);
    ui.painter().circle_filled(rect.center(), size / 2.0, bg);
    if let Some(tex) = texture {
        let image = egui::Image::from_texture((tex.id(), rect.size()))
            .corner_radius(CornerRadius::same((size / 2.0).min(255.0) as u8))
            .fit_to_exact_size(rect.size());
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.add(image);
        });
    } else if let Some(icon) = icon {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            icon_font(size * 0.40),
            accent,
        );
    } else if let Some(text) = text {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font(size * 0.40, Weight::Bold),
            accent,
        );
    }
}

/// A soft tinted square icon, used in stat cards and empty states.
pub fn icon_tile(ui: &mut Ui, rect: Rect, icon: &str, fg: Color32, bg: Color32, icon_size: f32) {
    let radius = CornerRadius::same((rect.width() * 0.30).clamp(8.0, 16.0) as u8);
    ui.painter().rect_filled(rect, radius, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        icon_font(icon_size),
        fg,
    );
}

pub fn spinner(ui: &mut Ui, p: &Palette, size: f32) {
    ui.add(egui::Spinner::new().size(size).color(p.accent));
}

// ---------------------------------------------------------------------------
// Misc layout helpers
// ---------------------------------------------------------------------------

pub fn h_line(ui: &mut Ui, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.border);
}

pub fn v_space(ui: &mut Ui, space: f32) {
    ui.add_space(space);
}

/// Two-column settings row: label on the left, control on the right.
pub fn row_label(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    description: Option<&str>,
    right: impl FnOnce(&mut Ui),
) {
    let full_w = ui.available_width();
    let text_w = (full_w * 0.55).max(140.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(text_w, if description.is_some() { 50.0 } else { 32.0 }),
            Layout::top_down(Align::Min),
            |ui| {
                ui.add_space(2.0);
                ui.label(rich(label, 13.5, Weight::Medium, p.text));
                if let Some(desc) = description {
                    ui.add_space(1.0);
                    ui.add(egui::Label::new(rich(desc, 12.0, Weight::Regular, p.text3)).wrap());
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right(ui);
        });
    });
}

pub fn hyperlink_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    Btn::new(text)
        .kind(BtnKind::Link)
        .height(26.0)
        .font_size(13.0)
        .show(ui, p)
}

pub fn center_rect(available: Rect, size: Vec2) -> Rect {
    Rect::from_center_size(available.center(), size)
}

pub fn paint_centered_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    fnt: FontId,
    color: Color32,
    align: Align2,
) {
    painter.text(pos, align, text, fnt, color);
}

pub fn nav_badge(ui: &mut Ui, p: &Palette, text: &str, active: bool) {
    let fnt = font(11.0, Weight::SemiBold);
    let w = ui
        .painter()
        .layout_no_wrap(text.to_string(), fnt.clone(), p.text3)
        .size()
        .x
        + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w.max(20.0), 20.0), Sense::hover());
    let bg = if active {
        with_alpha(p.accent, 30)
    } else {
        p.surface2
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        fnt,
        if active { p.accent } else { p.text3 },
    );
}

/// Centered empty-state block. Returns true if the optional action button was clicked.
pub fn empty_state(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    title: &str,
    subtitle: &str,
    action: Option<(&str, &str)>,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        let (rect, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        let tile = Rect::from_center_size(rect.center(), vec2(72.0, 72.0));
        ui.painter().circle_filled(
            tile.center(),
            36.0,
            if p.dark { p.surface2 } else { p.surface2 },
        );
        ui.painter().text(
            tile.center(),
            Align2::CENTER_CENTER,
            icon,
            icon_font(32.0),
            p.accent,
        );
        ui.add_space(12.0);
        ui.label(rich(title, 18.5, Weight::DisplaySemiBold, p.text));
        ui.add_space(3.0);
        ui.add(egui::Label::new(rich(subtitle, 13.2, Weight::Regular, p.text2)).wrap());
        if let Some((label, action_icon)) = action {
            ui.add_space(14.0);
            if Btn::new(label)
                .icon(action_icon)
                .kind(BtnKind::Primary)
                .height(40.0)
                .show(ui, p)
                .clicked()
            {
                clicked = true;
            }
        }
        ui.add_space(22.0);
    });
    clicked
}

/// Empty state wrapped in a rounded surface card.
pub fn empty_card(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    title: &str,
    subtitle: &str,
    action: Option<(&str, &str)>,
) -> bool {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            empty_state(ui, p, icon, title, subtitle, action)
        })
        .inner
}
