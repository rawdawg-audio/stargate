//! Translation of baseview window events into egui input.
//!
//! Keyboard policy (TDD §8): keys reach egui, but only keys the editor acts
//! on (Space to pause, Escape to leave presentation, text entry while a text
//! field has focus) are reported to the host as captured; everything else is
//! returned as ignored so host shortcuts keep working.

use baseview::{Event, EventStatus, MouseButton, MouseEvent, ScrollDelta, WindowEvent};
use keyboard_types::{Key, KeyState, Modifiers, NamedKey};

/// Input collected between frames.
#[derive(Debug, Default)]
pub struct InputState {
    pub events: Vec<egui::Event>,
    pub pointer: Option<egui::Pos2>,
    pub modifiers: egui::Modifiers,
    pub focused: bool,
    /// Logical points per physical pixel inverse (pixels per point).
    pub pixels_per_point: f32,
    /// Space pressed while the editor had focus and no text field did.
    pub toggle_pause: bool,
    /// Escape pressed.
    pub escape: bool,
}

fn modifiers(m: Modifiers) -> egui::Modifiers {
    egui::Modifiers {
        alt: m.contains(Modifiers::ALT),
        ctrl: m.contains(Modifiers::CONTROL),
        shift: m.contains(Modifiers::SHIFT),
        mac_cmd: false,
        command: m.contains(Modifiers::CONTROL),
    }
}

fn button(b: MouseButton) -> Option<egui::PointerButton> {
    match b {
        MouseButton::Left => Some(egui::PointerButton::Primary),
        MouseButton::Right => Some(egui::PointerButton::Secondary),
        MouseButton::Middle => Some(egui::PointerButton::Middle),
        _ => None,
    }
}

fn key(k: &Key) -> Option<egui::Key> {
    use egui::Key as E;
    Some(match k {
        Key::Named(NamedKey::ArrowDown) => E::ArrowDown,
        Key::Named(NamedKey::ArrowLeft) => E::ArrowLeft,
        Key::Named(NamedKey::ArrowRight) => E::ArrowRight,
        Key::Named(NamedKey::ArrowUp) => E::ArrowUp,
        Key::Named(NamedKey::Escape) => E::Escape,
        Key::Named(NamedKey::Tab) => E::Tab,
        Key::Named(NamedKey::Backspace) => E::Backspace,
        Key::Named(NamedKey::Enter) => E::Enter,
        Key::Named(NamedKey::Delete) => E::Delete,
        Key::Named(NamedKey::Home) => E::Home,
        Key::Named(NamedKey::End) => E::End,
        Key::Character(s) if s == " " => E::Space,
        Key::Character(s) => {
            let c = s.chars().next()?.to_ascii_uppercase();
            E::from_name(&c.to_string())?
        }
        _ => return None,
    })
}

impl InputState {
    /// Handles one event. `wants_keyboard` is egui's state of the previous
    /// frame (a text field has focus).
    pub fn on_event(&mut self, event: &Event, wants_keyboard: bool) -> EventStatus {
        let ppp = if self.pixels_per_point > 0.0 { self.pixels_per_point } else { 1.0 };
        match event {
            Event::Mouse(m) => {
                match m {
                    MouseEvent::CursorMoved { position, modifiers: mods } => {
                        let p = egui::pos2(position.x as f32 / ppp, position.y as f32 / ppp);
                        self.pointer = Some(p);
                        self.modifiers = modifiers(*mods);
                        self.events.push(egui::Event::PointerMoved(p));
                    }
                    MouseEvent::ButtonPressed { button: b, modifiers: mods }
                    | MouseEvent::ButtonReleased { button: b, modifiers: mods } => {
                        if let (Some(pos), Some(b)) = (self.pointer, button(*b)) {
                            self.modifiers = modifiers(*mods);
                            self.events.push(egui::Event::PointerButton {
                                pos,
                                button: b,
                                pressed: matches!(m, MouseEvent::ButtonPressed { .. }),
                                modifiers: self.modifiers,
                            });
                        }
                    }
                    MouseEvent::WheelScrolled { delta, modifiers: mods } => {
                        let (unit, d) = match delta {
                            ScrollDelta::Lines { x, y } => (egui::MouseWheelUnit::Line, egui::vec2(*x, *y)),
                            ScrollDelta::Pixels { x, y } => (egui::MouseWheelUnit::Point, egui::vec2(*x, *y) / ppp),
                        };
                        self.events.push(egui::Event::MouseWheel {
                            unit,
                            delta: d,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                            modifiers: modifiers(*mods),
                        });
                    }
                    MouseEvent::CursorLeft => {
                        self.pointer = None;
                        self.events.push(egui::Event::PointerGone);
                    }
                    _ => {}
                }
                EventStatus::Captured
            }
            Event::Keyboard(k) => {
                let pressed = k.state == KeyState::Down;
                self.modifiers = modifiers(k.modifiers);
                let mapped = key(&k.key);
                if let Some(ek) = mapped {
                    self.events.push(egui::Event::Key {
                        key: ek,
                        physical_key: None,
                        pressed,
                        repeat: k.repeat,
                        modifiers: self.modifiers,
                    });
                }
                if wants_keyboard {
                    if pressed {
                        if let Key::Character(s) = &k.key {
                            if !self.modifiers.ctrl && !s.chars().any(|c| c.is_control()) {
                                self.events.push(egui::Event::Text(s.clone()));
                            }
                        }
                    }
                    return EventStatus::Captured;
                }
                match mapped {
                    Some(egui::Key::Space) if !self.modifiers.any() => {
                        if pressed && !k.repeat {
                            self.toggle_pause = true;
                        }
                        EventStatus::Captured
                    }
                    Some(egui::Key::Escape) => {
                        if pressed {
                            self.escape = true;
                        }
                        EventStatus::Captured
                    }
                    // Not ours: let the host have it.
                    _ => EventStatus::Ignored,
                }
            }
            Event::Window(w) => {
                match w {
                    WindowEvent::Focused => {
                        self.focused = true;
                        self.events.push(egui::Event::WindowFocused(true));
                    }
                    WindowEvent::Unfocused => {
                        self.focused = false;
                        self.events.push(egui::Event::WindowFocused(false));
                    }
                    _ => {}
                }
                EventStatus::Captured
            }
            _ => EventStatus::Ignored,
        }
    }

    /// Builds the frame's raw input for a window of `size` physical pixels.
    pub fn take_raw(&mut self, size: (u32, u32), time: f64) -> egui::RawInput {
        let ppp = if self.pixels_per_point > 0.0 { self.pixels_per_point } else { 1.0 };
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32 / ppp, size.1 as f32 / ppp))),
            time: Some(time),
            focused: self.focused,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        raw
    }
}
