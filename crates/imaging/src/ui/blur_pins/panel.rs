//! [`BlurPinsPanel`]: the selected pin's rows in the Blur Gallery dialog, its pin buttons and the gallery's keys.

use std::sync::Arc;

use craft_behavior::{EditEvent, EditEvents, Mixed};
use craft_ui::buttons::Button;
use craft_ui::contract::{
    Bind, CanvasGesture, Commands as _, Outcome as _, Props as _, Remember as _, Sampler as _, Show as _, ShowContainer as _, clicked,
};
use craft_ui::display::{Shade, Text};
use craft_ui::form::SliderField;
use craft_ui::layout_components::{Row, Stack};
use craft_ui::runtime::commands::{CommandState, FirePhase};
use craft_ui::runtime::env::{Env, Label, UnitKind};
use craft_ui::style::TypeRole;
use egui::{Response, Ui};

use super::model::{BlurKind, BlurPins};
use super::overlay::BlurPinsCommand;
use super::words::BlurPinsWords;

/// What [`BlurPinsPanel::show`] reports.
#[derive(Debug)]
#[non_exhaustive]
pub struct BlurPinsPanelOutput {
    /// The panel's response.
    pub response: Response,
    /// The amount slider's gesture, with the pins after it; a key or a button of the panel that changed the pins is a
    /// set.
    pub edit: EditEvents<BlurPins>,
    /// H is held: the host shows no pins over the canvas until it is released (Photoshop's H).
    pub hide_pins: bool,
    /// M is held: the host shows the blur mask in the preview's place until it is released, where it can draw one:
    /// black where the image stays sharp, lighter where it blurs more (Photoshop's M).
    pub show_mask: bool,
    /// P was pressed in this pass: the host turns the dialog's preview on or off (Photoshop's P).
    pub toggle_preview: bool,
}

/// The commands the panel declares in its dialog: every one but Add Pin, which stays the app's.
const KEYS: [BlurPinsCommand; 11] = [
    BlurPinsCommand::DeletePin,
    BlurPinsCommand::RemoveAllPins,
    BlurPinsCommand::NudgeLeft,
    BlurPinsCommand::NudgeRight,
    BlurPinsCommand::NudgeUp,
    BlurPinsCommand::NudgeDown,
    BlurPinsCommand::PreviousPin,
    BlurPinsCommand::NextPin,
    BlurPinsCommand::HidePins,
    BlurPinsCommand::ShowMask,
    BlurPinsCommand::TogglePreview,
];

/// The keys of the gallery held down across passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    hide: bool,
    mask: bool,
}

/// The rows the Blur Gallery's filter dialog shows for its pins (in the dialog's body, above its Preview check box): the
/// selected pin's Blur (0..=500 px), or for Spin Blur Angle (0..=360°), a `SliderField`; "No pin selected" in muted text
/// without one; Delete Pin and Remove All Pins (Field, Iris and Spin Blur); then the hints of the kind in the caption
/// role, muted, wrapped.
///
/// The panel runs the gallery's keys while its dialog is open ([`BlurPinsCommand`]): Delete and Backspace remove the
/// selected pin, the arrows move it (Shift: ten pixels), Page Up and Page Down select the previous or next pin, and H, M
/// and P report what the host shows ([`BlurPinsPanelOutput`]). They reach it whatever has the keys in the dialog, short
/// of a text field, which keeps its typing; a click on a pin on the canvas ends that typing.
#[must_use = "show the panel with `show`"]
#[derive(craft_ui::contract::Pattern)]
pub struct BlurPinsPanel<'a> {
    pins: &'a mut BlurPins,
    canvas: Option<egui::Id>,
}

impl<'a> BlurPinsPanel<'a> {
    /// The panel over `pins`, which it edits in place.
    pub fn new(pins: &'a mut BlurPins) -> Self {
        Self { pins, canvas: None }
    }

    /// Inside a modal body, declares the canvas gesture each pass, so the pins on the canvas keep their presses while
    /// the Blur Gallery dialog is modal. The pins take presses and drags at any time, so the pass-through is
    /// [`CanvasGesture::PRIMARY`] whenever the panel is shown.
    pub fn canvas(mut self, canvas: egui::Id) -> Self {
        self.canvas = Some(canvas);
        self
    }

    /// Draws the rows, runs the gallery's keys and returns the response, any edit and what the keys ask of the host.
    pub fn show(self, ui: &mut Ui) -> BlurPinsPanelOutput {
        // pc: crates/ui-egui/src/dialogs/blur_pins.rs:398 `body` (the slider, the hints).
        let Self { pins, canvas } = self;
        let words = Env::of(ui).words::<BlurPinsWords>();
        let kind = pins.kind;
        let name: Arc<str> = Arc::from(words.pins.as_str());
        let mut edit = EditEvents::new();
        let mut held = Held::default();
        let mut toggle_preview = false;
        let group = Stack::new().label(words.pins.clone()).show(ui, |ui, cx| {
            if let Some(canvas) = canvas {
                cx.pass_canvas_gesture(canvas, CanvasGesture::PRIMARY);
            }
            edit = EditEvents::new();
            toggle_preview = false;
            let set = |edit: &mut EditEvents<BlurPins>, before: BlurPins, after: &BlurPins| {
                edit.push(EditEvent::set(Mixed::Same(before), after.clone(), Arc::clone(&name), None));
            };

            let selected = pins.selected.is_some_and(|index| index < pins.pins.len());
            for command in KEYS {
                let enabled = match command {
                    BlurPinsCommand::DeletePin => pins.can_remove(),
                    BlurPinsCommand::RemoveAllPins => pins.can_remove_all(),
                    BlurPinsCommand::NudgeLeft | BlurPinsCommand::NudgeRight | BlurPinsCommand::NudgeUp | BlurPinsCommand::NudgeDown => selected,
                    BlurPinsCommand::PreviousPin | BlurPinsCommand::NextPin => pins.pins.len() > 1,
                    BlurPinsCommand::AddPin | BlurPinsCommand::HidePins | BlurPinsCommand::ShowMask | BlurPinsCommand::TogglePreview => true,
                };
                cx.publish(command, CommandState::new().enabled(enabled));
            }
            held = *cx.keep::<Held>();
            while let Some((command, fired)) = cx.take_command::<BlurPinsCommand>() {
                let down = fired.phase != FirePhase::Release;
                match command {
                    BlurPinsCommand::HidePins => held.hide = down,
                    BlurPinsCommand::ShowMask => held.mask = down,
                    BlurPinsCommand::TogglePreview => toggle_preview |= fired.phase == FirePhase::Press,
                    _ if down => {
                        let before = pins.clone();
                        if command.apply_with(pins, fired.mods.shift) {
                            set(&mut edit, before, pins);
                        }
                    }
                    _ => {}
                }
            }
            *cx.keep::<Held>() = held;

            match pins.selected.and_then(|index| pins.pins.get(index).map(|pin| (index, pin.amount))) {
                Some((index, amount)) => {
                    let (label, unit) = if kind == BlurKind::Spin { (&words.blur_angle, UnitKind::Degrees) } else { (&words.blur, UnitKind::Pixels) };
                    let row = SliderField::new(label.clone(), Bind::given(amount), 0.0..=kind.max()).step(1.0).unit_kind(unit).show(ui);
                    for event in row.edit.events {
                        if let Some(&value) = event.value() {
                            pins.pins[index].amount = value.clamp(0.0, kind.max());
                        }
                        edit.push(event.map(|_| pins.clone()));
                    }
                }
                None => {
                    Text::new(words.no_pin.clone()).role(TypeRole::Label).shade(Shade::Muted).show(ui);
                }
            }
            if kind != BlurKind::TiltShift {
                let (mut delete, mut clear) = (false, false);
                Row::new().show(ui, |ui, _| {
                    delete = clicked(&Button::new(words.delete_pin.clone()).enabled(pins.can_remove()).show(ui));
                    clear = clicked(&Button::new(words.remove_all.clone()).enabled(pins.can_remove_all()).show(ui));
                });
                for (pressed, command) in [(delete, BlurPinsCommand::DeletePin), (clear, BlurPinsCommand::RemoveAllPins)] {
                    let before = pins.clone();
                    if pressed && command.apply(pins) {
                        set(&mut edit, before, pins);
                    }
                }
            }
            let hint = |ui: &mut Ui, text: &Label| {
                Text::new(text.clone()).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
            };
            hint(ui, if kind == BlurKind::TiltShift { &words.hint_tilt } else { &words.hint_pins });
            match kind {
                BlurKind::Iris => hint(ui, &words.hint_iris),
                BlurKind::Spin => hint(ui, &words.hint_spin),
                _ => {}
            }
            hint(ui, &words.hint_keys);
        });
        BlurPinsPanelOutput { response: group.response().clone(), edit, hide_pins: held.hide, show_mask: held.mask, toggle_preview }
    }
}
