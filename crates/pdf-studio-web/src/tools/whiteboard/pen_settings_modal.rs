//! Pen & Stylus Settings Modal (2 Tabs: `Stylus` for Android/Tablet styluses & `Pen Tablet` for desktop tablets).

use crate::icons::{Icon, IconKind};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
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
    pub const ALL: [Self; 12] = [
        Self::None,
        Self::HoldToErase,
        Self::ToggleEraser,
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
            Self::ToggleEraser => "Toggle Eraser",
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabletTelemetry {
    pub detected: bool,
    pub brand: Option<String>,
    pub pressure_pct: u8,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub buttons_mask: u16,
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
        _ => None,
    }
}

fn probe_webhid_tablet_brand(telemetry: RwSignal<TabletTelemetry>) {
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
    let Ok(get_devices_fn) =
        js_sys::Reflect::get(&hid, &wasm_bindgen::JsValue::from_str("getDevices"))
    else {
        return;
    };
    let Ok(f) = get_devices_fn.dyn_into::<js_sys::Function>() else {
        return;
    };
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
        let arr = js_sys::Array::from(&devs_val);
        for i in 0..arr.length() {
            let dev = arr.get(i);
            let vid = js_sys::Reflect::get(&dev, &wasm_bindgen::JsValue::from_str("vendorId"))
                .ok()
                .and_then(|v| v.as_f64())
                .map(|v| v as u32)
                .unwrap_or(0);
            if let Some(brand) = vendor_id_to_brand(vid) {
                let _ = telemetry.try_update(|t| {
                    t.detected = true;
                    t.brand = Some(brand.to_string());
                });
                break;
            }
        }
    });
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
) -> impl IntoView {
    let active_tab = RwSignal::new(PenSettingsTab::Stylus);
    let capturing_slot = RwSignal::new(Option::<CaptureSlot>::None);

    // Probe WebHID when modal opens (graceful no-op on unsupported browsers).
    Effect::new(move |_| {
        if is_open.get() {
            probe_webhid_tablet_brand(telemetry);
        } else {
            let _ = capturing_slot.try_set(None);
        }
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
                let key = ev.key();
                if key == "Escape" {
                    let _ = capturing_slot.try_set(None);
                    return;
                }
                let _ = settings.try_update(|s| match slot {
                    CaptureSlot::Primary => s.primary_key = Some(key),
                    CaptureSlot::Secondary => s.secondary_key = Some(key),
                });
                let _ = capturing_slot.try_set(None);
            },
        );

        let on_ptr = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |ev: web_sys::PointerEvent| {
                let btn = ev.button();
                let mask = ev.buttons();
                if btn == 2 || btn == 5 || (mask & 2) != 0 || (mask & 32) != 0 {
                    ev.prevent_default();
                    ev.stop_propagation();
                    let label = if btn == 5 || (mask & 32) != 0 {
                        "PointerButton:5".to_string()
                    } else {
                        "PointerButton:2".to_string()
                    };
                    let _ = settings.try_update(|s| match slot {
                        CaptureSlot::Primary => s.primary_key = Some(label),
                        CaptureSlot::Secondary => s.secondary_key = Some(label),
                    });
                    let _ = capturing_slot.try_set(None);
                }
            },
        );

        let _ = win.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
        let _ =
            win.add_event_listener_with_callback("pointerdown", on_ptr.as_ref().unchecked_ref());

        let listeners = StoredValue::new_local((on_key, on_ptr));
        on_cleanup(move || {
            if let Some(w) = web_sys::window() {
                listeners.with_value(|(on_key, on_ptr)| {
                    let _ = w.remove_event_listener_with_callback(
                        "keydown",
                        on_key.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointerdown",
                        on_ptr.as_ref().unchecked_ref(),
                    );
                });
            }
        });
    });

    view! {
        {move || is_open.get().then(|| view! {
            <div
                class="wb-pen-modal-backdrop"
                on:click=move |_| {
                    let _ = capturing_slot.try_set(None);
                    let _ = is_open.try_set(false);
                }
            >
                <div
                    class="wb-pen-modal"
                    role="dialog"
                    aria-modal="true"
                    aria-label="Pen Settings"
                    on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                >
                    <div class="wb-pen-modal-header">
                        <div class="wb-pen-modal-title">
                            <Icon kind=IconKind::PenTool size=16 />
                            <span>"Pen Settings"</span>
                        </div>
                        <button
                            type="button"
                            class="wb-pen-modal-close"
                            aria-label="Close Pen Settings"
                            on:click=move |_| {
                                let _ = capturing_slot.try_set(None);
                                let _ = is_open.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::X size=15 />
                        </button>
                    </div>

                    <div class="wb-pen-tabs" role="tablist">
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || if active_tab.get() == PenSettingsTab::Stylus { "true" } else { "false" }
                            class=move || if active_tab.get() == PenSettingsTab::Stylus { "wb-pen-tab active" } else { "wb-pen-tab" }
                            on:click=move |_| { let _ = active_tab.try_set(PenSettingsTab::Stylus); }
                        >
                            "Stylus"
                        </button>
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || if active_tab.get() == PenSettingsTab::PenTablet { "true" } else { "false" }
                            class=move || if active_tab.get() == PenSettingsTab::PenTablet { "wb-pen-tab active" } else { "wb-pen-tab" }
                            on:click=move |_| {
                                let _ = active_tab.try_set(PenSettingsTab::PenTablet);
                                probe_webhid_tablet_brand(telemetry);
                            }
                        >
                            "Pen Tablet"
                        </button>
                    </div>

                    {move || match active_tab.get() {
                        PenSettingsTab::Stylus => {
                            let s = settings.get();
                            let preset = s.preset;
                            let primary_lbl = preset.primary_button_label();
                            let secondary_lbl = preset.secondary_button_label();
                            let p_key = s.primary_key.clone();
                            let s_key = s.secondary_key.clone();
                            let cap_now = capturing_slot.get();

                            view! {
                                <div class="wb-pen-body">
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
                            let status_title = if t.detected {
                                if let Some(ref b) = t.brand {
                                    format!("Pen Tablet Detected — {b}")
                                } else {
                                    "Pen Tablet Detected".to_string()
                                }
                            } else {
                                "Waiting for Pen Tablet input".to_string()
                            };
                            let status_sub = if t.detected {
                                "Live pointer telemetry active. Express keys are configured in your tablet driver."
                            } else {
                                "Hover or draw on the canvas with your Wacom, XP-Pen, or Huion stylus to auto-detect."
                            };

                            view! {
                                <div class="wb-pen-body">
                                    <div class=if t.detected { "wb-pen-status-card detected" } else { "wb-pen-status-card" }>
                                        <div class="wb-pen-status-head">
                                            <Icon kind=if t.detected { IconKind::CheckCircle2 } else { IconKind::Sliders } size=15 />
                                            <span>{status_title}</span>
                                        </div>
                                        <p class="wb-pen-status-sub">{status_sub}</p>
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
            </div>
        })}
    }
}
