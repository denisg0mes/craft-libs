//! The Blur Gallery's pins: the model's handles and drags, the overlay's pointer and keys, and the panel.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use craft_behavior::kurbo::Point;
use craft_behavior::{CanvasView, Cursor, CursorIcon};
use craft_imaging::ui::blur_pins::{
    AXIS_HANDLES, BlurGrab, BlurKind, BlurPin, BlurPins, BlurPinsCommand, BlurPinsOverlay, BlurPinsPanel, DEFAULT_AMOUNT, IrisShape, MAX_PINS,
    PinReach, drag, feather_handles, grab, iris_point, round_handle,
};
use craft_ui::canvas::Canvas;
use craft_ui::contract::{Bind, Show as _, ShowContainer as _};
use craft_ui::dialog::Dialog;
use craft_ui::runtime::commands::{self, CommandRef};
use craft_ui::runtime::frame::take_output;
use craft_ui::sections::{DialogRole, FooterButton};
use craft_ui::testing::focus::key_release;
use craft_ui::testing::input::key_press;
use craft_ui::testing::{Fixture, pointer, trial};
use craft_ui::text::TextField;
use egui::{Align2, Key, Modifiers, Pos2, Rect, Vec2, pos2, vec2};

const BOUNDS: [f64; 4] = [0.0, 0.0, 1000.0, 800.0];

fn reach() -> PinReach {
    PinReach::new(9.0, 24.0, 5.0, 5.0)
}

/// One screen point per document pixel.
fn view() -> CanvasView {
    CanvasView::new(Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0)), Point::new(500.0, 400.0), 1.0)
}

fn start(kind: BlurKind) -> BlurPins {
    BlurPins::new(kind, BOUNDS, BlurPin::new(0.0, 0.0, DEFAULT_AMOUNT))
}

fn screen(point: Point) -> Pos2 {
    view().to_screen(point)
}

fn dragged(pins: &mut BlurPins, grab: BlurGrab, to: Point) {
    let start = pins.clone();
    let from = pins.to_document(&start.pins[0]);
    drag(pins, grab, &start, from, to);
}

// Iris handles: an axis handle sets its radius, the square the roundness, a feather dot the feather; `clean` puts each
// back in range.
#[trial]
fn blur_pins_iris_handles_resize_turn_round_and_feather() {
    let mut pins = start(BlurKind::Iris);
    let pin = pins.pins[0];
    let Some(shape) = pin.iris else { panic!("an Iris pin has a shape") };
    assert_eq!(shape, IrisShape::iris());
    let centre = pins.to_document(&pin);

    // The press grabs each handle of the selected pin.
    let at = |u: f64, v: f64| screen(iris_point(&pins, &pin, shape, u, v));
    assert_eq!(grab(&pins, &view(), at(AXIS_HANDLES[0].0, AXIS_HANDLES[0].1), &reach()), BlurGrab::axis(0, 0));
    assert_eq!(grab(&pins, &view(), at(round_handle(shape).0, round_handle(shape).1), &reach()), BlurGrab::round(0));
    let dot = feather_handles(shape)[2];
    assert_eq!(grab(&pins, &view(), at(dot.0, dot.1), &reach()), BlurGrab::feather(0, 2));

    // Dragging +u out to 0.5 of the short side (400 px) turns nothing and sets radius_x.
    dragged(&mut pins, BlurGrab::axis(0, 0), Point::new(centre.x + 400.0, centre.y));
    let Some(resized) = pins.pins[0].iris else { panic!("shape") };
    assert!((resized.radius_x - 0.5).abs() < 1e-9 && resized.angle.abs() < 1e-9);
    // Dragging +v straight right turns the shape by a quarter turn (its +v axis points right).
    dragged(&mut pins, BlurGrab::axis(0, 1), Point::new(centre.x + 200.0, centre.y));
    let Some(turned) = pins.pins[0].iris else { panic!("shape") };
    assert!((turned.radius_y - 0.25).abs() < 1e-9 && (turned.angle + 90.0).abs() < 1e-9);

    // The square far out is a rectangle (roundness 100), at the centre an ellipse.
    let mut pins = start(BlurKind::Iris);
    dragged(&mut pins, BlurGrab::round(0), Point::new(centre.x + 5000.0, centre.y - 5000.0));
    assert!((pins.pins[0].iris.map_or(0.0, |s| s.roundness) - 100.0).abs() < 1e-9);
    dragged(&mut pins, BlurGrab::round(0), centre);
    assert!(pins.pins[0].iris.map_or(1.0, |s| s.roundness).abs() < 1e-9);

    // A feather dot at the shape's edge sets 1, clamped to 0.99; at the centre 0.
    dragged(&mut pins, BlurGrab::feather(0, 0), Point::new(centre.x + 5000.0, centre.y));
    assert_eq!(pins.pins[0].iris.map(|s| s.feather), Some(0.99));
    dragged(&mut pins, BlurGrab::feather(0, 0), centre);
    assert_eq!(pins.pins[0].iris.map(|s| s.feather), Some(0.0));

    let wild = IrisShape::new(9.0, f64::NAN, 270.0, -4.0, 3.0).clean();
    assert_eq!(wild, IrisShape::new(1.0, 0.25, -90.0, 0.0, 0.99));
}

// A whole turn of the ring sweeps the full range (Spin: 360°), clamped at the ends.

// A new pin copies the selected pin's amount and shape.

// The hit order of the pure `grab`, as the overlay has it: another pin's dot beside the selected pin's ring or outline
// is that pin's; the outline itself scales the shape, the inside moves the pin, and only a press outside the outline adds.
#[trial]
fn blur_pins_grab_prefers_a_pin_over_the_ring_and_tells_the_outline_from_the_inside() {
    let mut pins = start(BlurKind::Iris);
    let pin = pins.pins[0];
    let Some(shape) = pin.iris else { panic!("an Iris pin has a shape") };
    let centre = pins.to_document(&pin);
    let reach = reach();

    // On the outline at 30°, away from every handle; inside, between the ring and the outline; outside, past it.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let on_outline = iris_point(&pins, &pin, shape, cos, sin);
    assert_eq!(grab(&pins, &view(), screen(on_outline), &reach), BlurGrab::outline(0));
    let inside = Point::new(centre.x + 0.6 * shape.radius_x * pins.short_side(), centre.y);
    assert_eq!(grab(&pins, &view(), screen(inside), &reach), BlurGrab::inside(0));
    let outside = iris_point(&pins, &pin, shape, 1.3 * cos, 1.3 * sin);
    assert_eq!(grab(&pins, &view(), screen(outside), &reach), BlurGrab::New);

    // A second, unselected pin on the selected pin's ring, and one on its outline: each press takes that pin.
    let on_ring = Point::new(centre.x + f64::from(reach.ring), centre.y);
    let (x, y) = pins.from_document(on_ring);
    let (ox, oy) = pins.from_document(on_outline);
    pins.pins.push(BlurPin::new(x, y, DEFAULT_AMOUNT));
    pins.pins.push(BlurPin::new(ox, oy, DEFAULT_AMOUNT));
    pins.clean();
    assert_eq!(pins.selected, Some(0));
    assert_eq!(grab(&pins, &view(), screen(on_ring), &reach), BlurGrab::pin(1), "the dot beats the ring");
    assert_eq!(grab(&pins, &view(), screen(on_outline), &reach), BlurGrab::pin(2), "the dot beats the outline");

    // A drag of the outline scales the shape about its centre; one inside moves the pin with its shape.
    let mut pins = start(BlurKind::Iris);
    let from = on_outline;
    let to = Point::new(centre.x + (from.x - centre.x) * 1.5, centre.y + (from.y - centre.y) * 1.5);
    let before = pins.clone();
    drag(&mut pins, BlurGrab::outline(0), &before, from, to);
    let Some(scaled) = pins.pins[0].iris else { panic!("shape") };
    assert!((scaled.radius_x - shape.radius_x * 1.5).abs() < 1e-9 && (scaled.radius_y - shape.radius_y * 1.5).abs() < 1e-9, "{scaled:?}");
    assert_eq!((pins.pins[0].x, pins.pins[0].y), (pin.x, pin.y), "the outline leaves the pin where it is");
    let before = pins.clone();
    drag(&mut pins, BlurGrab::inside(0), &before, inside, Point::new(inside.x + 100.0, inside.y - 80.0));
    assert!((pins.pins[0].x - (pin.x + 0.1)).abs() < 1e-9 && (pins.pins[0].y - (pin.y - 0.1)).abs() < 1e-9);
    assert_eq!(pins.pins[0].iris, Some(scaled), "the inside moves the shape with the pin");
}

// Delete Pin keeps the last pin; Remove All Pins starts again from one default pin; a copy takes its pin's amount and
// shape; Page Up and Page Down wrap round; a nudge stays inside the bounds; Add Pin puts one at the middle.
#[trial]
fn blur_pins_commands_delete_reset_copy_step_and_nudge() {
    let mut pins = start(BlurKind::Iris);
    assert!(!pins.can_remove() && !BlurPinsCommand::DeletePin.apply(&mut pins), "the last pin stays");
    assert!(!pins.can_remove_all(), "one default pin is what Remove All Pins leaves");
    pins.pins[0].amount = 80.0;
    assert!(pins.duplicate(0));
    assert_eq!((pins.pins.len(), pins.selected), (2, Some(1)));
    assert_eq!(pins.pins[1], pins.pins[0], "the copy has its pin's place, amount and shape");
    assert!(BlurPinsCommand::AddPin.apply(&mut pins));
    assert_eq!((pins.pins[2].x, pins.pins[2].y, pins.selected), (0.5, 0.5, Some(2)), "Add Pin adds at the middle, selected");

    assert!(BlurPinsCommand::NextPin.apply(&mut pins));
    assert_eq!(pins.selected, Some(0), "Page Down wraps to the first pin");
    assert!(BlurPinsCommand::PreviousPin.apply(&mut pins));
    assert_eq!(pins.selected, Some(2), "Page Up wraps to the last");

    pins.pins[2].x = 0.0;
    assert!(BlurPinsCommand::NudgeRight.apply_with(&mut pins, true));
    assert!((pins.pins[2].x - 10.0 / 1000.0).abs() < 1e-12, "Shift nudges ten pixels");
    assert!(BlurPinsCommand::NudgeLeft.apply(&mut pins) && BlurPinsCommand::NudgeUp.apply(&mut pins));
    pins.pins[2].x = 0.0;
    assert!(!BlurPinsCommand::NudgeLeft.apply(&mut pins), "a pin at the edge stays inside the bounds");

    assert!(BlurPinsCommand::DeletePin.apply(&mut pins));
    assert_eq!((pins.pins.len(), pins.selected), (2, Some(1)), "the pin before the removed one is selected");
    assert!(pins.can_remove_all() && BlurPinsCommand::RemoveAllPins.apply(&mut pins));
    assert_eq!(pins, start(BlurKind::Iris), "Remove All Pins leaves one default pin");

    pins.pins = vec![BlurPin::new(0.5, 0.5, DEFAULT_AMOUNT); MAX_PINS];
    pins.clean();
    assert!(!pins.duplicate(0), "no copy past the most pins");
    let mut tilt = start(BlurKind::TiltShift);
    assert!(!tilt.duplicate(0) && !tilt.can_remove() && !tilt.can_remove_all(), "Tilt-Shift keeps its one band");
}

// The cursor over each grab: Alias, Move, ResizeVertical, Grab, Crosshair (Default for Tilt-Shift).

const CANVAS: [f64; 4] = [0.0, 0.0, 400.0, 300.0];

fn pins_of(kind: BlurKind, amounts: &[f64]) -> BlurPins {
    let mut pins = BlurPins::new(kind, CANVAS, BlurPin::new(0.5, 0.5, 15.0));
    pins.pins = amounts.iter().enumerate().map(|(i, &amount)| BlurPin::new(0.25 + 0.5 * i as f64 / amounts.len() as f64, 0.5, amount)).collect();
    pins.selected = Some(0);
    pins.clean();
    pins
}

struct Overlay {
    fixture: Fixture,
    pins: Rc<RefCell<BlurPins>>,
    view: Rc<Cell<Option<CanvasView>>>,
    /// The presses the overlay left to the host.
    ignored: Rc<RefCell<Vec<Pos2>>>,
}

fn overlay(pins: BlurPins) -> Overlay {
    let pins = Rc::new(RefCell::new(pins));
    let view = Rc::new(Cell::new(None));
    let ignored = Rc::new(RefCell::new(Vec::new()));
    let (shown_pins, shown_view, seen) = (Rc::clone(&pins), Rc::clone(&view), Rc::clone(&ignored));
    let mut fixture = Fixture::new(move |ui| {
        let room = ui.available_rect_before_wrap();
        let canvas_view = CanvasView::new(room, Point::new(200.0, 150.0), 1.0);
        shown_view.set(Some(canvas_view));
        let shown = Canvas::new("Document").view(canvas_view).show(ui, |ui, body| {
            let mut held = shown_pins.borrow_mut();
            BlurPinsOverlay::new("Blur pins", Bind::bound(&mut *held)).show_at(ui, body.rect)
        });
        if let Some(press) = shown.inner.and_then(|output| output.ignored_press) {
            seen.borrow_mut().push(press.pos);
        }
    });
    fixture.settle();
    Overlay { fixture, pins, view, ignored }
}

impl Overlay {
    fn at(&self, x: f64, y: f64) -> Pos2 {
        self.view.get().expect("shown").to_screen(Point::new(x, y))
    }

    fn press(&mut self, at: Pos2) {
        self.fixture.frame(vec![pointer::moved(at)]);
        self.fixture.frame(vec![pointer::press(at)]);
    }

    fn move_to(&mut self, at: Pos2) {
        self.fixture.frame(vec![pointer::moved(at)]);
    }

    fn release(&mut self, at: Pos2) {
        self.fixture.frame(vec![pointer::release(at)]);
        self.fixture.frame(Vec::new());
    }

    /// A press at `at`, a move by `by` in four steps and the release, with the modifiers the fixture holds.
    fn drag(&mut self, at: Pos2, by: Vec2) {
        self.fixture.drag_at(at, by).idle(2);
    }

    /// The radius of the selected pin's ring around `centre`, found where the pointer shows the ring's cursor.
    fn ring_radius(&mut self, centre: Pos2) -> f32 {
        for step in 1..=200u16 {
            let distance = f32::from(step) / 2.0;
            self.move_to(centre + Vec2::new(distance, 0.0));
            if craft_ui::runtime::cursor::current(self.fixture.ctx()) == Some(Cursor::System(CursorIcon::Alias)) {
                return distance;
            }
        }
        panic!("the pointer meets the ring");
    }
}

/// An Iris pin in the middle of the canvas, selected: its outline reaches 105 px right of its centre and 75 px below.
fn iris_on_canvas() -> BlurPins {
    BlurPins::new(BlurKind::Iris, CANVAS, BlurPin::new(0.5, 0.5, 15.0))
}

// The overlay's own hit order: a drag inside the selected Iris pin's ellipse moves the pin and its ellipse and adds no pin;
// a drag of the outline line scales the ellipse; a click outside the ellipse adds a pin there.
#[trial]
fn blur_pins_inside_the_ellipse_moves_the_pin_and_its_outline_resizes_it() {
    let mut o = overlay(iris_on_canvas());
    let inside = o.at(260.0, 150.0);
    o.drag(inside, vec2(30.0, 20.0));
    {
        let pins = o.pins.borrow();
        assert_eq!(pins.pins.len(), 1, "a drag inside the ellipse adds no pin");
        assert!((pins.pins[0].x - (0.5 + 30.0 / 400.0)).abs() < 1e-6 && (pins.pins[0].y - (0.5 + 20.0 / 300.0)).abs() < 1e-6, "{:?}", pins.pins[0]);
        assert_eq!(pins.pins[0].iris, Some(IrisShape::iris()), "the ellipse moves with its pin");
    }
    // The outline at 30° from the moved centre (230, 170), away from its handles, dragged out by half its distance.
    let (sin, cos) = 30f32.to_radians().sin_cos();
    let on_outline = Vec2::new(cos * 105.0, sin * 75.0);
    o.drag(o.at(230.0, 170.0) + on_outline, on_outline * 0.5);
    {
        let pins = o.pins.borrow();
        assert_eq!(pins.pins.len(), 1, "a drag of the outline adds no pin");
        let Some(shape) = pins.pins[0].iris else { panic!("shape") };
        assert!((shape.radius_x - 0.35 * 1.5).abs() < 0.01 && (shape.radius_y - 0.25 * 1.5).abs() < 0.01, "{shape:?}");
        assert!((pins.pins[0].x - (0.5 + 30.0 / 400.0)).abs() < 1e-6, "the outline leaves the pin in place");
    }
    // Clicks: inside the ellipse adds nothing, outside it adds a pin where it lands.
    let inside = o.at(260.0, 170.0);
    o.press(inside);
    o.release(inside);
    assert_eq!(o.pins.borrow().pins.len(), 1, "a click inside the ellipse adds no pin");
    let outside = o.at(10.0, 10.0);
    o.press(outside);
    o.release(outside);
    let pins = o.pins.borrow();
    assert_eq!((pins.pins.len(), pins.selected), (2, Some(1)), "a click outside the ellipse adds a pin, selected");
    assert!(pins.pins[1].x < 0.05 && pins.pins[1].y < 0.05, "{:?}", pins.pins[1]);
}

// An unselected pin's dot on the selected pin's ring is that pin's: a press there selects it and turns no amount.
#[trial]
fn blur_pins_an_unselected_pin_on_the_ring_takes_the_press() {
    let mut o = overlay(pins_of(BlurKind::Field, &[15.0, 15.0]));
    let centre = o.at(100.0, 150.0);
    let radius = o.ring_radius(centre);
    let on_ring = centre + Vec2::new(0.0, radius);
    {
        let mut pins = o.pins.borrow_mut();
        let (x, y) = pins.from_document(Point::new(100.0, 150.0 + f64::from(radius)));
        pins.pins[1] = BlurPin::new(x, y, 15.0);
    }
    o.fixture.settle();
    o.press(on_ring);
    o.release(on_ring);
    let pins = o.pins.borrow();
    assert_eq!(pins.selected, Some(1), "the press on the other pin's dot selects it");
    assert_eq!((pins.pins[0].amount, pins.pins[1].amount), (15.0, 15.0), "the ring turned nothing");
    assert_eq!(pins.pins.len(), 2);
}

// Cmd+Alt (Ctrl+Alt) dragged from a pin carries away a copy and leaves the pin; a click with them adds nothing.
#[trial]
fn blur_pins_cmd_alt_drag_copies_a_pin() {
    let mut o = overlay(iris_on_canvas());
    o.pins.borrow_mut().pins[0].amount = 42.0;
    o.fixture.settle();
    let centre = o.at(200.0, 150.0);
    o.fixture.hold(Modifiers::COMMAND | Modifiers::ALT);
    o.press(centre);
    o.release(centre);
    assert_eq!(o.pins.borrow().pins.len(), 1, "a click copies nothing");
    o.drag(centre, vec2(-120.0, 0.0));
    o.fixture.hold(Modifiers::NONE);
    let pins = o.pins.borrow();
    assert_eq!((pins.pins.len(), pins.selected), (2, Some(1)), "the drag carried away a copy, selected");
    assert_eq!((pins.pins[0].x, pins.pins[0].y), (0.5, 0.5), "the pin stays");
    assert!((pins.pins[1].x - (0.5 - 120.0 / 400.0)).abs() < 1e-6, "{:?}", pins.pins[1]);
    assert_eq!((pins.pins[1].amount, pins.pins[1].iris), (42.0, pins.pins[0].iris), "the copy keeps the amount and shape");
    assert!(o.ignored.borrow().is_empty(), "the copy is the pins' own, not the host's");
}

/// An app's own command on a key the gallery's dialog takes while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, craft_ui::contract::CommandSet)]
#[command(prefix = "blurPinsTrial")]
#[non_exhaustive]
enum AppKey {
    #[command(label = "Hand Tool", default = "H")]
    Hand,
}

// With no gallery dialog declaring them, the gallery's keys stay the app's: H runs the app's command on it, not Hide Pins.
#[trial]
fn blur_pins_keys_stay_the_apps_without_the_dialog() {
    let mut o = overlay(pins_of(BlurKind::Field, &[15.0, 15.0]));
    let _ = take_output(o.fixture.ctx());
    o.fixture.key(Key::H, Modifiers::NONE).idle(2);
    let fired = take_output(o.fixture.ctx()).fired;
    assert!(fired.iter().any(|fired| fired.command == CommandRef::from(AppKey::Hand)), "H is the app's: {fired:?}");
    assert!(!fired.iter().any(|fired| fired.command == CommandRef::from(BlurPinsCommand::HidePins)), "no Hide Pins without the dialog");
    for command in [BlurPinsCommand::HidePins, BlurPinsCommand::DeletePin, BlurPinsCommand::NudgeLeft] {
        assert!(!commands::resolve(o.fixture.ctx(), command).enabled, "{command:?} is refused where nothing declares it");
    }
    let g = gallery(pins_of(BlurKind::Field, &[15.0, 15.0]));
    for command in [BlurPinsCommand::HidePins, BlurPinsCommand::DeletePin, BlurPinsCommand::NudgeLeft] {
        assert!(commands::resolve(g.fixture.ctx(), command).enabled, "{command:?} is the dialog's while it is open");
    }
}

/// The Blur Gallery as an app shows it: the document canvas with the pins, and over it a modal dialog that keeps the
/// canvas's presses, with a text field before the pins' panel, which therefore holds the keys when the dialog opens.
struct Gallery {
    fixture: Fixture,
    pins: Rc<RefCell<BlurPins>>,
    view: Rc<Cell<Option<CanvasView>>>,
    name: Rc<RefCell<String>>,
    /// What the panel reported in the last pass: H held, M held, and the passes P toggled the preview in.
    keys: Rc<Cell<(bool, bool, u32)>>,
}

fn gallery(pins: BlurPins) -> Gallery {
    let pins = Rc::new(RefCell::new(pins));
    let view = Rc::new(Cell::new(None));
    let name = Rc::new(RefCell::new(String::new()));
    let keys = Rc::new(Cell::new((false, false, 0)));
    let canvas_id = Rc::new(Cell::new(None));
    let (shown_pins, shown_view, typed, seen) = (Rc::clone(&pins), Rc::clone(&view), Rc::clone(&name), Rc::clone(&keys));
    let mut fixture = Fixture::new(move |ui| {
        let room = ui.available_rect_before_wrap();
        let at = Rect::from_min_size(room.min, vec2(400.0, 300.0));
        let canvas_view = CanvasView::new(at, Point::new(200.0, 150.0), 1.0);
        shown_view.set(Some(canvas_view));
        let shown = Canvas::new("Document").view(canvas_view).show_at(ui, at, |ui, body| {
            let mut held = shown_pins.borrow_mut();
            BlurPinsOverlay::new("Blur pins", Bind::bound(&mut *held)).show_at(ui, body.rect);
        });
        canvas_id.set(Some(shown.output.response.id));
        let corner = pos2(room.right() - 10.0, room.top() + 10.0);
        let buttons = [FooterButton::new("OK", DialogRole::Accept), FooterButton::new("Cancel", DialogRole::Cancel)];
        Dialog::new("Iris Blur").first_place(corner, Align2::RIGHT_TOP).buttons(buttons).show(ui, |ui, _| {
            TextField::new("Name", Bind::bound(&mut *typed.borrow_mut())).show(ui);
            let mut held = shown_pins.borrow_mut();
            let mut panel = BlurPinsPanel::new(&mut held);
            if let Some(canvas) = canvas_id.get() {
                panel = panel.canvas(canvas);
            }
            let out = panel.show(ui);
            let (_, _, toggles) = seen.get();
            seen.set((out.hide_pins, out.show_mask, toggles + u32::from(out.toggle_preview)));
        });
    });
    fixture.room(vec2(1200.0, 800.0));
    fixture.settle();
    Gallery { fixture, pins, view, name, keys }
}

impl Gallery {
    fn at(&self, x: f64, y: f64) -> Pos2 {
        self.view.get().expect("shown").to_screen(Point::new(x, y))
    }

    fn click(&mut self, at: Pos2) {
        self.fixture.click_at(at).idle(2);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.fixture.key(key, modifiers).idle(2);
    }

    fn count(&self) -> usize {
        self.pins.borrow().pins.len()
    }

    /// Where pin `index` is on screen.
    fn pin(&self, index: usize) -> Pos2 {
        let pins = self.pins.borrow();
        let at = pins.to_document(&pins.pins[index]);
        self.at(at.x, at.y)
    }
}

// Under the Blur Gallery's modal dialog, a text field of the dialog holds the keys while it is typed in; a click on a pin
// on the canvas ends that typing, and then Delete and Backspace remove the selected pin, not the field's text.
#[trial]
fn blur_pins_delete_and_backspace_remove_the_pin_under_a_modal_dialog() {
    let mut g = gallery(pins_of(BlurKind::Field, &[15.0, 15.0, 15.0]));
    g.fixture.type_text("abc").idle(2);
    assert_eq!(*g.name.borrow(), "abc", "the dialog opens with the keys in its first field");
    g.key(Key::Backspace, Modifiers::NONE);
    assert_eq!((g.name.borrow().as_str(), g.count()), ("ab", 3), "Backspace in the field edits its text");

    let second = g.pin(1);
    g.click(second);
    assert_eq!(g.pins.borrow().selected, Some(1), "the click selects the pin under the dialog");
    g.key(Key::Delete, Modifiers::NONE);
    assert_eq!(g.count(), 2, "Delete removes the selected pin");
    assert_eq!(*g.name.borrow(), "ab", "the field's text stays");

    let first = g.pin(0);
    g.click(first);
    g.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(g.count(), 1, "Backspace removes the selected pin");
    g.key(Key::Delete, Modifiers::NONE);
    assert_eq!(g.count(), 1, "the last pin stays");
    assert_eq!(*g.name.borrow(), "ab");
}

// Under the dialog, with no field typed in, the arrows move the selected pin (Shift ten pixels), Page Down picks the next
// pin, H and M report while held, and P toggles the preview.
#[trial]
fn blur_pins_keys_move_and_pick_pins_and_report_the_views_under_a_modal_dialog() {
    let mut g = gallery(pins_of(BlurKind::Field, &[15.0, 15.0]));
    let first = g.at(100.0, 150.0);
    g.click(first);
    g.key(Key::ArrowRight, Modifiers::NONE);
    g.key(Key::ArrowDown, Modifiers::SHIFT);
    {
        let pins = g.pins.borrow();
        let at = pins.to_document(&pins.pins[0]);
        assert!((at.x - 101.0).abs() < 1e-6 && (at.y - 160.0).abs() < 1e-6, "{at:?}");
    }
    g.key(Key::PageDown, Modifiers::NONE);
    assert_eq!(g.pins.borrow().selected, Some(1), "Page Down picks the next pin");

    g.fixture.frame(vec![key_press(Key::H, Modifiers::NONE)]).idle(2);
    assert!(g.keys.get().0, "H held hides the pins");
    g.fixture.frame(vec![key_release(Key::H, Modifiers::NONE)]).idle(2);
    assert!(!g.keys.get().0, "the release shows them again");
    g.fixture.frame(vec![key_press(Key::M, Modifiers::NONE)]).idle(2);
    assert!(g.keys.get().1, "M held shows the mask");
    g.fixture.frame(vec![key_release(Key::M, Modifiers::NONE)]).idle(2);
    assert!(!g.keys.get().1);
    g.key(Key::P, Modifiers::NONE);
    assert_eq!(g.keys.get().2, 1, "P toggles the preview once");
    assert_eq!(*g.name.borrow(), "", "no key typed into the field");
}

// Delete Pin is off with one pin left; Remove All Pins starts again from one default pin.
#[trial]
fn blur_pins_panel_buttons_delete_a_pin_and_remove_all() {
    let mut g = gallery(pins_of(BlurKind::Iris, &[15.0, 30.0, 45.0]));
    let delete = g.fixture.by_label("Delete Pin").expect("the panel has Delete Pin");
    g.fixture.click(&delete).idle(2);
    assert_eq!(g.count(), 2, "Delete Pin removes the selected pin");
    // The button holds the keys now; a click on a pin gives them to the pins, so an arrow moves the pin, not the focus.
    let first = g.pin(0);
    let was = {
        let pins = g.pins.borrow();
        pins.to_document(&pins.pins[0]).x
    };
    g.click(first);
    g.key(Key::ArrowRight, Modifiers::NONE);
    {
        let pins = g.pins.borrow();
        assert_eq!(pins.selected, Some(0));
        assert!((pins.to_document(&pins.pins[0]).x - (was + 1.0)).abs() < 1e-6, "the arrow nudges the pin clicked after the button");
    }
    let remove = g.fixture.by_label("Remove All Pins").expect("the panel has Remove All Pins");
    g.fixture.click(&remove).idle(2);
    let pins = g.pins.borrow().clone();
    assert_eq!((pins.pins.len(), pins.selected, pins.pins[0].x, pins.pins[0].amount), (1, Some(0), 0.5, DEFAULT_AMOUNT));
    drop(pins);
    let delete = g.fixture.by_label("Delete Pin").expect("Delete Pin stays");
    g.fixture.click(&delete).idle(2);
    assert_eq!(g.count(), 1, "the last pin stays");
}

// Page picks a pin as a keyboard part, arrows move it, and the part is named "Pin 2, Blur 15 px".

// A Spin Blur pin's part is named with its angle and the degree unit.

// Add Pin puts a pin at the middle of the bounds, selected: the keyboard path to creating a pin.

// The panel shows Blur (Spin: Blur Angle) for the selected pin, "No pin selected" without one, and the kind's hints.

// A drag on the selected pin's ring turns the amount frame by frame: a quarter turn clockwise on screen adds a quarter
// of the range, and the turns add up past a half turn.
#[trial]
fn blur_pins_ring_drag_turns_the_amount_over_several_frames() {
    let mut o = overlay(pins_of(BlurKind::Field, &[15.0]));
    let centre = o.at(100.0, 150.0);
    assert!((o.pins.borrow().pins[0].x - 0.25).abs() < 1e-9);
    // The ring is where the pointer shows the ring's cursor.
    let mut radius = None;
    for step in 1..=200u16 {
        let distance = f32::from(step) / 2.0;
        o.move_to(centre + egui::Vec2::new(distance, 0.0));
        if craft_ui::runtime::cursor::current(o.fixture.ctx()) == Some(Cursor::System(CursorIcon::Alias)) {
            radius = Some(distance);
            break;
        }
    }
    let radius = radius.expect("the pointer meets the ring");
    let on_ring = |quarter: u8| centre + egui::Vec2::angled(std::f32::consts::FRAC_PI_2 * f32::from(quarter)) * radius;
    o.press(on_ring(0));
    for quarter in 1..=3 {
        o.move_to(on_ring(quarter));
    }
    o.release(on_ring(3));
    // Three quarter turns: 15 + 0.75 * 500.
    let amount = o.pins.borrow().pins[0].amount;
    assert!((amount - 390.0).abs() < 1.0, "{amount}");
}

// A press with Cmd (Ctrl) held is the host's: no pin is added and the overlay reports the press.
#[trial]
fn blur_pins_leave_a_cmd_press_to_the_host() {
    let mut o = overlay(pins_of(BlurKind::Field, &[15.0]));
    let empty = o.at(300.0, 250.0);
    o.fixture.hold(Modifiers::COMMAND);
    o.press(empty);
    o.release(empty);
    o.fixture.hold(Modifiers::NONE);
    assert_eq!(o.pins.borrow().pins.len(), 1, "no pin added");
    assert_eq!(*o.ignored.borrow(), [empty], "the press is reported for the host");
    o.press(empty);
    o.release(empty);
    assert_eq!(o.pins.borrow().pins.len(), 2, "a plain press adds a pin");
}
