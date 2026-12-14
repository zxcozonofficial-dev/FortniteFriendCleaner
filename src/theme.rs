use std::fs;

use crate::anim;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Pos2,
    Rect, ResizeDirection, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
    ViewportCommand, Visuals, WidgetText,
};

// Pure Monochrome Palette (Obsidian & Paper)
pub const BG_OBSIDIAN: Color32 = Color32::from_rgb(9, 9, 11); // #09090B
pub const BG_SURFACE: Color32 = Color32::from_rgb(16, 16, 19); // #101013
pub const BG_ELEVATED: Color32 = Color32::from_rgb(24, 24, 28); // #18181C
pub const BG_HOVER: Color32 = Color32::from_rgb(30, 30, 35); // #1E1E23
pub const BG_ROW_ALT: Color32 = Color32::from_rgb(12, 12, 15); // #0C0C0F
pub const BG_ROW_PROTECTED: Color32 = Color32::from_rgb(19, 19, 23); // #131317
pub const BG_ROW_SELECTED: Color32 = Color32::from_rgb(36, 36, 42); // #24242A

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(31, 31, 36); // #1F1F24
pub const BORDER_DEFAULT: Color32 = Color32::from_rgb(46, 46, 53); // #2E2E35
pub const BORDER_STRONG: Color32 = Color32::from_rgb(82, 82, 91); // #52525B

pub const TEXT_WHITE: Color32 = Color32::from_rgb(250, 250, 250); // #FAFAFA
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(228, 228, 231); // #E4E4E7
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170); // #A1A1AA
pub const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122); // #71717A
pub const TEXT_DIM: Color32 = Color32::from_rgb(70, 70, 78); // #46464E

pub const INVERTED_BG: Color32 = Color32::from_rgb(250, 250, 250); // #FAFAFA
pub const INVERTED_BG_HOVER: Color32 = Color32::from_rgb(214, 214, 219);
pub const INVERTED_FG: Color32 = Color32::from_rgb(9, 9, 11); // #09090B

pub const RADIUS: u8 = 8;
pub const CONTROL_H: f32 = 30.0;
pub const TITLEBAR_H: f32 = 46.0;

const SEMIBOLD: &str = "semibold";

fn semibold_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

/// Semibold (Segoe UI Semibold) text — real weight, not a recolor.
pub fn sb(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(semibold_family()).size(size)
}

pub fn configure_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut load = |name: &str, path: &str| -> bool {
        match fs::read(path) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };

    // Native Windows fonts so Latin, Cyrillic, and Unicode Epic display names render crisply.
    let has_ui = load("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf");
    let has_sb = load("segoe_sb", r"C:\Windows\Fonts\seguisb.ttf");
    let has_sym = load("segoe_sym", r"C:\Windows\Fonts\seguisym.ttf");
    let has_arial = !has_ui && load("arial", r"C:\Windows\Fonts\arial.ttf");
    let mono = if load("cascadia", r"C:\Windows\Fonts\CascadiaMono.ttf") {
        Some("cascadia")
    } else if load("consolas", r"C:\Windows\Fonts\consola.ttf") {
        Some("consolas")
    } else {
        None
    };

    let defaults_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut prop: Vec<String> = Vec::new();
    if has_ui {
        prop.push("segoe_ui".into());
    }
    if has_arial {
        prop.push("arial".into());
    }
    if has_sym {
        prop.push("segoe_sym".into());
    }
    prop.extend(defaults_prop.iter().cloned());

    let mut semibold: Vec<String> = Vec::new();
    if has_sb {
        semibold.push("segoe_sb".into());
    }
    semibold.extend(prop.iter().cloned());

    if let Some(m) = mono {
        let fam = fonts.families.entry(FontFamily::Monospace).or_default();
        fam.insert(0, m.to_string());
        if has_sym {
            fam.push("segoe_sym".into());
        }
    }

    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(semibold_family(), semibold);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    let mut v = Visuals::dark();
    v.panel_fill = BG_OBSIDIAN;
    v.window_fill = BG_SURFACE;
    v.extreme_bg_color = BG_OBSIDIAN;
    v.faint_bg_color = BG_ROW_ALT;
    v.code_bg_color = BG_ELEVATED;
    v.hyperlink_color = TEXT_WHITE;
    v.override_text_color = None;

    v.window_stroke = Stroke::new(1.0_f32, BORDER_DEFAULT);
    v.window_corner_radius = CornerRadius::same(12);
    v.window_shadow = egui::Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.menu_corner_radius = CornerRadius::same(RADIUS);

    v.selection.bg_fill = Color32::from_rgb(58, 58, 66);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT_WHITE);
    v.text_cursor.stroke = Stroke::new(1.5_f32, TEXT_WHITE);

    let r = CornerRadius::same(RADIUS);
    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = BG_OBSIDIAN;
    v.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_DEFAULT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = BG_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_WHITE);
    v.widgets.hovered.corner_radius = r;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = Color32::from_rgb(40, 40, 47);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(40, 40, 47);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_WHITE);
    v.widgets.active.corner_radius = r;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = BG_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_WHITE);
    v.widgets.open.corner_radius = r;

    v.striped = true;
    v.slider_trailing_fill = true;
    v.interact_cursor = Some(CursorIcon::PointingHand);

    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.tooltip_width = 320.0;
    let mut scroll = egui::style::ScrollStyle::thin();
    scroll.bar_width = 6.0;
    scroll.floating_allocated_width = 0.0;
    style.spacing.scroll = scroll;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(12.0));
    ctx.set_style(style);
}

/// Pure vector monochrome checkbox — sharp at any DPI, zero bitmap blur.
pub fn mono_checkbox(ui: &mut Ui, checked: &mut bool, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(16.0), sense);
    if enabled && resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    paint_checkbox(ui, rect, resp.id, *checked, enabled, resp.hovered());
    resp
}

fn paint_checkbox(ui: &Ui, rect: Rect, id: egui::Id, checked: bool, enabled: bool, hovered: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let t = ui.ctx().animate_bool_with_time(id, checked, 0.09);
    let radius = CornerRadius::same(4);
    if !enabled {
        p.rect(
            rect,
            radius,
            if checked { BG_HOVER } else { BG_SURFACE },
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Inside,
        );
        return;
    }
    let border = if checked {
        INVERTED_BG
    } else if hovered {
        TEXT_SECONDARY
    } else {
        BORDER_STRONG
    };
    p.rect(
        rect,
        radius,
        BG_OBSIDIAN,
        Stroke::new(1.2_f32, border),
        StrokeKind::Inside,
    );
    if t > 0.0 {
        let fill = if hovered {
            INVERTED_BG_HOVER
        } else {
            INVERTED_BG
        };
        let inner = Rect::from_center_size(rect.center(), rect.size() * (0.55 + 0.45 * t));
        p.rect_filled(inner, radius, fill.gamma_multiply(t));
        let c = rect.center();
        let s = rect.width();
        let p1 = Pos2::new(c.x - s * 0.24, c.y + s * 0.01);
        let p2 = Pos2::new(c.x - s * 0.06, c.y + s * 0.19);
        let p3 = Pos2::new(c.x + s * 0.26, c.y - s * 0.17);
        let stroke = Stroke::new(1.8_f32, INVERTED_FG.gamma_multiply(t));
        p.line_segment([p1, p2], stroke);
        p.line_segment([p2, p3], stroke);
    }
}

/// Text label + checkbox as one clickable unit. The text is centered on the box by its
/// cap-height (not the font's line box), so it sits optically level with the checkbox.
pub fn labeled_checkbox(ui: &mut Ui, checked: &mut bool, label: &str, enabled: bool) -> Response {
    const BOX: f32 = 16.0;
    const GAP: f32 = 8.0;
    let font = FontId::proportional(13.0);
    let color = if enabled { TEXT_PRIMARY } else { TEXT_DIM };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), color);
    let size = Vec2::new(galley.size().x + GAP + BOX, BOX.max(20.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(size, sense);

    if enabled && resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }

    let cy = rect.center().y;
    let box_rect =
        Rect::from_center_size(Pos2::new(rect.right() - BOX / 2.0, cy), Vec2::splat(BOX));
    paint_checkbox(ui, box_rect, resp.id, *checked, enabled, resp.hovered());

    // Optical centering: put the middle of the cap-height (≈0.70em for Segoe UI)
    // on the checkbox center, using the real glyph baseline from the layout.
    let baseline = galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first())
        .map(|g| g.pos.y)
        .unwrap_or(galley.size().y * 0.78);
    let cap_mid = baseline - font.size * 0.35;
    let text_top = cy - cap_mid;
    let text_col = if enabled && resp.hovered() {
        TEXT_WHITE
    } else {
        color
    };
    ui.painter()
        .galley(Pos2::new(rect.left(), text_top.round()), galley, text_col);
    resp
}

struct BtnLook {
    fill: Color32,
    fill_hover: Color32,
    stroke: Color32,
    stroke_hover: Color32,
    fg: Color32,
    fg_hover: Color32,
    radius: u8,
    height: f32,
    pad_x: f32,
}

const DISABLED_LOOK: BtnLook = BtnLook {
    fill: BG_ELEVATED,
    fill_hover: BG_ELEVATED,
    stroke: BORDER_SUBTLE,
    stroke_hover: BORDER_SUBTLE,
    fg: TEXT_DIM,
    fg_hover: TEXT_DIM,
    radius: RADIUS,
    height: CONTROL_H,
    pad_x: 12.0,
};

/// Custom-painted button with eased hover / press / enable transitions.
fn anim_button(ui: &mut Ui, text: RichText, look: BtnLook, enabled: bool) -> Response {
    let galley = WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let size = Vec2::new(galley.size().x + look.pad_x * 2.0, look.height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let ctx = ui.ctx().clone();
    let id = resp.id;
    let en = anim::tween(
        &ctx,
        id.with("en"),
        if enabled { 1.0 } else { 0.0 },
        0.22,
        anim::ease_out_cubic,
    );
    let hov = ctx.animate_bool_with_time(id.with("hov"), enabled && resp.hovered(), 0.14);
    let press = ctx.animate_bool_with_time(
        id.with("press"),
        enabled && resp.is_pointer_button_down_on(),
        0.07,
    );

    let mix = |dis: Color32, base: Color32, hover: Color32| {
        anim::lerp_color(dis, anim::lerp_color(base, hover, hov), en)
    };
    let fill = mix(DISABLED_LOOK.fill, look.fill, look.fill_hover);
    let stroke = mix(DISABLED_LOOK.stroke, look.stroke, look.stroke_hover);
    let fg = mix(DISABLED_LOOK.fg, look.fg, look.fg_hover);

    let r = rect.shrink(press * 1.2);
    let p = ui.painter();
    p.rect(
        r,
        CornerRadius::same(look.radius),
        fill,
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    let text_pos = Pos2::new(
        r.center().x - galley.size().x / 2.0,
        r.center().y - galley.size().y / 2.0,
    );
    p.galley_with_override_text_color(text_pos, galley, fg);
    if enabled && resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Primary call-to-action: paper-white fill, obsidian text.
pub fn inverted_button(ui: &mut Ui, text: impl Into<String>, enabled: bool) -> Response {
    let look = BtnLook {
        fill: INVERTED_BG,
        fill_hover: INVERTED_BG_HOVER,
        stroke: INVERTED_BG,
        stroke_hover: INVERTED_BG_HOVER,
        fg: INVERTED_FG,
        fg_hover: INVERTED_FG,
        radius: RADIUS,
        height: CONTROL_H,
        pad_x: 14.0,
    };
    anim_button(ui, sb(text.into(), 13.0), look, enabled)
}

/// Secondary action: elevated fill, hairline border.
pub fn outline_button(ui: &mut Ui, text: impl Into<String>, enabled: bool) -> Response {
    let look = BtnLook {
        fill: BG_ELEVATED,
        fill_hover: BG_HOVER,
        stroke: BORDER_DEFAULT,
        stroke_hover: BORDER_STRONG,
        fg: TEXT_PRIMARY,
        fg_hover: TEXT_WHITE,
        radius: RADIUS,
        height: CONTROL_H,
        pad_x: 12.0,
    };
    anim_button(ui, RichText::new(text.into()).size(13.0), look, enabled)
}

/// Tertiary text-only action (log toggles etc.).
pub fn ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let look = BtnLook {
        fill: Color32::TRANSPARENT,
        fill_hover: BG_HOVER,
        stroke: Color32::TRANSPARENT,
        stroke_hover: Color32::TRANSPARENT,
        fg: TEXT_MUTED,
        fg_hover: TEXT_WHITE,
        radius: 6,
        height: 24.0,
        pad_x: 9.0,
    };
    anim_button(ui, RichText::new(text.into()).size(12.0), look, true)
}

pub struct PillItem<'a> {
    pub label: &'a str,
    pub count: Option<usize>,
    pub enabled: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PillStyle {
    /// Segmented control (category tabs) — items sit inside one track.
    Tabs,
    /// Separate outlined chips (quick filters).
    Chips,
}

/// A row of options with a white "thumb" that glides to the active item.
/// Returns the index that was clicked (if any).
pub fn pill_group(
    ui: &mut Ui,
    id: egui::Id,
    items: &[PillItem<'_>],
    active: usize,
    style: PillStyle,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let (h, radius, gap, pad) = match style {
        PillStyle::Tabs => (CONTROL_H - 6.0, 6u8, 2.0, 12.0),
        PillStyle::Chips => (26.0, 13u8, 6.0, 12.0),
    };
    let thumb_idx = ui.painter().add(egui::Shape::Noop);
    let mut clicked = None;
    let mut rects = Vec::with_capacity(items.len());
    let mut galleys = Vec::with_capacity(items.len());
    let mut resps = Vec::with_capacity(items.len());

    ui.spacing_mut().item_spacing.x = gap;
    for (i, it) in items.iter().enumerate() {
        let is_active = i == active;
        let mut job = egui::text::LayoutJob::default();
        let font = if style == PillStyle::Tabs || is_active {
            FontId::new(
                if style == PillStyle::Tabs { 13.0 } else { 12.0 },
                semibold_family(),
            )
        } else {
            FontId::proportional(12.0)
        };
        job.append(
            it.label,
            0.0,
            egui::TextFormat::simple(font, Color32::WHITE),
        );
        if let Some(c) = it.count {
            job.append(
                &c.to_string(),
                7.0,
                egui::TextFormat::simple(FontId::monospace(11.5), Color32::from_white_alpha(150)),
            );
        }
        let galley = ui.painter().layout_job(job);
        let size = Vec2::new(galley.size().x + pad * 2.0, h);
        let sense = if it.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, resp) = ui.allocate_exact_size(size, sense);
        if it.enabled && resp.clicked() {
            clicked = Some(i);
        }
        if it.enabled && resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        rects.push(rect);
        galleys.push(galley);
        resps.push(resp);
    }

    let any_enabled = items.iter().any(|i| i.enabled);
    let Some(target) = rects.get(active).copied() else {
        return clicked;
    };
    // Glide the thumb (left & right edges animate independently for a stretchy feel).
    let l = anim::tween(
        &ctx,
        id.with("thumb_l"),
        target.left(),
        0.26,
        anim::ease_out_cubic,
    );
    let r = anim::tween(
        &ctx,
        id.with("thumb_r"),
        target.right(),
        0.20,
        anim::ease_out_cubic,
    );
    let thumb = Rect::from_min_max(Pos2::new(l, target.top()), Pos2::new(r, target.bottom()));
    let thumb_alpha = anim::tween(
        &ctx,
        id.with("thumb_a"),
        if any_enabled { 1.0 } else { 0.0 },
        0.25,
        anim::ease_out_cubic,
    );

    let p = ui.painter();
    for (i, (rect, galley)) in rects.iter().zip(galleys).enumerate() {
        let it = &items[i];
        let hov = ctx.animate_bool_with_time(
            resps[i].id.with("hov"),
            it.enabled && resps[i].hovered(),
            0.14,
        );
        // How much of this item the thumb currently covers → text color.
        let cover = ((thumb.right().min(rect.right()) - thumb.left().max(rect.left()))
            / rect.width())
        .clamp(0.0, 1.0)
            * thumb_alpha;
        if style == PillStyle::Chips {
            let border = anim::lerp_color(BORDER_DEFAULT, BORDER_STRONG, hov);
            let border = if it.enabled { border } else { BORDER_SUBTLE };
            p.rect(
                *rect,
                CornerRadius::same(radius),
                anim::lerp_color(Color32::TRANSPARENT, BG_HOVER, hov * (1.0 - cover)),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
        } else if hov > 0.0 {
            p.rect_filled(
                *rect,
                CornerRadius::same(radius),
                BG_HOVER.gamma_multiply(hov * (1.0 - cover)),
            );
        }
        let base = if !it.enabled {
            TEXT_DIM
        } else {
            anim::lerp_color(TEXT_SECONDARY, TEXT_WHITE, hov)
        };
        let fg = anim::lerp_color(base, INVERTED_FG, cover);
        let pos = Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        );
        p.galley_with_override_text_color(pos, galley, fg);
    }
    p.set(
        thumb_idx,
        egui::epaint::RectShape::filled(
            thumb,
            CornerRadius::same(radius),
            INVERTED_BG.gamma_multiply(thumb_alpha),
        ),
    );
    clicked
}

/// Compact stat: small-caps label over a large number that counts up/down smoothly.
pub fn stat_block(ui: &mut Ui, label: &str, value: usize, accent: bool) {
    let ctx = ui.ctx().clone();
    let id = ui.id().with(("stat", label));
    let shown = anim::tween(&ctx, id, value as f32, 0.55, anim::ease_out_cubic).round() as i64;
    let lit = anim::tween(
        &ctx,
        id.with("lit"),
        if accent && value > 0 { 1.0 } else { 0.0 },
        0.25,
        anim::ease_out_cubic,
    );
    let val_col = anim::lerp_color(TEXT_PRIMARY, TEXT_WHITE, lit);
    let lab_col = anim::lerp_color(TEXT_MUTED, TEXT_SECONDARY, lit);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(sb(label, 10.0).color(lab_col));
        ui.label(sb(shown.max(0).to_string(), 18.0).color(val_col));
    });
}

pub fn vertical_divider(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height), Sense::hover());
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0_f32, BORDER_DEFAULT),
    );
}

/// Small monochrome tag pill (LOCKED / FAV / DRY RUN ...).
pub fn tag_pill(ui: &mut Ui, text: &str, filled: bool) -> Response {
    let font = FontId::new(9.5, semibold_family());
    let (fg, bg, border) = if filled {
        (INVERTED_FG, INVERTED_BG, INVERTED_BG)
    } else {
        (TEXT_SECONDARY, Color32::TRANSPARENT, BORDER_STRONG)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = Vec2::new(galley.size().x + 12.0, 17.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(4),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    p.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    resp
}

pub fn surface_card() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 12))
}

/// Paints the monochrome vector app mark (user silhouette + minus bar) at any size.
pub fn paint_app_mark_sized(ui: &mut Ui, size: f32, filled: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_app_mark_at(ui.painter(), rect, filled);
}

pub fn paint_app_mark_at(p: &egui::Painter, rect: Rect, filled: bool) {
    let s = rect.width() / 22.0;
    let (bg, fg) = if filled {
        (INVERTED_BG, INVERTED_FG)
    } else {
        (BG_OBSIDIAN, TEXT_WHITE)
    };
    p.rect(
        rect,
        CornerRadius::same((6.0 * s).round().clamp(2.0, 255.0) as u8),
        bg,
        Stroke::new(
            1.2 * s.max(1.0),
            if filled { INVERTED_BG } else { BORDER_STRONG },
        ),
        StrokeKind::Inside,
    );
    let x0 = rect.left();
    let y0 = rect.top();
    p.circle_filled(Pos2::new(x0 + 8.8 * s, y0 + 8.0 * s), 2.8 * s, fg);
    let sh_rect = Rect::from_min_max(
        Pos2::new(x0 + 4.2 * s, y0 + 12.2 * s),
        Pos2::new(x0 + 13.4 * s, y0 + 17.0 * s),
    );
    p.rect_filled(
        sh_rect,
        CornerRadius {
            nw: (3.0 * s) as u8,
            ne: (3.0 * s) as u8,
            sw: (1.0 * s) as u8,
            se: (1.0 * s) as u8,
        },
        fg,
    );
    p.line_segment(
        [
            Pos2::new(x0 + 14.0 * s, y0 + 10.8 * s),
            Pos2::new(x0 + 18.4 * s, y0 + 10.8 * s),
        ],
        Stroke::new(1.9 * s, fg),
    );
}

#[derive(Clone, Copy)]
enum WinButtonKind {
    Minimize,
    Maximize(bool),
    Close,
}

fn paint_window_button(ui: &mut Ui, kind: WinButtonKind) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, TITLEBAR_H), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hov = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
        let pressed = resp.is_pointer_button_down_on();
        if hov > 0.0 {
            let bg = match kind {
                WinButtonKind::Close if pressed => INVERTED_BG_HOVER,
                WinButtonKind::Close => INVERTED_BG,
                _ if pressed => BG_ELEVATED,
                _ => BG_HOVER,
            };
            p.rect_filled(rect, CornerRadius::ZERO, bg.gamma_multiply(hov));
        }
        let fg = match kind {
            WinButtonKind::Close => anim::lerp_color(TEXT_SECONDARY, INVERTED_FG, hov),
            _ => anim::lerp_color(TEXT_SECONDARY, TEXT_WHITE, hov),
        };
        let c = rect.center();
        let st = Stroke::new(1.0_f32, fg);
        match kind {
            WinButtonKind::Minimize => {
                p.line_segment(
                    [
                        Pos2::new(c.x - 5.0, c.y + 0.5),
                        Pos2::new(c.x + 5.0, c.y + 0.5),
                    ],
                    st,
                );
            }
            WinButtonKind::Maximize(is_max) => {
                if is_max {
                    let front =
                        Rect::from_min_size(Pos2::new(c.x - 5.0, c.y - 3.0), Vec2::splat(8.0));
                    p.rect_stroke(front, CornerRadius::same(1), st, StrokeKind::Inside);
                    p.line_segment(
                        [
                            Pos2::new(c.x - 3.0, c.y - 5.0),
                            Pos2::new(c.x + 5.0, c.y - 5.0),
                        ],
                        st,
                    );
                    p.line_segment(
                        [
                            Pos2::new(c.x + 5.0, c.y - 5.0),
                            Pos2::new(c.x + 5.0, c.y + 3.0),
                        ],
                        st,
                    );
                } else {
                    let sq = Rect::from_center_size(c, Vec2::splat(10.0));
                    p.rect_stroke(sq, CornerRadius::same(1), st, StrokeKind::Inside);
                }
            }
            WinButtonKind::Close => {
                let d = 5.0;
                p.line_segment(
                    [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                    st,
                );
                p.line_segment(
                    [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                    st,
                );
            }
        }
    }
    resp
}

/// Custom frameless monochrome title bar with drag, double-click maximize, and window controls.
pub fn custom_title_bar<R>(
    ctx: &egui::Context,
    ui: &mut Ui,
    status_text: &str,
    connected: bool,
    busy: bool,
    show_mark: bool,
    right_controls: impl FnOnce(&mut Ui) -> R,
) {
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let bar_rect = Rect::from_min_size(
        ui.max_rect().min,
        Vec2::new(ui.available_width(), TITLEBAR_H),
    );

    let drag_resp = ui.interact(
        bar_rect,
        ui.id().with("frameless_titlebar_drag"),
        Sense::click_and_drag(),
    );
    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag_resp.double_clicked_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    }

    ui.painter()
        .rect_filled(bar_rect, CornerRadius::ZERO, BG_OBSIDIAN);
    ui.painter().line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    let inner = Rect::from_min_max(bar_rect.min + Vec2::new(16.0, 0.0), bar_rect.max);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if show_mark {
                paint_app_mark_sized(ui, 22.0, true);
            } else {
                // Intro/outro animates its own copy of the mark into/out of this slot.
                ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
            }
            ui.add(
                egui::Label::new(sb("Fortnite Friend Cleaner", 14.0).color(TEXT_WHITE))
                    .selectable(false),
            );
            ui.add_space(-4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .color(TEXT_DIM)
                        .size(11.0),
                )
                .selectable(false),
            );
            ui.add_space(4.0);

            // Account / status pill
            egui::Frame::new()
                .fill(if connected {
                    BG_ELEVATED
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if connected {
                        BORDER_DEFAULT
                    } else {
                        BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin {
                    left: 9,
                    right: 11,
                    top: 3,
                    bottom: 3,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        // Waving hand: pops in on sign-in, waves then and on every hover.
                        let (av_rect, _) =
                            ui.allocate_exact_size(Vec2::new(22.0, 18.0), Sense::hover());
                        let c = av_rect.center();
                        let ctx = ui.ctx().clone();
                        let now = ui.input(|i| i.time);
                        let wave_id = ui.id().with("hi_wave");
                        let (prev_conn, prev_hover, wave_start): (bool, bool, f64) = ctx
                            .data(|d| d.get_temp(wave_id))
                            .unwrap_or((false, false, f64::NEG_INFINITY));
                        let on = anim::tween(
                            &ctx,
                            ui.id().with("avatar_on"),
                            if connected { 1.0 } else { 0.0 },
                            0.45,
                            anim::ease_out_back,
                        );
                        let p = ui.painter();
                        if on < 0.99 {
                            let off = (1.0 - on).clamp(0.0, 1.0);
                            p.circle_stroke(
                                c,
                                7.5,
                                Stroke::new(1.0_f32, TEXT_MUTED.gamma_multiply(off)),
                            );
                            p.text(
                                c,
                                egui::Align2::CENTER_CENTER,
                                "?",
                                FontId::proportional(10.0),
                                TEXT_MUTED.gamma_multiply(off),
                            );
                        }
                        if on > 0.01 {
                            // Damped wiggle around the wrist: ~3 waves over 1.3 s.
                            let wt = (now - wave_start) as f32;
                            let angle = if (0.0..1.3).contains(&wt) {
                                ctx.request_repaint();
                                let decay = 1.0 - anim::ease_in_cubic(wt / 1.3);
                                (wt * 15.0).sin() * 0.42 * decay
                            } else {
                                0.0
                            };
                            paint_wave_hand(
                                p,
                                c,
                                19.0 * on.min(1.15),
                                angle - 0.12,
                                angle,
                                TEXT_WHITE,
                            );
                        }
                        if busy {
                            // Orbiting arc around the avatar while something is in flight.
                            let t = ui.input(|i| i.time) as f32 * 4.2;
                            let pts: Vec<Pos2> = (0..=16)
                                .map(|k| {
                                    let a = t + k as f32 / 16.0 * 1.9;
                                    c + Vec2::angled(a) * 11.0
                                })
                                .collect();
                            p.add(egui::Shape::line(
                                pts,
                                Stroke::new(1.4_f32, Color32::from_white_alpha(190)),
                            ));
                            ui.ctx().request_repaint();
                        }

                        let mut job = egui::text::LayoutJob::default();
                        let fmt =
                            |size: f32, family: FontFamily, color: Color32| egui::TextFormat {
                                font_id: FontId::new(size, family),
                                color,
                                valign: egui::Align::Center,
                                ..Default::default()
                            };
                        if connected {
                            job.append(
                                "hi, ",
                                0.0,
                                fmt(12.0, FontFamily::Proportional, TEXT_SECONDARY),
                            );
                            job.append(
                                status_text,
                                0.0,
                                fmt(12.0, FontFamily::Name("semibold".into()), TEXT_WHITE),
                            );
                            job.append(
                                "!",
                                0.0,
                                fmt(12.0, FontFamily::Proportional, TEXT_SECONDARY),
                            );
                        } else {
                            job.append(
                                status_text,
                                0.0,
                                fmt(12.0, FontFamily::Proportional, TEXT_SECONDARY),
                            );
                        }
                        ui.add(egui::Label::new(job).selectable(false).truncate());
                        let hovered = ui.rect_contains_pointer(ui.min_rect());
                        let restart = connected
                            && ((!prev_conn)
                                || (hovered && !prev_hover && (now - wave_start) > 0.6));
                        let start = if restart {
                            now + if prev_conn { 0.0 } else { 0.25 }
                        } else {
                            wave_start
                        };
                        ctx.data_mut(|d| d.insert_temp(wave_id, (connected, hovered, start)));
                    });
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if paint_window_button(ui, WinButtonKind::Close)
                    .on_hover_text(WidgetText::from("Close"))
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if paint_window_button(ui, WinButtonKind::Maximize(is_maximized))
                    .on_hover_text(WidgetText::from(if is_maximized {
                        "Restore"
                    } else {
                        "Maximize"
                    }))
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                }
                if paint_window_button(ui, WinButtonKind::Minimize)
                    .on_hover_text(WidgetText::from("Minimize"))
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                ui.add_space(10.0);
                vertical_divider(ui, 18.0);
                ui.add_space(10.0);

                ui.spacing_mut().item_spacing.x = 8.0;
                right_controls(ui);
            });
        });
    });

    ui.allocate_rect(bar_rect, Sense::hover());
}

/// Invisible resize handles along all 8 window edges + optional hairline outer border.
pub fn handle_frameless_resize_and_border(ctx: &egui::Context, native_frame: bool) {
    let screen = ctx.screen_rect();
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    if is_max {
        return;
    }

    // On Windows 11 DWM draws its own rounded border + shadow; otherwise paint a hairline.
    if !native_frame {
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("frameless_outer_border"),
        ))
        .rect_stroke(
            screen,
            CornerRadius::ZERO,
            Stroke::new(1.0_f32, BORDER_DEFAULT),
            StrokeKind::Inside,
        );
    }

    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let pressed = ctx.input(|i| i.pointer.primary_pressed());
    let Some(pos) = pointer else {
        return;
    };

    let edge = 6.0;
    let corner = 12.0;
    let near = |d: f32, lim: f32| d <= lim;
    let dl = pos.x - screen.left();
    let dr = screen.right() - pos.x;
    let dt = pos.y - screen.top();
    let db = screen.bottom() - pos.y;

    let left = near(dl, edge);
    let right = near(dr, edge);
    let top = near(dt, edge);
    let bottom = near(db, edge);

    let (dir, cursor) = if (left && near(dt, corner)) || (top && near(dl, corner)) {
        (
            Some(ResizeDirection::NorthWest),
            Some(CursorIcon::ResizeNwSe),
        )
    } else if (right && near(dt, corner)) || (top && near(dr, corner)) {
        (
            Some(ResizeDirection::NorthEast),
            Some(CursorIcon::ResizeNeSw),
        )
    } else if (left && near(db, corner)) || (bottom && near(dl, corner)) {
        (
            Some(ResizeDirection::SouthWest),
            Some(CursorIcon::ResizeNeSw),
        )
    } else if (right && near(db, corner)) || (bottom && near(dr, corner)) {
        (
            Some(ResizeDirection::SouthEast),
            Some(CursorIcon::ResizeNwSe),
        )
    } else if left {
        (
            Some(ResizeDirection::West),
            Some(CursorIcon::ResizeHorizontal),
        )
    } else if right {
        (
            Some(ResizeDirection::East),
            Some(CursorIcon::ResizeHorizontal),
        )
    } else if top {
        (
            Some(ResizeDirection::North),
            Some(CursorIcon::ResizeVertical),
        )
    } else if bottom {
        (
            Some(ResizeDirection::South),
            Some(CursorIcon::ResizeVertical),
        )
    } else {
        (None, None)
    };

    if let Some(c) = cursor {
        ctx.set_cursor_icon(c);
    }
    if pressed {
        if let Some(d) = dir {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

/// Vector padlock icon; `locked` in 0..=1 animates the shackle closing and body filling.
pub fn paint_lock(p: &egui::Painter, center: Pos2, locked: f32, color: Color32) {
    let locked = locked.clamp(0.0, 1.0);
    let body = Rect::from_center_size(center + Vec2::new(0.0, 2.5), Vec2::new(10.0, 7.5));
    let stroke = Stroke::new(1.3_f32, color);
    p.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
    if locked > 0.0 {
        let fill = Rect::from_center_size(body.center(), body.size() * (0.4 + 0.6 * locked));
        p.rect_filled(fill, CornerRadius::same(2), color.gamma_multiply(locked));
    }
    // Shackle: semicircle + legs; it drops down into the body as it locks.
    let r = 3.0;
    let cx = center.x;
    let lift = (1.0 - locked) * 2.2;
    let top_y = body.top() - 3.2 - lift;
    let mut pts = Vec::with_capacity(16);
    pts.push(Pos2::new(cx - r, body.top()));
    pts.push(Pos2::new(cx - r, top_y));
    for i in 0..=10 {
        let a = std::f32::consts::PI * (1.0 - i as f32 / 10.0);
        pts.push(Pos2::new(cx + r * a.cos(), top_y - r * a.sin()));
    }
    pts.push(Pos2::new(cx + r, top_y + 1.0 + 2.2 * locked));
    p.add(egui::Shape::line(pts, stroke));
}

/// Vector magnifier icon for search fields.
pub fn paint_search_icon(p: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let c = center + Vec2::new(-1.2, -1.2);
    p.circle_stroke(c, 4.6, stroke);
    p.line_segment([c + Vec2::new(3.4, 3.4), c + Vec2::new(6.6, 6.6)], stroke);
}

/// Indeterminate spinner (monochrome arc).
pub fn paint_spinner(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let c = rect.center();
    let r = size * 0.42;
    let start = t * 5.0;
    let pts: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = start + i as f32 / 24.0 * std::f32::consts::PI * 1.4;
            Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect();
    ui.painter()
        .circle_stroke(c, r, Stroke::new(2.0_f32, BORDER_DEFAULT));
    ui.painter()
        .add(egui::Shape::line(pts, Stroke::new(2.0_f32, TEXT_WHITE)));
    ui.ctx().request_repaint();
}

/// A small waving hand ("hi!"), drawn from shapes so it stays crisp and monochrome.
/// `size` is the full height; the hand rotates by `angle` (radians) around the wrist.
pub fn paint_wave_hand(
    p: &egui::Painter,
    center: Pos2,
    size: f32,
    angle: f32,
    motion: f32,
    color: Color32,
) {
    let u = size / 16.0;
    let pivot = center + Vec2::new(0.0, 6.5 * u);
    let (sin, cos) = angle.sin_cos();
    let tf = |x: f32, y: f32| -> Pos2 {
        let v = Vec2::new(x * u, y * u) + (center - pivot);
        pivot + Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
    };
    let finger = |x0: f32, y0: f32, x1: f32, y1: f32, w: f32| {
        let (a, b) = (tf(x0, y0), tf(x1, y1));
        p.line_segment([a, b], Stroke::new(w * u, color));
        p.circle_filled(a, w * u * 0.5, color);
        p.circle_filled(b, w * u * 0.5, color);
    };
    // Palm (rounded via thick strokes on a filled core).
    let palm = [
        tf(-3.4, 0.2),
        tf(3.4, 0.2),
        tf(3.0, 4.0),
        tf(1.5, 6.0),
        tf(-1.7, 6.0),
        tf(-3.4, 3.6),
    ];
    p.add(egui::Shape::convex_polygon(
        palm.to_vec(),
        color,
        Stroke::new(1.2 * u, color),
    ));
    // Fingers, fanned with gaps so they read at small sizes.
    finger(-2.9, 0.2, -4.3, -4.6, 1.55);
    finger(-1.0, -0.2, -1.4, -6.4, 1.6);
    finger(1.0, -0.2, 1.3, -6.2, 1.6);
    finger(2.9, 0.4, 4.0, -4.0, 1.5);
    // Thumb.
    finger(-3.3, 3.0, -6.4, 0.9, 1.6);
    // Motion ticks next to the fingertips when the hand is tilted.
    let tilt = motion.abs().min(0.45) / 0.45;
    if tilt > 0.05 {
        let side = if angle > 0.0 { 1.0 } else { -1.0 };
        let base = center + Vec2::new(side * 7.8 * u, -5.0 * u);
        let tick = color.gamma_multiply(0.75 * tilt);
        for k in 0..2 {
            let o = Vec2::new(side * k as f32 * 1.8 * u, k as f32 * 2.6 * u);
            p.line_segment(
                [base + o, base + o + Vec2::new(side * 1.8 * u, -1.0 * u)],
                Stroke::new(1.1_f32, tick),
            );
        }
    }
}
