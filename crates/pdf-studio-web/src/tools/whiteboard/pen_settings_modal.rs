//! Pen & Stylus Settings Modal (2 Tabs: `Stylus` for Android/Tablet styluses & `Pen Tablet` for desktop tablets).

use crate::icons::{Icon, IconKind};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StylusPreset {
    #[default]
    RedmiSmartPen,
    SamsungSPen,
    GenericAndroid,
}

impl StylusPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::RedmiSmartPen => "Redmi Smart Pen / 1S / Xiaomi Focus Pen",
            Self::SamsungSPen => "Samsung S Pen",
            Self::GenericAndroid => "Other / Generic Android Stylus (USI 2.0 / MPP / BT)",
        }
    }

    pub fn primary_button_label(self) -> &'static str {
        match self {
            Self::RedmiSmartPen => "Primary Button (Writing)",
            Self::SamsungSPen => "Side Button (Click / Hold)",
            Self::GenericAndroid => "Barrel Button 1 (button=2 / buttons&2)",
        }
    }

    pub fn secondary_button_label(self) -> Option<&'static str> {
        match self {
            Self::RedmiSmartPen => Some("Secondary Button (Screenshot / Page)"),
            Self::SamsungSPen => None,
            Self::GenericAndroid => Some("Barrel Button 2 / Tail Eraser (button=5 / buttons&32)"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StylusButtonAction {
    #[default]
    None,
    HoldToErase,
    ToggleEraser,
    ToggleHighlighter,
    SwitchLastTool,
    Undo,
    Redo,
    LassoSelect,
    HandPan,
    LaserPointer,
    NextPage,
    PrevPage,
    CyclePenColor,
}

impl StylusButtonAction {
    pub const ALL: [Self; 13] = [
        Self::None,
        Self::HoldToErase,
        Self::ToggleEraser,
        Self::ToggleHighlighter,
        Self::SwitchLastTool,
        Self::Undo,
        Self::Redo,
        Self::LassoSelect,
        Self::HandPan,
        Self::LaserPointer,
        Self::NextPage,
        Self::PrevPage,
        Self::CyclePenColor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::HoldToErase => "Hold to Erase",
            Self::ToggleEraser => "Eraser / Pen (toggle)",
            Self::ToggleHighlighter => "Highlighter / Pen (toggle)",
            Self::SwitchLastTool => "Switch to Last Tool",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::LassoSelect => "Lasso Select",
            Self::HandPan => "Hand / Pan",
            Self::LaserPointer => "Laser Pointer",
            Self::NextPage => "Next Page",
            Self::PrevPage => "Previous Page",
            Self::CyclePenColor => "Cycle Pen Color",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::HoldToErase => "hold_to_erase",
            Self::ToggleEraser => "toggle_eraser",
            Self::ToggleHighlighter => "toggle_highlighter",
            Self::SwitchLastTool => "switch_last_tool",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::LassoSelect => "lasso_select",
            Self::HandPan => "hand_pan",
            Self::LaserPointer => "laser_pointer",
            Self::NextPage => "next_page",
            Self::PrevPage => "prev_page",
            Self::CyclePenColor => "cycle_pen_color",
        }
    }

    pub fn from_str_key(s: &str) -> Self {
        match s {
            "hold_to_erase" => Self::HoldToErase,
            "toggle_eraser" => Self::ToggleEraser,
            "toggle_highlighter" => Self::ToggleHighlighter,
            "switch_last_tool" => Self::SwitchLastTool,
            "undo" => Self::Undo,
            "redo" => Self::Redo,
            "lasso_select" => Self::LassoSelect,
            "hand_pan" => Self::HandPan,
            "laser_pointer" => Self::LaserPointer,
            "next_page" => Self::NextPage,
            "prev_page" => Self::PrevPage,
            "cycle_pen_color" => Self::CyclePenColor,
            _ => Self::None,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StylusSettings {
    #[serde(default)]
    pub preset: StylusPreset,
    #[serde(default)]
    pub primary_action: StylusButtonAction,
    #[serde(default)]
    pub secondary_action: StylusButtonAction,
    #[serde(default)]
    pub primary_key: Option<String>,
    #[serde(default)]
    pub secondary_key: Option<String>,
    #[serde(default = "default_true")]
    pub tablet_pass_through: bool,
}

impl Default for StylusSettings {
    fn default() -> Self {
        Self {
            preset: StylusPreset::RedmiSmartPen,
            primary_action: StylusButtonAction::HoldToErase,
            secondary_action: StylusButtonAction::NextPage,
            primary_key: None,
            secondary_key: None,
            tablet_pass_through: false,
        }
    }
}

pub fn pointer_button_label_from_event(btn: i16, mask: u16) -> Option<&'static str> {
    if btn == 5 || (mask & 32) != 0 {
        Some("PointerButton:5")
    } else if btn == 2 || (mask & 2) != 0 {
        Some("PointerButton:2")
    } else if btn == 1 || (mask & 4) != 0 {
        Some("PointerButton:1")
    } else if btn == 3 || (mask & 8) != 0 {
        Some("PointerButton:3")
    } else if btn == 4 || (mask & 16) != 0 {
        Some("PointerButton:4")
    } else {
        None
    }
}

impl StylusSettings {
    pub fn resolve_key_action(&self, key: &str, code: &str) -> Option<StylusButtonAction> {
        if self.tablet_pass_through {
            return None;
        }
        let matches = |bound: Option<&str>| -> bool {
            let Some(b) = bound else { return false };
            if b.starts_with("PointerButton:") {
                return false;
            }
            b == key || (!code.is_empty() && b == code)
        };
        if matches(self.primary_key.as_deref()) && self.primary_action != StylusButtonAction::None {
            return Some(self.primary_action);
        }
        if matches(self.secondary_key.as_deref())
            && self.secondary_action != StylusButtonAction::None
        {
            return Some(self.secondary_action);
        }
        None
    }

    pub fn resolve_pointer_button_action(&self, btn: i16, mask: u16) -> Option<StylusButtonAction> {
        if self.tablet_pass_through {
            return None;
        }
        let label = pointer_button_label_from_event(btn, mask)?;
        if self.primary_key.as_deref() == Some(label) {
            return (self.primary_action != StylusButtonAction::None).then_some(self.primary_action);
        }
        if self.secondary_key.as_deref() == Some(label) {
            return (self.secondary_action != StylusButtonAction::None)
                .then_some(self.secondary_action);
        }
        let fallback = match label {
            "PointerButton:5" => self.secondary_action,
            "PointerButton:2" => self.primary_action,
            _ => StylusButtonAction::None,
        };
        (fallback != StylusButtonAction::None).then_some(fallback)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ManualPenSetup {
    #[default]
    Auto,
    AndroidStylus,
    DesktopPenTablet,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabletTelemetry {
    /// True when real pen pointer input was observed on a mobile/tablet environment (seen this session).
    pub stylus_seen: bool,
    /// True when real pen pointer input was observed on desktop/ambiguous environment without WebHID confirmation.
    pub unknown_pen_seen: bool,
    /// True only when an authorized WebHID digitizer device is currently reported by the browser.
    pub pen_tablet_connected: bool,
    pub pen_tablet_brand: Option<String>,
    pub webhid_supported: bool,
    /// True when the user tested the pad with a mouse event (e.g. tablet driver emulating mouse).
    pub mouse_only_hint: bool,
    pub pressure_pct: u8,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub buttons_mask: u16,
    pub last_sample_ms: u64,
}

impl TabletTelemetry {
    pub fn any_pen_seen(&self) -> bool {
        self.stylus_seen || self.unknown_pen_seen || self.pen_tablet_connected
    }

    /// Record real pen pointer input (`pointerType == "pen"` or hardware tilt/twist).
    /// Never called for finger touch, ordinary mouse, or keyboard shortcuts.
    /// Throttles visible numeric telemetry to ~10 Hz and skips no-op updates.
    pub fn record_pen_pointer(
        signal: RwSignal<TabletTelemetry>,
        ev: &web_sys::PointerEvent,
        now_ms: u64,
        modal_open: bool,
    ) {
        let mobile_tablet = is_mobile_or_tablet_env();
        let p_pct = (ev.pressure().clamp(0.0, 1.0) * 100.0).round() as u8;
        let tx = ev.tilt_x();
        let ty = ev.tilt_y();
        let mask = ev.buttons();

        let should_update = signal
            .try_with_untracked(|t| {
                let evidence_missing = if mobile_tablet {
                    !t.stylus_seen
                } else {
                    !t.unknown_pen_seen
                };
                if evidence_missing || t.mouse_only_hint {
                    return true;
                }
                if !modal_open {
                    return false;
                }
                if now_ms.saturating_sub(t.last_sample_ms) < 100 {
                    return false;
                }
                t.pressure_pct != p_pct
                    || t.tilt_x != tx
                    || t.tilt_y != ty
                    || t.buttons_mask != mask
            })
            .unwrap_or(false);

        if !should_update {
            return;
        }

        let _ = signal.try_update(|t| {
            if mobile_tablet {
                t.stylus_seen = true;
            } else {
                t.unknown_pen_seen = true;
            }
            t.mouse_only_hint = false;
            t.pressure_pct = p_pct;
            t.tilt_x = tx;
            t.tilt_y = ty;
            t.buttons_mask = mask;
            t.last_sample_ms = now_ms;
        });
    }
}

fn is_mobile_or_tablet_env() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        let Some(win) = web_sys::window() else {
            return false;
        };
        let ua = win
            .navigator()
            .user_agent()
            .unwrap_or_default()
            .to_lowercase();
        if ua.contains("android")
            || ua.contains("ipad")
            || ua.contains("tablet")
            || ua.contains("mobile")
            || ua.contains("harmonyos")
        {
            return true;
        }
        // iPadOS Safari reports Macintosh UA but has coarse primary pointer.
        if let Ok(Some(mql)) = win.match_media("(pointer: coarse)") {
            if mql.matches() {
                return true;
            }
        }
        false
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PenSettingsTab {
    Stylus,
    PenTablet,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureSlot {
    Primary,
    Secondary,
}

fn vendor_id_to_brand(vid: u32) -> Option<&'static str> {
    match vid {
        0x056a => Some("Wacom"),
        0x28bd => Some("XP-Pen / UGEE"),
        0x256c => Some("Huion / Gaomon"),
        0x2feb => Some("Veikk"),
        0x2179 => Some("Xencelabs"),
        0x0b57 => Some("Hanvon"),
        _ => None,
    }
}

fn hid_device_is_digitizer(dev: &wasm_bindgen::JsValue, known_brand: bool) -> bool {
    let Ok(collections_val) =
        js_sys::Reflect::get(dev, &wasm_bindgen::JsValue::from_str("collections"))
    else {
        return known_brand;
    };
    if !js_sys::Array::is_array(&collections_val) {
        return known_brand;
    }
    let cols = js_sys::Array::from(&collections_val);
    if cols.length() == 0 {
        return known_brand;
    }
    for j in 0..cols.length() {
        let col = cols.get(j);
        let usage_page =
            js_sys::Reflect::get(&col, &wasm_bindgen::JsValue::from_str("usagePage"))
                .ok()
                .and_then(|v| v.as_f64())
                .map(|v| v as u32)
                .unwrap_or(0);
        // HID Usage Page 0x0D (13) = Digitizers (Pen, Graphics Tablet, etc.)
        if usage_page == 0x0D {
            return true;
        }
    }
    false
}

fn probe_webhid_tablet(
    telemetry: RwSignal<TabletTelemetry>,
    probe_gen: RwSignal<u64>,
    expected_gen: u64,
    is_open: RwSignal<bool>,
) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let nav = win.navigator();
    let Ok(hid) = js_sys::Reflect::get(nav.as_ref(), &wasm_bindgen::JsValue::from_str("hid"))
    else {
        let _ = telemetry.try_update(|t| t.webhid_supported = false);
        return;
    };
    if hid.is_undefined() || hid.is_null() {
        let _ = telemetry.try_update(|t| t.webhid_supported = false);
        return;
    }
    let Ok(get_devices_fn) =
        js_sys::Reflect::get(&hid, &wasm_bindgen::JsValue::from_str("getDevices"))
    else {
        let _ = telemetry.try_update(|t| t.webhid_supported = false);
        return;
    };
    let Ok(f) = get_devices_fn.dyn_into::<js_sys::Function>() else {
        let _ = telemetry.try_update(|t| t.webhid_supported = false);
        return;
    };
    let _ = telemetry.try_update(|t| t.webhid_supported = true);
    let Ok(promise_val) = f.call0(&hid) else {
        return;
    };
    let Ok(promise) = promise_val.dyn_into::<js_sys::Promise>() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let Ok(devs_val) = wasm_bindgen_futures::JsFuture::from(promise).await else {
            return;
        };
        if !is_open.try_get_untracked().unwrap_or(false)
            || probe_gen.try_get_untracked().unwrap_or(0) != expected_gen
        {
            return;
        }
        let arr = js_sys::Array::from(&devs_val);
        let mut found_brand: Option<String> = None;
        let mut found_digitizer = false;
        for i in 0..arr.length() {
            let dev = arr.get(i);
            let vid = js_sys::Reflect::get(&dev, &wasm_bindgen::JsValue::from_str("vendorId"))
                .ok()
                .and_then(|v| v.as_f64())
                .map(|v| v as u32)
                .unwrap_or(0);
            let brand = vendor_id_to_brand(vid);
            if hid_device_is_digitizer(&dev, brand.is_some()) {
                found_digitizer = true;
                found_brand = brand.map(ToString::to_string).or_else(|| {
                    js_sys::Reflect::get(&dev, &wasm_bindgen::JsValue::from_str("productName"))
                        .ok()
                        .and_then(|v| v.as_string())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                });
                break;
            }
        }
        let _ = telemetry.try_update(|t| {
            t.pen_tablet_connected = found_digitizer;
            t.pen_tablet_brand = if found_digitizer { found_brand } else { None };
        });
    });
}

fn dialog_is_open(el: &web_sys::HtmlElement) -> bool {
    js_sys::Reflect::get(el.as_ref(), &wasm_bindgen::JsValue::from_str("open"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn call_dialog_method(el: &web_sys::HtmlElement, method: &str) {
    if let Ok(val) = js_sys::Reflect::get(el.as_ref(), &wasm_bindgen::JsValue::from_str(method)) {
        if let Ok(func) = val.dyn_into::<js_sys::Function>() {
            let _ = func.call0(el.as_ref());
        }
    }
}

const TABLET_SHORTCUTS: [(&str, &str); 9] = [
    ("P", "Pen / Draw"),
    ("E", "Eraser"),
    ("L", "Lasso / Select"),
    ("H", "Hand / Pan"),
    ("T", "Text"),
    ("R", "Rectangle"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Y", "Redo"),
    ("Space", "Hold to Pan"),
];

#[component]
pub fn PenSettingsModal(
    is_open: RwSignal<bool>,
    settings: RwSignal<StylusSettings>,
    telemetry: RwSignal<TabletTelemetry>,
    return_focus_to: NodeRef<leptos::html::Button>,
) -> impl IntoView {
    let active_tab = RwSignal::new(PenSettingsTab::Stylus);
    let capturing_slot = RwSignal::new(Option::<CaptureSlot>::None);
    let manual_setup = RwSignal::new(ManualPenSetup::Auto);
    let probe_gen = RwSignal::new(0u64);
    let dialog_ref = NodeRef::<leptos::html::Dialog>::new();
    let close_btn_ref = NodeRef::<leptos::html::Button>::new();
    let was_open = StoredValue::new(false);

    // Sync native top-layer <dialog> with Leptos open signal, probe WebHID once per open, and manage focus.
    Effect::new(move |_| {
        let open = is_open.get();
        let dlg_opt = dialog_ref.get();
        if open {
            if let Some(dlg) = dlg_opt {
                let html_el: &web_sys::HtmlElement = dlg.as_ref();
                if !dialog_is_open(html_el) {
                    call_dialog_method(html_el, "showModal");
                }
            }
            if !was_open.get_value() {
                was_open.set_value(true);
                let next_gen = probe_gen.get_untracked().wrapping_add(1);
                let _ = probe_gen.try_set(next_gen);
                probe_webhid_tablet(telemetry, probe_gen, next_gen, is_open);
                if let Some(btn) = close_btn_ref.get_untracked() {
                    let _ = btn.focus();
                }
            }
        } else {
            let _ = capturing_slot.try_set(None);
            if let Some(dlg) = dlg_opt {
                let html_el: &web_sys::HtmlElement = dlg.as_ref();
                if dialog_is_open(html_el) {
                    call_dialog_method(html_el, "close");
                }
            }
            if was_open.get_value() {
                was_open.set_value(false);
                if let Some(btn) = return_focus_to.get_untracked() {
                    let _ = btn.focus();
                }
            }
        }
    });

    // Listen for WebHID disconnect events only while settings are open.
    Effect::new(move |_| {
        if !is_open.get() {
            return;
        }
        let Some(win) = web_sys::window() else {
            return;
        };
        let nav = win.navigator();
        let Ok(hid) = js_sys::Reflect::get(nav.as_ref(), &wasm_bindgen::JsValue::from_str("hid"))
        else {
            return;
        };
        if hid.is_undefined() || hid.is_null() {
            return;
        }
        let Ok(hid_target) = hid.dyn_into::<web_sys::EventTarget>() else {
            return;
        };
        let on_disconnect = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            let next_gen = probe_gen.try_get_untracked().unwrap_or(0).wrapping_add(1);
            let _ = probe_gen.try_set(next_gen);
            probe_webhid_tablet(telemetry, probe_gen, next_gen, is_open);
        });
        let _ = hid_target.add_event_listener_with_callback(
            "disconnect",
            on_disconnect.as_ref().unchecked_ref(),
        );
        let holder = StoredValue::new_local((hid_target, on_disconnect));
        on_cleanup(move || {
            holder.with_value(|(target, cb)| {
                let _ = target.remove_event_listener_with_callback(
                    "disconnect",
                    cb.as_ref().unchecked_ref(),
                );
            });
        });
    });

    // Live-capture listener for Bluetooth stylus keys & barrel buttons when "Detect Button" is active.
    Effect::new(move |_| {
        let Some(slot) = capturing_slot.get() else {
            return;
        };
        let Some(win) = web_sys::window() else {
            return;
        };

        let on_key = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |ev: web_sys::KeyboardEvent| {
                ev.prevent_default();
                ev.stop_propagation();
                let raw_key = ev.key();
                if raw_key == "Escape" {
                    let _ = capturing_slot.try_set(None);
                    return;
                }
                let captured = if raw_key.is_empty() || raw_key == "Unidentified" {
                    let code = ev.code();
                    if code.is_empty() {
                        return;
                    }
                    code
                } else {
                    raw_key
                };
                let _ = settings.try_update(|s| match slot {
                    CaptureSlot::Primary => s.primary_key = Some(captured),
                    CaptureSlot::Secondary => s.secondary_key = Some(captured),
                });
                let _ = capturing_slot.try_set(None);
            },
        );

        let on_ptr_down = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |ev: web_sys::PointerEvent| {
                if let Some(label) = pointer_button_label_from_event(ev.button(), ev.buttons()) {
                    ev.prevent_default();
                    ev.stop_propagation();
                    let _ = settings.try_update(|s| match slot {
                        CaptureSlot::Primary => s.primary_key = Some(label.to_string()),
                        CaptureSlot::Secondary => s.secondary_key = Some(label.to_string()),
                    });
                    let _ = capturing_slot.try_set(None);
                }
            },
        );

        let on_ptr_move = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |ev: web_sys::PointerEvent| {
                let mask = ev.buttons();
                if (mask & 62) == 0 {
                    return;
                }
                if let Some(label) = pointer_button_label_from_event(-1, mask) {
                    ev.prevent_default();
                    ev.stop_propagation();
                    let _ = settings.try_update(|s| match slot {
                        CaptureSlot::Primary => s.primary_key = Some(label.to_string()),
                        CaptureSlot::Secondary => s.secondary_key = Some(label.to_string()),
                    });
                    let _ = capturing_slot.try_set(None);
                }
            },
        );

        let on_auxclick = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(
            move |ev: web_sys::MouseEvent| {
                if let Some(label) = pointer_button_label_from_event(ev.button(), ev.buttons()) {
                    ev.prevent_default();
                    ev.stop_propagation();
                    let _ = settings.try_update(|s| match slot {
                        CaptureSlot::Primary => s.primary_key = Some(label.to_string()),
                        CaptureSlot::Secondary => s.secondary_key = Some(label.to_string()),
                    });
                    let _ = capturing_slot.try_set(None);
                }
            },
        );

        let on_ctx = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(
            move |ev: web_sys::MouseEvent| {
                ev.prevent_default();
                ev.stop_propagation();
            },
        );

        let _ = win.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
        let _ = win
            .add_event_listener_with_callback("pointerdown", on_ptr_down.as_ref().unchecked_ref());
        let _ = win
            .add_event_listener_with_callback("pointermove", on_ptr_move.as_ref().unchecked_ref());
        let _ = win
            .add_event_listener_with_callback("auxclick", on_auxclick.as_ref().unchecked_ref());
        let _ =
            win.add_event_listener_with_callback("contextmenu", on_ctx.as_ref().unchecked_ref());

        let listeners =
            StoredValue::new_local((on_key, on_ptr_down, on_ptr_move, on_auxclick, on_ctx));
        on_cleanup(move || {
            if let Some(w) = web_sys::window() {
                listeners.with_value(|(on_key, on_ptr_down, on_ptr_move, on_auxclick, on_ctx)| {
                    let _ = w.remove_event_listener_with_callback(
                        "keydown",
                        on_key.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointerdown",
                        on_ptr_down.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointermove",
                        on_ptr_move.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "auxclick",
                        on_auxclick.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "contextmenu",
                        on_ctx.as_ref().unchecked_ref(),
                    );
                });
            }
        });
    });

    let close_modal = move || {
        let _ = capturing_slot.try_set(None);
        let _ = is_open.try_set(false);
    };

    let on_test_pad_pointer = move |ev: web_sys::PointerEvent, is_down: bool| {
        let ptype = ev.pointer_type();
        let is_pen = ptype == "pen"
            || (ptype != "mouse" && (ev.tilt_x() != 0 || ev.tilt_y() != 0 || ev.twist() != 0));
        if is_pen {
            let ts = js_sys::Date::now() as u64;
            TabletTelemetry::record_pen_pointer(telemetry, &ev, ts, true);
        } else if is_down && ptype == "mouse" {
            let _ = telemetry.try_update(|t| {
                t.mouse_only_hint = true;
            });
        }
    };

    let on_tabs_keydown = move |ev: web_sys::KeyboardEvent| match ev.key().as_str() {
        "ArrowRight" | "ArrowLeft" | "Home" | "End" => {
            ev.prevent_default();
            let next = match ev.key().as_str() {
                "Home" => PenSettingsTab::Stylus,
                "End" => PenSettingsTab::PenTablet,
                _ => {
                    if active_tab.get_untracked() == PenSettingsTab::Stylus {
                        PenSettingsTab::PenTablet
                    } else {
                        PenSettingsTab::Stylus
                    }
                }
            };
            let _ = active_tab.try_set(next);
        }
        _ => {}
    };

    view! {
        <dialog
            node_ref=dialog_ref
            class="wb-pen-dialog"
            aria-labelledby="wb-pen-dialog-title"
            on:cancel=move |ev: web_sys::Event| {
                if capturing_slot.get_untracked().is_some() {
                    ev.prevent_default();
                    let _ = capturing_slot.try_set(None);
                } else {
                    ev.prevent_default();
                    close_modal();
                }
            }
            on:close=move |_| {
                if is_open.try_get_untracked().unwrap_or(false) {
                    close_modal();
                }
            }
            on:click=move |ev: web_sys::MouseEvent| {
                if let (Some(dlg), Some(target)) = (dialog_ref.get_untracked(), ev.target()) {
                    let dlg_node: &web_sys::Node = dlg.as_ref();
                    if let Ok(target_node) = target.dyn_into::<web_sys::Node>() {
                        if dlg_node.is_same_node(Some(&target_node)) {
                            close_modal();
                        }
                    }
                }
            }
        >
            {move || is_open.get().then(|| view! {
                <div
                    class="wb-pen-modal-shell"
                    on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                >
                    <div class="wb-pen-modal-header">
                        <div class="wb-pen-modal-title">
                            <Icon kind=IconKind::PenTool size=16 />
                            <h2 id="wb-pen-dialog-title">"Pen & Stylus"</h2>
                        </div>
                        <button
                            node_ref=close_btn_ref
                            type="button"
                            class="wb-pen-modal-close"
                            aria-label="Close Pen & Stylus settings"
                            on:click=move |_| close_modal()
                        >
                            <Icon kind=IconKind::X size=15 />
                        </button>
                    </div>

                    <div class="wb-pen-tabs" role="tablist" aria-label="Pen device categories" on:keydown=on_tabs_keydown>
                        <button
                            type="button"
                            role="tab"
                            id="wb-pen-tab-stylus"
                            aria-controls="wb-pen-panel-stylus"
                            aria-selected=move || if active_tab.get() == PenSettingsTab::Stylus { "true" } else { "false" }
                            class=move || if active_tab.get() == PenSettingsTab::Stylus { "wb-pen-tab active" } else { "wb-pen-tab" }
                            on:click=move |_| { let _ = active_tab.try_set(PenSettingsTab::Stylus); }
                        >
                            <span>"Stylus"</span>
                            {move || telemetry.with(|t| t.stylus_seen).then(|| view! {
                                <span class="wb-pen-tab-dot" title="Stylus input seen this session" />
                            })}
                        </button>
                        <button
                            type="button"
                            role="tab"
                            id="wb-pen-tab-tablet"
                            aria-controls="wb-pen-panel-tablet"
                            aria-selected=move || if active_tab.get() == PenSettingsTab::PenTablet { "true" } else { "false" }
                            class=move || if active_tab.get() == PenSettingsTab::PenTablet { "wb-pen-tab active" } else { "wb-pen-tab" }
                            on:click=move |_| { let _ = active_tab.try_set(PenSettingsTab::PenTablet); }
                        >
                            <span>"Pen Tablet"</span>
                            {move || telemetry.with(|t| t.pen_tablet_connected).then(|| view! {
                                <span class="wb-pen-tab-dot" title="Connected pen tablet detected" />
                            })}
                        </button>
                    </div>

                    {move || match active_tab.get() {
                        PenSettingsTab::Stylus => {
                            let s = settings.get();
                            let t = telemetry.get();
                            let preset = s.preset;
                            let primary_lbl = preset.primary_button_label();
                            let secondary_lbl = preset.secondary_button_label();
                            let p_key = s.primary_key.clone();
                            let s_key = s.secondary_key.clone();
                            let cap_now = capturing_slot.get();

                            let (stylus_badge, stylus_title, stylus_sub, stylus_active) = if t.stylus_seen {
                                (
                                    "Seen this session",
                                    "Stylus detected",
                                    "Inferred from pen input on this mobile/tablet browser. Does not verify Bluetooth pairing or brand.",
                                    true,
                                )
                            } else if t.unknown_pen_seen {
                                (
                                    "Seen this session",
                                    "Pen input detected — device type unknown",
                                    "Pen pointer events were received, but browsers cannot tell an integrated stylus from an external digitizer on this device.",
                                    false,
                                )
                            } else if t.mouse_only_hint {
                                (
                                    "Mouse input",
                                    "No stylus pointer detected yet",
                                    "Only mouse input was seen in the test pad. Touch or hover with your stylus below to check.",
                                    false,
                                )
                            } else {
                                (
                                    "Not seen yet",
                                    "Waiting for stylus input",
                                    "Hover or touch the test pad below (or the canvas) with your Android/tablet stylus. Finger touch is ignored.",
                                    false,
                                )
                            };

                            view! {
                                <div class="wb-pen-body" role="tabpanel" id="wb-pen-panel-stylus" aria-labelledby="wb-pen-tab-stylus">
                                    <div class=if stylus_active { "wb-pen-status-card detected" } else { "wb-pen-status-card" }>
                                        <div class="wb-pen-status-head">
                                            <Icon kind=if stylus_active { IconKind::CheckCircle2 } else { IconKind::PenTool } size=15 />
                                            <span class="wb-pen-status-title">{stylus_title}</span>
                                            <span class="wb-pen-status-badge">{stylus_badge}</span>
                                        </div>
                                        <p class="wb-pen-status-sub">{stylus_sub}</p>
                                        <div
                                            class="wb-pen-test-pad"
                                            on:pointerdown=move |ev| on_test_pad_pointer(ev, true)
                                            on:pointermove=move |ev| on_test_pad_pointer(ev, false)
                                        >
                                            <span>"Try your pen here (hover or tap — does not draw)"</span>
                                        </div>
                                    </div>

                                    <div class="wb-pen-section">
                                        <div class="wb-pen-section-title">"Stylus Preset (Android & Tablet)"</div>
                                        <div class="wb-pen-presets">
                                            {[StylusPreset::RedmiSmartPen, StylusPreset::SamsungSPen, StylusPreset::GenericAndroid]
                                                .into_iter()
                                                .map(|p| {
                                                    let active = preset == p;
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class=if active { "wb-pen-preset-btn active" } else { "wb-pen-preset-btn" }
                                                            on:click=move |_| {
                                                                let _ = settings.try_update(|st| st.preset = p);
                                                            }
                                                        >
                                                            {p.label()}
                                                        </button>
                                                    }
                                                })
                                                .collect_view()}
                                        </div>
                                    </div>

                                    <div class="wb-pen-section">
                                        <div class="wb-pen-section-title">"Button Actions (Whiteboard & Notebook)"</div>

                                        <div class="wb-pen-row">
                                            <div class="wb-pen-row-info">
                                                <span class="wb-pen-row-label">{primary_lbl}</span>
                                                <div class="wb-pen-capture-wrap">
                                                    <button
                                                        type="button"
                                                        class=if cap_now == Some(CaptureSlot::Primary) { "wb-pen-capture-pill listening" } else { "wb-pen-capture-pill" }
                                                        on:click=move |_| {
                                                            let _ = capturing_slot.try_update(|c| {
                                                                *c = if *c == Some(CaptureSlot::Primary) { None } else { Some(CaptureSlot::Primary) };
                                                            });
                                                        }
                                                    >
                                                        {if cap_now == Some(CaptureSlot::Primary) {
                                                            "Press stylus button… (Esc to cancel)".to_string()
                                                        } else if let Some(ref k) = p_key {
                                                            format!("Bound: {k}")
                                                        } else {
                                                            "Detect Button".to_string()
                                                        }}
                                                    </button>
                                                    {p_key.is_some().then(|| view! {
                                                        <button
                                                            type="button"
                                                            class="wb-pen-clear-btn"
                                                            title="Clear captured binding"
                                                            on:click=move |_| {
                                                                let _ = settings.try_update(|st| st.primary_key = None);
                                                            }
                                                        >
                                                            "Clear"
                                                        </button>
                                                    })}
                                                </div>
                                            </div>
                                            <select
                                                class="wb-pen-select"
                                                aria-label="Primary stylus button action"
                                                prop:value=s.primary_action.as_str()
                                                on:change=move |ev| {
                                                    let val = event_target_value(&ev);
                                                    let act = StylusButtonAction::from_str_key(&val);
                                                    let _ = settings.try_update(|st| st.primary_action = act);
                                                }
                                            >
                                                {StylusButtonAction::ALL.into_iter().map(|act| {
                                                    let selected = s.primary_action == act;
                                                    view! {
                                                        <option value=act.as_str() selected=selected>{act.label()}</option>
                                                    }
                                                }).collect_view()}
                                            </select>
                                        </div>

                                        {secondary_lbl.map(|lbl| view! {
                                            <div class="wb-pen-row">
                                                <div class="wb-pen-row-info">
                                                    <span class="wb-pen-row-label">{lbl}</span>
                                                    <div class="wb-pen-capture-wrap">
                                                        <button
                                                            type="button"
                                                            class=if cap_now == Some(CaptureSlot::Secondary) { "wb-pen-capture-pill listening" } else { "wb-pen-capture-pill" }
                                                            on:click=move |_| {
                                                                let _ = capturing_slot.try_update(|c| {
                                                                    *c = if *c == Some(CaptureSlot::Secondary) { None } else { Some(CaptureSlot::Secondary) };
                                                                });
                                                            }
                                                        >
                                                            {if cap_now == Some(CaptureSlot::Secondary) {
                                                                "Press stylus button… (Esc to cancel)".to_string()
                                                            } else if let Some(ref k) = s_key {
                                                                format!("Bound: {k}")
                                                            } else {
                                                                "Detect Button".to_string()
                                                            }}
                                                        </button>
                                                        {s_key.is_some().then(|| view! {
                                                            <button
                                                                type="button"
                                                                class="wb-pen-clear-btn"
                                                                title="Clear captured binding"
                                                                on:click=move |_| {
                                                                    let _ = settings.try_update(|st| st.secondary_key = None);
                                                                }
                                                            >
                                                                "Clear"
                                                            </button>
                                                        })}
                                                    </div>
                                                </div>
                                                <select
                                                    class="wb-pen-select"
                                                    aria-label="Secondary stylus button action"
                                                    prop:value=s.secondary_action.as_str()
                                                    on:change=move |ev| {
                                                        let val = event_target_value(&ev);
                                                        let act = StylusButtonAction::from_str_key(&val);
                                                        let _ = settings.try_update(|st| st.secondary_action = act);
                                                    }
                                                >
                                                    {StylusButtonAction::ALL.into_iter().map(|act| {
                                                        let selected = s.secondary_action == act;
                                                        view! {
                                                            <option value=act.as_str() selected=selected>{act.label()}</option>
                                                        }
                                                    }).collect_view()}
                                                </select>
                                            </div>
                                        })}
                                    </div>
                                </div>
                            }.into_any()
                        }
                        PenSettingsTab::PenTablet => {
                            let t = telemetry.get();
                            let pass_through = settings.with(|s| s.tablet_pass_through);
                            let manual = manual_setup.get();
                            let (badge_text, status_title, status_sub, is_confirmed) = if t.pen_tablet_connected {
                                let title = if let Some(ref b) = t.pen_tablet_brand {
                                    format!("Pen tablet detected — {b}")
                                } else {
                                    "Pen tablet detected".to_string()
                                };
                                (
                                    "Connected HID",
                                    title,
                                    "Authorized digitizer reported by WebHID (does not guarantee it sent the last stroke). Express keys are configured in your tablet driver.".to_string(),
                                    true,
                                )
                            } else if t.unknown_pen_seen {
                                (
                                    "Seen this session",
                                    "Pen input detected — device type unknown".to_string(),
                                    "Pen pointer events were received, but the browser cannot confirm whether the hardware is an external pen tablet or built-in pen.".to_string(),
                                    false,
                                )
                            } else if t.mouse_only_hint {
                                (
                                    "Mouse input",
                                    "Tablet driver may be sending mouse events".to_string(),
                                    "Only mouse input was seen in the test pad. Enable Windows Ink / Pen API in your tablet driver for pressure and pen detection.".to_string(),
                                    false,
                                )
                            } else if !t.webhid_supported {
                                (
                                    "Limited browser info",
                                    "No pen tablet confirmed".to_string(),
                                    "This browser does not expose WebHID tablet info. Hover or draw with your pen below to inspect pointer telemetry, or pick a manual setup profile.".to_string(),
                                    false,
                                )
                            } else {
                                (
                                    "Not connected",
                                    "No authorized pen tablet found".to_string(),
                                    "WebHID only lists previously authorized digitizers without prompting. Hover your pen on the test pad below to verify pressure & tilt.".to_string(),
                                    false,
                                )
                            };

                            view! {
                                <div class="wb-pen-body" role="tabpanel" id="wb-pen-panel-tablet" aria-labelledby="wb-pen-tab-tablet">
                                    <div class=if is_confirmed { "wb-pen-status-card detected" } else { "wb-pen-status-card" }>
                                        <div class="wb-pen-status-head">
                                            <Icon kind=if is_confirmed { IconKind::CheckCircle2 } else { IconKind::Sliders } size=15 />
                                            <span class="wb-pen-status-title">{status_title}</span>
                                            <span class="wb-pen-status-badge">{badge_text}</span>
                                        </div>
                                        <p class="wb-pen-status-sub">{status_sub}</p>
                                        <div
                                            class="wb-pen-test-pad"
                                            on:pointerdown=move |ev| on_test_pad_pointer(ev, true)
                                            on:pointermove=move |ev| on_test_pad_pointer(ev, false)
                                        >
                                            <span>"Try your pen here (hover or tap — does not draw)"</span>
                                        </div>
                                        <div class="wb-pen-telemetry-grid">
                                            <div class="wb-pen-telemetry-item">
                                                <span class="wb-pen-telemetry-label">"Pressure"</span>
                                                <span class="wb-pen-telemetry-val">{format!("{}%", t.pressure_pct)}</span>
                                            </div>
                                            <div class="wb-pen-telemetry-item">
                                                <span class="wb-pen-telemetry-label">"Tilt X / Y"</span>
                                                <span class="wb-pen-telemetry-val">{format!("{}° / {}°", t.tilt_x, t.tilt_y)}</span>
                                            </div>
                                            <div class="wb-pen-telemetry-item">
                                                <span class="wb-pen-telemetry-label">"Buttons"</span>
                                                <span class="wb-pen-telemetry-val">{format!("0x{:02x}", t.buttons_mask)}</span>
                                            </div>
                                        </div>
                                    </div>

                                    {(!is_confirmed).then(|| view! {
                                        <div class="wb-pen-section">
                                            <div class="wb-pen-section-title">"Manual Setup Choice (Not Auto-Detected)"</div>
                                            <div class="wb-pen-manual-row">
                                                <button
                                                    type="button"
                                                    class=if manual == ManualPenSetup::Auto { "wb-pen-preset-btn active" } else { "wb-pen-preset-btn" }
                                                    on:click=move |_| { let _ = manual_setup.try_set(ManualPenSetup::Auto); }
                                                >
                                                    "Default (Auto)"
                                                </button>
                                                <button
                                                    type="button"
                                                    class=if manual == ManualPenSetup::DesktopPenTablet { "wb-pen-preset-btn active" } else { "wb-pen-preset-btn" }
                                                    on:click=move |_| { let _ = manual_setup.try_set(ManualPenSetup::DesktopPenTablet); }
                                                >
                                                    "Desktop Pen Tablet Reference"
                                                </button>
                                                <button
                                                    type="button"
                                                    class=if manual == ManualPenSetup::AndroidStylus { "wb-pen-preset-btn active" } else { "wb-pen-preset-btn" }
                                                    on:click=move |_| {
                                                        let _ = manual_setup.try_set(ManualPenSetup::AndroidStylus);
                                                        let _ = active_tab.try_set(PenSettingsTab::Stylus);
                                                    }
                                                >
                                                    "Switch to Android Stylus Tab"
                                                </button>
                                            </div>
                                        </div>
                                    })}

                                    <div class="wb-pen-section">
                                        <label class="wb-pen-toggle-row">
                                            <input
                                                type="checkbox"
                                                prop:checked=pass_through
                                                on:change=move |ev| {
                                                    let checked = event_target_checked(&ev);
                                                    let _ = settings.try_update(|st| st.tablet_pass_through = checked);
                                                }
                                            />
                                            <div class="wb-pen-toggle-text">
                                                <span class="wb-pen-row-label">"Pass through tablet driver shortcuts"</span>
                                                <span class="wb-pen-status-sub">"Lets XP-Pen, Wacom, and Huion driver bindings pass through without Android stylus interception."</span>
                                            </div>
                                        </label>
                                    </div>

                                    <div class="wb-pen-section">
                                        <div class="wb-pen-section-title">"Shortcut Reference (for your tablet driver)"</div>
                                        <div class="wb-pen-shortcuts-grid">
                                            {TABLET_SHORTCUTS.into_iter().map(|(kbd, desc)| view! {
                                                <div class="wb-pen-shortcut-item">
                                                    <kbd class="wb-pen-kbd">{kbd}</kbd>
                                                    <span>{desc}</span>
                                                </div>
                                            }).collect_view()}
                                        </div>
                                    </div>
                                </div>
                            }.into_any()
                        }
                    }}
                </div>
            })}
        </dialog>
    }
}
