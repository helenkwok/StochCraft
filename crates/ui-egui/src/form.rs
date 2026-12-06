//! Forms generated from the engine's command schemas.
//!
//! A command's parameters come with a JSON schema (schemars, draft 2020-12). This module draws an
//! editor for one parameter from its schema and current value: numbers and integers as text
//! fields that commit on Enter or when they lose focus, booleans as checkboxes, string enums and
//! tagged unions (`oneOf` with a constant `type`, such as distributions) as choices, arrays of
//! objects as small tables. An edit returns the parameter's new value, which the caller sends as
//! one command, so one edit is one undo step. Text that does not parse stays in its field,
//! marked, until it is fixed or Esc restores the value.
//!
//! Because the forms follow the schemas, a parameter the engine gains appears here without
//! interface code of its own.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Map, Value, json};

use craft_ui::localized::{LocaleNumbers, NumberField, Unit};

use crate::i18n::{t, td, tf};
use crate::props::Against;
use crate::theme;

/// A command's parameter schema, with `$ref`s resolved against its `$defs`.
#[derive(Clone, Copy)]
pub struct Schema<'a> {
    root: &'a Value,
}

impl<'a> Schema<'a> {
    pub fn new(root: &'a Value) -> Self {
        Self { root }
    }

    /// The schema of property `name` of the root object.
    pub fn property(&self, name: &str) -> Option<&'a Value> {
        self.root["properties"].get(name)
    }

    /// The root's description, if any.
    pub fn description(&self, node: &'a Value) -> Option<&'a str> {
        node["description"].as_str()
    }

    fn resolve(&self, node: &'a Value) -> &'a Value {
        match node["$ref"]
            .as_str()
            .and_then(|r| r.strip_prefix("#/$defs/"))
        {
            Some(name) => &self.root["$defs"][name],
            None => node,
        }
    }

    /// The schema without its "or null" (`anyOf [x, null]`, `type: [t, "null"]`).
    fn non_null(&self, node: &'a Value) -> Node<'a> {
        let node = self.resolve(node);
        if let Some(any) = node["anyOf"].as_array()
            && let Some(inner) = any.iter().find(|s| s["type"] != "null")
        {
            return self.non_null(inner);
        }
        if let Some(types) = node["type"].as_array()
            && let Some(t) = types
                .iter()
                .find_map(|t| t.as_str().filter(|t| *t != "null"))
        {
            return Node::Typed(node, t);
        }
        if let Some(variants) = node["oneOf"].as_array() {
            // String constants and enums, however schemars grouped them: one choice.
            if variants
                .iter()
                .all(|v| v["type"] == "string" && (v["const"].is_string() || v["enum"].is_array()))
            {
                let options = variants
                    .iter()
                    .flat_map(|v| {
                        v["const"].as_str().into_iter().chain(
                            v["enum"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str),
                        )
                    })
                    .collect();
                return Node::Enum(options);
            }
            // `{"number": 3}` or `{"random": …}`: each variant one required key, no `type` tag.
            let keyed = variants.iter().all(|v| {
                v["properties"]["type"]["const"].is_null()
                    && v["required"].as_array().is_some_and(|r| r.len() == 1)
            });
            return if keyed {
                Node::Keyed(node)
            } else {
                Node::Tagged(node)
            };
        }
        if let Some(e) = node["enum"].as_array() {
            return Node::Enum(e.iter().filter_map(Value::as_str).collect());
        }
        match node["type"].as_str() {
            Some(t) => Node::Typed(node, t),
            None => Node::Other,
        }
    }
}

enum Node<'a> {
    /// A JSON type: "number", "integer", "boolean", "string", "array", "object".
    Typed(&'a Value, &'a str),
    /// A tagged union: `oneOf` objects, each with a constant `type`.
    Tagged(&'a Value),
    /// A union of single-key objects (`{"number": 3}`, `{"expression": "…"}`).
    Keyed(&'a Value),
    /// A choice of strings.
    Enum(Vec<&'a str>),
    Other,
}

/// The time unit, the region's numbers, the model's calendars and the edits in progress, shared
/// by the fields of one form.
pub struct Cx<'a> {
    /// The model's time unit, for the fields that hold times.
    pub time_unit: &'a str,
    /// How numbers are written and read (the user's region).
    pub numbers: &'a LocaleNumbers,
    /// Text being typed, by field key, until it commits.
    pub drafts: &'a mut HashMap<String, String>,
    /// The model's calendars, id and name, for the fields that name one.
    pub calendars: &'a [(String, String)],
}

/// The model's calendars, id and name, for [`Cx::calendars`].
pub fn calendars(model: &Value) -> Vec<(String, String)> {
    model["calendars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let id = c["id"].as_str()?.to_owned();
            let name = c["name"].as_str().unwrap_or("").to_owned();
            Some((id, name))
        })
        .collect()
}

/// How a field reads: "std_dev" → "Standard deviation".
pub fn label(name: &str) -> String {
    let known = match name {
        "mean" => t("Mean"),
        "std_dev" => t("Standard deviation"),
        "min" => t("Minimum"),
        "max" => t("Maximum"),
        "mode" => t("Most likely"),
        "value" => t("Value"),
        "share" => t("Share"),
        "shape" => t("Shape"),
        "scale" => t("Scale"),
        "k" => t("Stages (k)"),
        "probability" => t("Probability"),
        "trials" => t("Trials"),
        "points" => t("Points"),
        "discrete" => t("Discrete values"),
        "capacity" => t("Capacity"),
        "limit" => t("Arrival limit"),
        "queue_capacity" => t("Waiting room"),
        "starting" => t("Inside at the start"),
        "size" => t("Batch size"),
        "priority" => t("Priority"),
        "quantity" => t("Units"),
        "interarrival" => t("Time between arrivals"),
        "service" => t("Service time"),
        "duration" => t("Duration"),
        "warmup" => t("Warm-up"),
        "replications" => t("Runs"),
        "seed" => t("Seed"),
        "time_unit" => t("Time unit"),
        "length_unit" => t("Length unit"),
        "sampling" => t("Sampling"),
        "length" => t("Length"),
        "speed" => t("Speed"),
        "accumulating" => t("Accumulating"),
        "item_length" => t("Item length"),
        "gap" => t("Gap"),
        "type" => t("Type"),
        "timed" => t("Arrivals by calendar"),
        "idle_outside" => t("No arrivals outside calendars"),
        "transfer" => t("Transfer time"),
        "transfer_holds_sender" => t("Sender waits during transfer"),
        "planned_run_time" => t("Planned run time per item"),
        "patience" => t("Time before giving up"),
        "balking" => t("Balking"),
        "table" => t("Table"),
        "reciprocal" => t("1/(n + 1)"),
        "join" => t("Joins with probability"),
        "waiting" => t("Number waiting"),
        "counts_in_service" => t("Count those in service"),
        "check_interval" => t("Check every"),
        "check_limit" => t("Fails above, waiting per working server"),
        "restart" => t("Out for (restart)"),
        "keep_in_service" => t("Keep at least in service"),
        "breakdown" => t("Breakdowns"),
        "time_to_failure" => t("Time to failure"),
        "repair" => t("Repair time"),
        "interruptible" => t("Failure interrupts the job"),
        "hands_on_while_down" => t("Hands on finished parts while down"),
        "available" => t("Available outside calendars"),
        "availability" => t("Availability by calendar"),
        "shifts" => t("Units by calendar"),
        "queue_shifts" => t("Waiting room by calendar"),
        "places" => t("Places"),
        "calendar" => t("Calendar"),
        "setup" => t("Setup"),
        "time" => t("Setup time"),
        "on_change_of" => t("Only when this property changes"),
        "by_change" => t("Times for particular changes"),
        "from" => t("From"),
        "to" => t("To"),
        "processing_by" => t("Service time by property"),
        "property" => t("Property"),
        "by_value" => t("Times for particular values"),
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let s = name.replace('_', " ");
    let mut c = s.chars();
    let english = c
        .next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default();
    td(&english)
}

/// How a distribution or enum choice reads: "truncated_normal" → "Truncated normal".
pub fn choice_label(tag: &str) -> String {
    match tag {
        "log_normal" => t("Log-normal").into(),
        "" => t("from its value").into(),
        "long" => t("Whole number").into(),
        "double" => t("Decimal number").into(),
        "boolean" => t("Yes or no").into(),
        "string" => t("Text").into(),
        "dateTime" => t("Date and time").into(),
        "user" => t("Data points").into(),
        "hour" => t("hours").into(),
        "day" => t("days").into(),
        "year" => t("years").into(),
        "min" => t("minutes").into(),
        "s" => t("seconds").into(),
        "ms" => t("milliseconds").into(),
        "mm" => t("millimetres").into(),
        "cm" => t("centimetres").into(),
        "m" => t("metres").into(),
        "km" => t("kilometres").into(),
        "in" => t("inches").into(),
        "ft" => t("feet").into(),
        "inverse" => t("By inversion").into(),
        "fast" => t("Fast").into(),
        other => label(other),
    }
}

/// Whether a distribution's parameter is a time (in the model's time unit) rather than a count or
/// a shape.
fn is_time(dist: &str, field: &str) -> bool {
    match dist {
        "poisson" | "binomial" => false,
        // A beta's shapes are numbers; its range is in time.
        "beta" => matches!(field, "min" | "max"),
        "gamma" | "weibull" => field == "scale",
        _ => matches!(field, "value" | "mean" | "min" | "max" | "mode" | "std_dev"),
    }
}

/// Draws the editor for one parameter: `name` within the command's schema, with its current
/// value. `time` says the value (or a distribution's time parameters) is in the model's time
/// unit. Returns the new value when the user commits a change.
pub fn field(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    key: &str,
    name: &str,
    current: &Value,
    time: bool,
) -> Option<Value> {
    let node = schema.property(name)?;
    let help = schema.description(node).map(str::to_owned);
    let label = label(name);
    let nullable = help.as_deref().is_some_and(|h| h.contains("`null`"));
    edit(
        ui,
        cx,
        schema,
        node,
        key,
        &label,
        help.as_deref(),
        current,
        time,
        nullable,
    )
}

#[allow(clippy::too_many_arguments)]
fn edit(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    node: &Value,
    key: &str,
    label: &str,
    help: Option<&str>,
    current: &Value,
    time: bool,
    nullable: bool,
) -> Option<Value> {
    let resolved = schema.non_null(node);
    if is_mixed(key)
        && matches!(
            resolved,
            Node::Typed(_, "array" | "object") | Node::Keyed(_)
        )
    {
        return mixed_whole(ui, schema, node, label, help, nullable);
    }
    match resolved {
        Node::Tagged(n) => tagged(ui, cx, schema, n, key, label, current, nullable),
        Node::Typed(n, "object") => object(ui, cx, schema, n, key, label, help, current, nullable),
        Node::Enum(options) => row(ui, label, help, |ui| {
            let now = current.as_str().unwrap_or("");
            let mut picked = None;
            let shown = if is_mixed(key) {
                t("Mixed values").to_owned()
            } else {
                choice_label(now)
            };
            craft_ui::ComboBox::from_id_salt(key)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for o in &options {
                        if ui.selectable_label(*o == now, choice_label(o)).clicked() && *o != now {
                            picked = Some(json!(o));
                        }
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
            picked
        }),
        Node::Typed(n, "boolean") => {
            // Left out, a setting has the schema's default (`hands_on_while_down` is true).
            let mut b = current
                .as_bool()
                .or_else(|| node["default"].as_bool())
                .or_else(|| n["default"].as_bool())
                .unwrap_or(false);
            let mark = take_mark();
            let box_ =
                egui::Checkbox::new(&mut b, marked_text(label, mark)).indeterminate(is_mixed(key));
            let r = if mark.is_some() {
                // The reset on the box's line, after it.
                ui.horizontal(|ui| {
                    let r = ui.add(box_);
                    reset_button(ui, mark, label);
                    r
                })
                .inner
            } else {
                ui.add(box_)
            };
            let r = match help {
                Some(h) => r.on_hover_text(h),
                None => r,
            };
            describe_mark(ui, &r, mark, help);
            r.changed().then(|| json!(b))
        }
        Node::Typed(n, ty @ ("number" | "integer")) => {
            let integer = ty == "integer";
            let unit = if time {
                Some(cx.time_unit.to_owned())
            } else {
                None
            };
            if nullable {
                // An optional limit: a checkbox to have one, then its value. Values that differ
                // between the selected blocks (some set, or set differently): a box neither
                // ticked nor clear, and a field that sets them all.
                let mixed = is_mixed(key);
                let mut on = !current.is_null();
                let mut out = None;
                row(ui, label, help, |ui| {
                    let r = ui
                        .add(egui::Checkbox::new(&mut on, "").indeterminate(mixed))
                        .on_hover_text(t("Set a value"));
                    // Named after the field, for screen readers (the box has no text of its own).
                    let ticked = on;
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, ticked, label)
                    });
                    if r.changed() {
                        // A first value of the field's scale: room for ten waiting, one
                        // entity inside at the start, half the entities down a flow, or a
                        // thousand arrivals.
                        let first = if key.ends_with("queue_capacity") {
                            json!(10)
                        } else if key.ends_with("/starting") || key.ends_with("/quantity") {
                            json!(1)
                        } else if key.ends_with("/probability") {
                            json!(0.5)
                        } else {
                            json!(1000)
                        };
                        out = Some(if on { first } else { Value::Null });
                    }
                    if mixed {
                        out = out.or_else(|| {
                            mixed_number(ui, cx, key, label, integer, n, unit.as_deref())
                        });
                    } else if on {
                        out = out.or_else(|| {
                            number(ui, cx, key, label, current, integer, n, unit.as_deref())
                        });
                    } else if key.ends_with("/starting") {
                        // Unticked, the block starts empty.
                        ui.label(theme::weak(ui, t("None")));
                    } else {
                        ui.label(theme::weak(ui, t("unlimited")));
                    }
                    out.clone()
                })
            } else {
                row(ui, label, help, |ui| {
                    number(ui, cx, key, label, current, integer, n, unit.as_deref())
                })
            }
        }
        Node::Typed(n, "array") => {
            let item = schema.resolve(&n["items"]);
            // Rows of numbers and text (a distribution's points, a mix's values and shares).
            let numbers = item["properties"].as_object().is_some_and(|m| {
                m.values()
                    .all(|p| matches!(p["type"].as_str(), Some("number" | "integer" | "string")))
            }) && item["properties"].get("calendar").is_none();
            if numbers {
                array(ui, cx, schema, n, key, label, current, time)
            } else {
                records(ui, cx, schema, item, key, label, help, current)
            }
        }
        Node::Keyed(n) => keyed(ui, cx, schema, n, key, label, current, time),
        Node::Typed(_, "string") => row(ui, label, help, |ui| {
            text(ui, cx, key, label, current, 260.0)
        }),
        _ => {
            ui.label(theme::weak(
                ui,
                tf("{field}: not editable here yet", &[("field", label)]),
            ));
            None
        }
    }
}

/// A form's label column: left-aligned text in a fixed width, so the editors line up.
pub fn label_cell(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    height: f32,
) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(170.0, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(170.0, height));
            ui.add(egui::Label::new(text).truncate())
        },
    )
    .inner
}

/// The outline a text field shows at rest, so it reads as a field on the canvas (focus draws
/// its own).
pub fn field_outline(ui: &egui::Ui, r: &egui::Response) {
    if !r.has_focus() {
        let p = theme::palette(ui.ctx());
        let stroke = if r.hovered() {
            p.text_weak
        } else {
            p.control_border
        };
        ui.painter().rect_stroke(
            r.rect,
            4.0,
            egui::Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
    }
}

/// A form row: the label in a fixed column, the editor beside it. A row given an explanation
/// (see [`explain`]) has a "?" beside its label that opens it under the row: a button, so the
/// keyboard reaches it, rather than a tooltip only a pointer finds. A marked field's row (see
/// [`field_marked`]) has its label in bold and a reset after the editor while the value differs
/// from its reference.
fn row<R>(
    ui: &mut egui::Ui,
    label: &str,
    help: Option<&str>,
    editor: impl FnOnce(&mut egui::Ui) -> Option<R>,
) -> Option<R> {
    let help = help.map(plain);
    let help = help.as_deref();
    let mark = take_mark();
    let explained = EXPLAIN.with(|e| e.borrow_mut().take());
    let open_id = explained
        .as_ref()
        .map(|(key, _)| egui::Id::unique(("form explain", key.as_str())));
    let mut open = open_id.is_some_and(|id| ui.data(|d| d.get_temp(id).unwrap_or(false)));
    let out = ui
        .horizontal(|ui| {
            let r = match open_id {
                Some(id) => {
                    // The label and its "?" share the label column, so the editors line up.
                    ui.allocate_ui_with_layout(
                        egui::vec2(170.0, 26.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(egui::vec2(170.0, 26.0));
                            ui.set_max_width(170.0);
                            // Cut short, so the "?" keeps its room in a long label.
                            let r = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(144.0, 26.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(marked_text(label, mark)).truncate(),
                                        )
                                    },
                                )
                                .inner;
                            let q = ui.add(egui::Button::new("?").small().corner_radius(8.0));
                            q.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("{label} ?"),
                                )
                            });
                            ui.ctx()
                                .accesskit_node_builder(q.id, |n| n.set_expanded(open));
                            if q.clicked() {
                                open = !open;
                                ui.data_mut(|d| d.insert_temp(id, open));
                            }
                            r
                        },
                    )
                    .inner
                }
                None => label_cell(ui, marked_text(label, mark), 26.0),
            };
            let r = match help {
                Some(h) => r.on_hover_text(h),
                None => r,
            };
            describe_mark(ui, &r, mark, help);
            let out = editor(ui);
            reset_button(ui, mark, label);
            out
        })
        .inner;
    if let Some((_, text)) = explained
        && open
    {
        ui.add(egui::Label::new(theme::weak(ui, text)).wrap());
    }
    out
}

/// A number field: craft-ui's `NumberField`, which reads and writes numbers the way the user's
/// region does (its decimal mark and grouping), commits on Enter or leaving the field, steps with
/// the arrow keys, and leaves text that isn't a number in the field, outlined with the reason,
/// until it is fixed or Esc restores the value. A number outside the field's limits (its schema's
/// `minimum`, `exclusiveMinimum` and `maximum`, see [`Limits`]) is refused the same way: it stays
/// in the field, outlined, with the reason under it, and the model keeps its value until the
/// field holds one within them or Esc puts the model's back. Returns the new value when it
/// changed.
#[allow(clippy::too_many_arguments)]
fn number(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    key: &str,
    label: &str,
    current: &Value,
    integer: bool,
    node: &Value,
    unit: Option<&str>,
) -> Option<Value> {
    if is_mixed(key) {
        return mixed_number(ui, cx, key, label, integer, node, unit);
    }
    let unit_width = unit.filter(|u| !u.is_empty()).map_or(0.0, |u| {
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.fonts_mut(|f| {
            f.layout_no_wrap(u.to_owned(), font, egui::Color32::WHITE)
                .size()
                .x
        })
    });
    let unit = unit
        .filter(|u| !u.is_empty())
        .map(|u| Unit::new(&format!("{{n}} {u}")));
    let limits = Limits::of(node, integer);
    let decimals = if integer { 0..=0 } else { 0..=6 };
    // The model's value, and the refused one the field holds instead (in `drafts` under the
    // field's key, as the user's region writes it), until it is fixed or Esc drops it.
    let model = if integer {
        current.as_u64().map_or(0.0, |v| v as f64)
    } else {
        current.as_f64().unwrap_or(0.0)
    };
    // Only while the limits refuse it: a refusal that no longer holds (the distribution's kind
    // changed, units by calendar were added) gives the field back to the model's value.
    let held = cx
        .drafts
        .get(key)
        .and_then(|s| cx.numbers.parse(s).ok())
        .filter(|v| limits.refuse(*v, cx.numbers).is_some());
    if held.is_none() {
        cx.drafts.remove(key);
    }
    // A column, so a message can go under the field; always one, so the field's id (and the
    // text typed into it) doesn't change when a message appears.
    ui.vertical(|ui| {
        // Whatever reason craft-ui gives for this field's text, this frame (see `messages`).
        DESCRIBED.with(|d| d.borrow_mut().take());
        // Without a range of its own, so what was typed reaches the limits below rather than
        // being clamped to them; an integer field rounds to whole numbers.
        let mut v = held.unwrap_or(model);
        // The unit is drawn inside the field, so a long one ("USD/day") gets its own room and
        // leaves the number its usual width: 1,000 must not show as "1,00".
        let mut field = NumberField::new(&mut v, cx.numbers)
            .id_salt(key)
            .decimals(decimals.clone())
            .desired_width(110.0 + (unit_width - 30.0).max(0.0));
        if let Some(u) = unit {
            field = field.unit(u);
        }
        let r = ui.add(field);
        let reason = DESCRIBED.with(|d| d.borrow_mut().take());
        // Named for assistive technology (and tests) by the row's label.
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        // A problem's field, asked for by Run, the problems chip or the status bar.
        if FOCUS.with(|f| {
            f.borrow()
                .as_deref()
                .is_some_and(|k| key == k || key.starts_with(&format!("{k}/")))
        }) {
            FOCUS.with(|f| f.borrow_mut().take());
            r.request_focus();
            r.scroll_to_me(Some(egui::Align::Center));
        }
        let mut out = None;
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // Esc: the model's value again.
            cx.drafts.remove(key);
        } else if r.changed() {
            if limits.refuse(v, cx.numbers).is_some() {
                cx.drafts
                    .insert(key.to_owned(), cx.numbers.format(v, decimals.clone()));
            } else {
                cx.drafts.remove(key);
                if v != model {
                    out = Some(if integer { json!(v as u64) } else { json!(v) });
                }
            }
        }
        let shown = cx.numbers.format(model, decimals);
        // Text that isn't a number, or a number the limits refuse, in words under the field once
        // the user has left it (while typing, craft-ui's tooltip says the same for text), so the
        // error isn't the red outline alone.
        let refused = cx
            .drafts
            .get(key)
            .and_then(|s| cx.numbers.parse(s).ok())
            .and_then(|bad| limits.refuse(bad, cx.numbers));
        if refused.is_some() {
            let p = theme::palette(ui.ctx());
            ui.painter().rect_stroke(
                r.rect,
                4.0,
                egui::Stroke::new(1.5, p.error),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(reason) = reason.or(refused)
            && !r.has_focus()
        {
            theme::error_message(
                ui,
                tf(
                    "{reason}. {field} is still {value}.",
                    &[("reason", &reason), ("field", label), ("value", &shown)],
                ),
            );
        }
        out
    })
    .inner
}

/// The values a number field takes, from its schema: `minimum`, `exclusiveMinimum` and
/// `maximum`, and for an integer the most its format holds. The engine's command schemas give
/// unsigned integers their minimum of 0; the forms add the limits the model checks for (a
/// distribution's, see [`with_limits`]; at least one unit or entity, see `editor.rs`).
struct Limits {
    min: Option<f64>,
    above: Option<f64>,
    max: Option<f64>,
    /// The maximum is the schema's (a probability's 1), not just the most the format holds.
    range: bool,
}

impl Limits {
    fn of(node: &Value, integer: bool) -> Self {
        let most = match node["format"].as_str() {
            Some("uint32") => Some(f64::from(u32::MAX)),
            _ if integer => Some(u64::MAX as f64),
            _ => None,
        };
        Self {
            min: node["minimum"].as_f64().or(integer.then_some(0.0)),
            above: node["exclusiveMinimum"].as_f64(),
            max: node["maximum"].as_f64().or(most),
            range: node["maximum"].is_number(),
        }
    }

    /// Why `v` is refused, in words, or `None` if it is within the limits.
    fn refuse(&self, v: f64, numbers: &LocaleNumbers) -> Option<String> {
        let n = |x: f64| numbers.format(x, 0..=6);
        let low = self.min.is_some_and(|m| v < m) || self.above.is_some_and(|m| v <= m);
        let high = self.max.is_some_and(|m| v > m);
        if !(low || high) {
            return None;
        }
        Some(match (self.min, self.above, self.max) {
            (Some(min), _, Some(max)) if self.range => tf(
                "Must be from {min} to {max}",
                &[("min", &n(min)), ("max", &n(max))],
            ),
            _ if high => t("Number too large").to_owned(),
            (_, Some(above), _) => tf("Must be more than {min}", &[("min", &n(above))]),
            (Some(min), _, _) => tf("Must be {min} or more", &[("min", &n(min))]),
            _ => return None,
        })
    }
}

/// The times the model needs above 0, not just 0 or more: a planned run time per item
/// (`PlannedRunTimeNotPositive`) and a health check's interval (`HealthCheckIntervalNotPositive`).
fn positive_time(key: &str) -> bool {
    key.ends_with("planned_run_time") || key.ends_with("check_interval")
}

/// A distribution's field `f` with the limits the model checks it against
/// (`Dist::check`), and with none below 0 when it is a time: no time is negative. A truncated
/// normal's underlying mean may be negative (its draws stay within its own minimum and
/// maximum). When the time must be above 0 (`positive`), a distribution whose one parameter is
/// its mean refuses 0 too.
fn with_limits(node: &Value, dist: &str, f: &str, time: bool, positive: bool) -> Value {
    let mut n = node.clone();
    if !n.is_object() {
        return n;
    }
    match (dist, f) {
        // A user distribution's points are weights.
        ("user", "probability") => n["minimum"] = json!(0.0),
        (_, "probability") => {
            n["minimum"] = json!(0.0);
            n["maximum"] = json!(1.0);
        }
        ("truncated_normal", "std_dev") | ("log_normal", "mean") | (_, "shape" | "scale") => {
            n["exclusiveMinimum"] = json!(0.0);
        }
        ("truncated_normal", "mean") => {}
        (_, "k") => n["minimum"] = json!(1),
        (_, "std_dev") | ("exponential" | "erlang" | "poisson", "mean") => {
            n["minimum"] = json!(0.0);
        }
        _ if time => n["minimum"] = json!(0.0),
        _ => {}
    }
    if positive
        && matches!(
            (dist, f),
            ("constant", "value") | ("exponential" | "erlang" | "poisson", "mean")
        )
    {
        n["exclusiveMinimum"] = json!(0.0);
    }
    n
}

thread_local! {
    /// The reason craft-ui last gave for text that isn't a number, as it describes it: a number
    /// field's error is its own, so the form reads it from here, just after drawing the field.
    /// Per thread, as the interface draws on one (and each test on its own).
    static DESCRIBED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The key of a field to focus and scroll to when it is next drawn (a problem's field): the
    /// first number field with this key, or under it, takes it.
    static FOCUS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The explanation the next form row opens from its "?", with the field's key.
    static EXPLAIN: std::cell::RefCell<Option<(String, &'static str)>> =
        const { std::cell::RefCell::new(None) };
    /// How the field [`field_marked`] is drawing compares with its reference: its label, the
    /// first the field draws, takes it.
    static MARK: std::cell::Cell<Option<Mark>> = const { std::cell::Cell::new(None) };
    /// Whether the reset of the field [`field_marked`] is drawing was clicked.
    static RESET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The keys of the fields, and of the parts of fields, whose values differ between the
    /// selected blocks (see [`set_mixed`]).
    static MIXED: std::cell::RefCell<BTreeSet<String>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
}

/// How a field compares with what it is measured against (see `props`): one that differs is
/// drawn with its label in bold and a reset beside it, as established simulation and design
/// tools draw a value changed from its default or from the inherited one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    pub changed: bool,
    pub against: Against,
}

impl Mark {
    /// What the bold says, in words: for screen readers and the reset's tooltip.
    fn why(self) -> &'static str {
        match self.against {
            Against::Default => t("Changed from the default"),
            Against::Inherited => t("Changed from the inherited scenario"),
        }
    }
}

/// What a field drawn by [`field_marked`] did this frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Marked {
    Unchanged,
    /// The user committed a new value.
    Set(Value),
    /// The user asked for the reference value back.
    Reset,
}

/// [`field`], with its label in bold and a reset beside it when `mark` says the value differs
/// from its reference. The reset is drawn only then, at the end of the label's line, which has
/// a layout of its own, so it appearing gives no widget below it a new id (and a field being
/// typed in keeps the keyboard).
#[allow(clippy::too_many_arguments)]
pub(crate) fn field_marked(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    key: &str,
    name: &str,
    current: &Value,
    time: bool,
    mark: Mark,
) -> Marked {
    MARK.with(|m| m.set(Some(mark)));
    RESET.with(|r| r.set(false));
    let out = field(ui, cx, schema, key, name, current, time);
    MARK.with(|m| m.set(None));
    if RESET.with(|r| r.replace(false)) {
        Marked::Reset
    } else {
        out.map_or(Marked::Unchanged, Marked::Set)
    }
}

/// Marks the fields (and parts of fields) under `keys` as holding values that differ between the
/// selected blocks: a number field is then empty with a dash, a choice says "Mixed values" and a
/// box is neither ticked nor clear. Set before drawing a multi-selection's fields, and cleared
/// (an empty set) after.
pub(crate) fn set_mixed(keys: BTreeSet<String>) {
    MIXED.with(|m| *m.borrow_mut() = keys);
}

fn is_mixed(key: &str) -> bool {
    MIXED.with(|m| m.borrow().contains(key))
}

/// The mark of the field being drawn, for its label (the first one it draws).
fn take_mark() -> Option<Mark> {
    MARK.with(|m| m.take())
}

/// A field's label: bold when its value differs from its reference.
pub(crate) fn marked_text(label: &str, mark: Option<Mark>) -> egui::RichText {
    if mark.is_some_and(|m| m.changed) {
        theme::strong(label)
    } else {
        egui::RichText::new(label)
    }
}

/// Says on the label `r`, for screen readers, that its field differs: the bold says it only to
/// the eye (WCAG 1.3.1). Its tooltip `hover`, which is also its description, follows. Called
/// after the tooltip is set, which would otherwise replace it.
pub(crate) fn describe_mark(
    ui: &egui::Ui,
    r: &egui::Response,
    mark: Option<Mark>,
    hover: Option<&str>,
) {
    if let Some(m) = mark.filter(|m| m.changed) {
        let why = match hover {
            Some(h) => format!("{}. {h}", m.why()),
            None => m.why().to_owned(),
        };
        ui.ctx()
            .accesskit_node_builder(r.id, |n| n.set_description(why));
    }
}

/// The reset beside a field whose value differs from its reference ("Reset Capacity" to a screen
/// reader, a ↺ drawn rather than a font glyph): nothing when it does not differ. True when
/// clicked, which [`field_marked`] reports as [`Marked::Reset`].
pub(crate) fn reset_button(ui: &mut egui::Ui, mark: Option<Mark>, label: &str) -> bool {
    let Some(m) = mark.filter(|m| m.changed) else {
        return false;
    };
    let r = ui
        .add(egui::Button::new("").min_size(egui::vec2(24.0, 24.0)))
        .on_hover_text(m.why());
    let name = tf("Reset {field}", &[("field", label)]);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let ink = ui.style().interact(&r).fg_stroke.color;
    paint_reset(ui.painter(), r.rect.center(), 6.0, ink);
    let clicked = r.clicked();
    if clicked {
        RESET.with(|x| x.set(true));
    }
    clicked
}

/// The reset mark: a ring open at the top right, its arrowhead turning it anticlockwise (↺).
fn paint_reset(painter: &egui::Painter, centre: egui::Pos2, radius: f32, ink: egui::Color32) {
    use std::f32::consts::PI;
    let stroke = egui::Stroke::new(1.6, ink);
    let (from, to) = (-0.3 * PI, 1.35 * PI);
    let at = |a: f32| centre + egui::vec2(a.cos(), a.sin()) * radius;
    let points: Vec<egui::Pos2> = (0..=16)
        .map(|i| at(from + (to - from) * i as f32 / 16.0))
        .collect();
    painter.add(egui::Shape::line(points, stroke));
    // At the open end, pointing along the ring the way it turns.
    let tip = at(from);
    let along = egui::vec2(from.sin(), -from.cos());
    let across = egui::vec2(-along.y, along.x);
    painter.add(egui::Shape::convex_polygon(
        vec![
            tip + along * 3.5,
            tip - along * 1.0 + across * 3.0,
            tip - along * 1.0 - across * 3.0,
        ],
        ink,
        egui::Stroke::NONE,
    ));
}

/// A number field for several blocks whose values differ: empty, with a dash, as established
/// tools show mixed values, and described as "Mixed values" to screen readers. A number entered
/// (Enter, or leaving the field) sets them all; one that isn't a number or that the limits refuse
/// stays in the field, with the reason under it, until it is fixed or Esc drops it.
#[allow(clippy::too_many_arguments)]
fn mixed_number(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    key: &str,
    label: &str,
    integer: bool,
    node: &Value,
    unit: Option<&str>,
) -> Option<Value> {
    let limits = Limits::of(node, integer);
    ui.vertical(|ui| {
        let mut text = cx.drafts.get(key).cloned().unwrap_or_default();
        let r = ui
            .horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .id_salt(key)
                        .hint_text("—")
                        .desired_width(110.0),
                );
                if let Some(u) = unit.filter(|u| !u.is_empty()) {
                    ui.label(theme::weak(ui, u));
                }
                r
            })
            .inner;
        field_outline(ui, &r);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        let mixed = t("Mixed values");
        ui.ctx()
            .accesskit_node_builder(r.id, |n| n.set_description(mixed));
        // A field asked to take the keyboard (after its reset), as `number` takes it.
        if FOCUS.with(|f| {
            f.borrow()
                .as_deref()
                .is_some_and(|k| key == k || key.starts_with(&format!("{k}/")))
        }) {
            FOCUS.with(|f| f.borrow_mut().take());
            r.request_focus();
            r.scroll_to_me(Some(egui::Align::Center));
        }
        let mut out = None;
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            cx.drafts.remove(key);
        } else if r.lost_focus() {
            let typed = text.trim().to_owned();
            let value = cx
                .numbers
                .parse(&typed)
                .ok()
                .map(|v| if integer { v.round() } else { v })
                .filter(|v| limits.refuse(*v, cx.numbers).is_none());
            match value {
                _ if typed.is_empty() => {
                    cx.drafts.remove(key);
                }
                Some(v) => {
                    cx.drafts.remove(key);
                    out = Some(if integer { json!(v as u64) } else { json!(v) });
                }
                None => {
                    cx.drafts.insert(key.to_owned(), typed);
                }
            }
        } else if r.has_focus() || r.changed() {
            cx.drafts.insert(key.to_owned(), text);
        }
        // Text kept because it was refused, in words once the field is left.
        if !r.has_focus()
            && out.is_none()
            && let Some(typed) = cx.drafts.get(key)
        {
            let reason = cx
                .numbers
                .parse(typed)
                .ok()
                .and_then(|v| limits.refuse(v, cx.numbers))
                .unwrap_or_else(|| t("Not a number").to_owned());
            theme::error_message(ui, reason);
        }
        out
    })
    .inner
}

/// A field whose values differ between the selected blocks and that has no one editor for them
/// all (a list, a set of settings): its label and "Mixed values". One that may be left out has a
/// box neither ticked nor clear, which gives them all a first value. Its reset puts each block's
/// own reference value back.
fn mixed_whole(
    ui: &mut egui::Ui,
    schema: Schema<'_>,
    node: &Value,
    label: &str,
    help: Option<&str>,
    nullable: bool,
) -> Option<Value> {
    row(ui, label, help, |ui| {
        let mut out = None;
        if nullable {
            let mut on = false;
            let r = ui
                .add(egui::Checkbox::new(&mut on, "").indeterminate(true))
                .on_hover_text(t("Set a value"));
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, false, label));
            if r.changed() {
                out = Some(first_value(schema, node));
            }
        }
        ui.label(theme::weak(ui, t("Mixed values")));
        out
    })
}

/// Gives the next form row drawn, the field with `key`, a "?" that opens `text` under it
/// (`None`: no "?").
pub(crate) fn explain(key: &str, text: Option<&'static str>) {
    EXPLAIN.with(|e| *e.borrow_mut() = text.map(|t| (key.to_owned(), t)));
}

/// Focuses the number field with `key` (or the first under it) when it is next drawn; `None`
/// forgets a focus not taken.
pub(crate) fn focus(key: Option<String>) {
    FOCUS.with(|f| *f.borrow_mut() = key);
}

/// The key of the field waiting to be focused, if any.
pub(crate) fn focus_key() -> Option<String> {
    FOCUS.with(|f| f.borrow().clone())
}

/// Whether a field with `key`, or under it, waits to be focused (its section opens for it).
pub(crate) fn focus_waits(key: &str) -> bool {
    FOCUS.with(|f| {
        f.borrow()
            .as_deref()
            .is_some_and(|k| k == key || k.starts_with(&format!("{key}/")))
    })
}

/// `numbers`, with craft-ui's reasons for text that isn't a number in the interface language,
/// each kept for the form to show under its field.
pub(crate) fn messages(numbers: LocaleNumbers) -> LocaleNumbers {
    numbers.with_messages(|english| {
        let shown = t(english).to_owned();
        DESCRIBED.with(|d| *d.borrow_mut() = Some(shown.clone()));
        shown
    })
}

/// A tagged union (a distribution): its kind as a choice, then the chosen kind's fields. When
/// `nullable`, the first choice is None (a transfer time that can be removed).
#[allow(clippy::too_many_arguments)]
fn tagged(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    node: &Value,
    key: &str,
    label: &str,
    current: &Value,
    nullable: bool,
) -> Option<Value> {
    let variants: Vec<&Value> = node["oneOf"].as_array().into_iter().flatten().collect();
    let tag_of = |v: &Value| v["properties"]["type"]["const"].as_str().map(str::to_owned);
    let now = current["type"].as_str().unwrap_or("").to_owned();
    let mut out = None;

    let picked = row(ui, label, node["description"].as_str(), |ui| {
        let mut picked = None;
        let shown = if is_mixed(key) {
            t("Mixed values").to_owned()
        } else if nullable && current.is_null() {
            t("None").to_owned()
        } else {
            choice_label(&now)
        };
        craft_ui::ComboBox::from_id_salt(key)
            .selected_text(shown)
            .width(170.0)
            .show_ui(ui, |ui| {
                let mixed = is_mixed(key);
                if nullable
                    && ui
                        .selectable_label(current.is_null() && !mixed, t("None"))
                        .clicked()
                    && (!current.is_null() || mixed)
                {
                    out = Some(Value::Null);
                }
                for v in &variants {
                    if let Some(tag) = tag_of(v) {
                        let r = ui.selectable_label(tag == now, choice_label(&tag));
                        let r = match v["description"].as_str() {
                            Some(d) => r.on_hover_text(plain(d)),
                            None => r,
                        };
                        if r.clicked() && tag != now {
                            picked = Some(tag);
                        }
                    }
                }
            })
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
        picked
    });
    if let Some(tag) = picked
        && let Some(v) = variants.iter().find(|v| tag_of(v).as_deref() == Some(&tag))
    {
        out = Some(default_variant(v, &tag, current));
    }

    // The chosen kind's fields, indented under it, in the schema's required order, then the
    // optional ones (whose order the schema does not keep) with a minimum before a maximum.
    if let Some(v) = variants.iter().find(|v| tag_of(v).as_deref() == Some(&now)) {
        let mut fields: Vec<&str> = v["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(
                v["properties"]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.keys().map(String::as_str)),
            )
            .filter(|f| *f != "type")
            .fold(Vec::new(), |mut acc, f| {
                if !acc.contains(&f) {
                    acc.push(f);
                }
                acc
            });
        let required = v["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|f| f.as_str() != Some("type"))
            .count();
        let from = required.min(fields.len());
        if let Some(optional) = fields.get_mut(from..) {
            optional.sort_by_key(|f| match *f {
                "min" => 0,
                "mode" => 1,
                "max" => 2,
                _ => 3,
            });
        }
        ui.indent(key, |ui| {
            for f in fields {
                let k = format!("{key}/{f}");
                // The model's limits on the field, and none below 0 for a time (a property's
                // random value, under `…/random`, is not a time, and a Monte Carlo input's, under
                // `mc/`, may be below 0: a rebate). The input's values are shown in its own unit
                // ([`Cx::time_unit`]).
                let time = is_time(&now, f) && !key.ends_with("/random") && !key.starts_with("mc/");
                let fnode = with_limits(
                    schema.resolve(&v["properties"][f]),
                    &now,
                    f,
                    time,
                    positive_time(key),
                );
                let changed = edit(
                    ui,
                    cx,
                    schema,
                    &fnode,
                    &k,
                    &label_for(f),
                    fnode["description"].as_str(),
                    &field_or_default(current, &now, f, &fnode),
                    is_time(&now, f),
                    false,
                );
                if let Some(nv) = changed {
                    let mut obj = current.as_object().cloned().unwrap_or_default();
                    obj.insert(f.to_owned(), nv);
                    out = Some(Value::Object(obj));
                }
            }
        });
    }
    out
}

fn label_for(f: &str) -> String {
    label(f)
}

/// A schema description as a tooltip shows it: the descriptions are the engine's doc comments,
/// whose code marks (`trials`) are for the documentation, not the window.
fn plain(doc: &str) -> String {
    doc.replace('`', "")
}

/// Field `f` of a value of kind `kind`, or the value it stands for when it is left out: the
/// schema's default, or a beta's range [0, 1] (written only when it is another).
fn field_or_default(current: &Value, kind: &str, f: &str, node: &Value) -> Value {
    if !current[f].is_null() {
        return current[f].clone();
    }
    if !node["default"].is_null() {
        return node["default"].clone();
    }
    match (kind, f) {
        ("beta", "min") => json!(0.0),
        ("beta", "max") => json!(1.0),
        _ => Value::Null,
    }
}

/// A new value of kind `tag`, keeping what carries over from `current` (a mean stays a mean).
fn default_variant(variant: &Value, tag: &str, current: &Value) -> Value {
    let mut obj = Map::new();
    obj.insert("type".into(), json!(tag));
    let old_mean = current["mean"]
        .as_f64()
        .or_else(|| current["value"].as_f64())
        .unwrap_or(1.0);
    for (f, node) in variant["properties"].as_object().into_iter().flatten() {
        if f == "type" {
            continue;
        }
        let v = if let Some(old) = current
            .get(f)
            .filter(|v| !v.is_null() && current["type"] != "user")
        {
            old.clone()
        } else {
            match (f.as_str(), node["type"].as_str()) {
                ("mean" | "value" | "mode", _) => json!(old_mean),
                // Around the mean by half its size, whichever side of 0 it is on (a negative
                // constant gives min < max and a spread above 0).
                ("min", _) => json!(old_mean - 0.5 * old_mean.abs()),
                ("max", _) => json!(old_mean + 0.5 * old_mean.abs()),
                ("std_dev", _) => json!(0.25 * old_mean.abs()),
                ("probability", _) => json!(0.5),
                // A balking table's first row: half join once one waits.
                ("join", _) => json!([{"waiting": 1, "probability": 0.5}]),
                (_, Some("integer")) => json!(2),
                (_, Some("boolean")) => json!(false),
                (_, Some("array")) => json!([
                    {"probability": 0.5, "value": old_mean * 0.5},
                    {"probability": 1.0, "value": old_mean * 1.5}
                ]),
                _ => json!(1.0),
            }
        };
        obj.insert(f.clone(), v);
    }
    Value::Object(obj)
}

/// A first value for a field being turned on or a row being added: the schema's required fields,
/// a distribution as an exponential with mean 1, a setting at its default.
fn first_value(schema: Schema<'_>, node: &Value) -> Value {
    match schema.non_null(node) {
        Node::Tagged(n) => {
            let variants: Vec<&Value> = n["oneOf"].as_array().into_iter().flatten().collect();
            fn tag_of(v: &Value) -> Option<&str> {
                v["properties"]["type"]["const"].as_str()
            }
            variants
                .iter()
                .find(|v| tag_of(v) == Some("exponential"))
                .or_else(|| variants.first())
                .and_then(|v| Some(default_variant(v, tag_of(v)?, &Value::Null)))
                .unwrap_or(Value::Null)
        }
        Node::Typed(n, "object") => {
            let mut obj = Map::new();
            for f in n["required"].as_array().into_iter().flatten() {
                if let Some(f) = f.as_str() {
                    obj.insert(f.to_owned(), first_value(schema, &n["properties"][f]));
                }
            }
            Value::Object(obj)
        }
        Node::Typed(n, "boolean") => json!(
            node["default"]
                .as_bool()
                .or_else(|| n["default"].as_bool())
                .unwrap_or(false)
        ),
        Node::Typed(_, "number" | "integer") => json!(1),
        Node::Typed(_, "array") => json!([]),
        Node::Typed(_, "string") => json!(""),
        Node::Enum(options) => options.first().map_or(Value::Null, |o| json!(o)),
        Node::Keyed(_) => json!({"number": 1.0}),
        _ => Value::Null,
    }
}

/// The heading line of a field drawn as several rows (a set of settings, a list): its label in
/// bold, or for a marked field (see [`field_marked`]) in bold only while its value differs from
/// its reference, with the reset after it. `help` is its tooltip.
fn heading(ui: &mut egui::Ui, label: &str, help: Option<&str>) {
    let mark = take_mark();
    let hover = |r: egui::Response| match help {
        Some(h) => r.on_hover_text(h),
        None => r,
    };
    if mark.is_none() {
        hover(ui.label(theme::strong(label)));
        return;
    }
    ui.horizontal(|ui| {
        let r = hover(ui.label(marked_text(label, mark)));
        describe_mark(ui, &r, mark, help);
        reset_button(ui, mark, label);
    });
}

/// Whether property `f` of an object may be left out or `null` (an `Option` field).
fn optional_field(schema: Schema<'_>, object: &Value, f: &str) -> bool {
    let required = object["required"]
        .as_array()
        .is_some_and(|r| r.iter().any(|x| x == f));
    let node = schema.resolve(&object["properties"][f]);
    let null = node["anyOf"]
        .as_array()
        .is_some_and(|a| a.iter().any(|s| s["type"] == "null"))
        || node["type"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == "null"));
    !required && null
}

/// An object (a server's breakdowns): its fields, indented under its label, required ones first.
/// When `nullable`, a checkbox beside the label turns it on (with a first value) or off.
#[allow(clippy::too_many_arguments)]
fn object(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    node: &Value,
    key: &str,
    label: &str,
    help: Option<&str>,
    current: &Value,
    nullable: bool,
) -> Option<Value> {
    let mut out = None;
    if nullable {
        let mut on = !current.is_null();
        out = row(ui, label, help, |ui| {
            let r = ui.checkbox(&mut on, "").on_hover_text(t("Set a value"));
            let ticked = on;
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, ticked, label));
            if !on {
                ui.label(theme::weak(ui, t("None")));
            }
            r.changed().then(|| {
                if on {
                    first_value(schema, node)
                } else {
                    Value::Null
                }
            })
        });
        if current.is_null() {
            return out;
        }
    } else {
        heading(ui, label, None);
    }
    let fields: Vec<&str> = node["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .chain(
            node["properties"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys().map(String::as_str)),
        )
        .fold(Vec::new(), |mut acc, f| {
            if !acc.contains(&f) {
                acc.push(f);
            }
            acc
        });
    ui.indent(key, |ui| {
        for f in fields {
            let fnode = &node["properties"][f];
            let changed = edit(
                ui,
                cx,
                schema,
                fnode,
                &format!("{key}/{f}"),
                &label_for(f),
                fnode["description"].as_str(),
                &current[f],
                false,
                optional_field(schema, node, f),
            );
            if let Some(nv) = changed {
                let mut obj = current.as_object().cloned().unwrap_or_default();
                if nv.is_null() {
                    obj.remove(f);
                } else {
                    obj.insert(f.to_owned(), nv);
                }
                out = Some(Value::Object(obj));
            }
        }
    });
    out
}

/// A list of settings that each apply while a calendar is active (a server's availability, a
/// source's arrivals, a pool's shifts): one entry per calendar, its calendar chosen from the
/// model's, with a remove button, and a button to add one.
#[allow(clippy::too_many_arguments)]
fn records(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    item: &Value,
    key: &str,
    label: &str,
    help: Option<&str>,
    current: &Value,
) -> Option<Value> {
    let items = current.as_array().cloned().unwrap_or_default();
    let mut out: Option<Vec<Value>> = None;
    let mut removed = None;
    heading(ui, label, help);
    let fields: Vec<String> = item["properties"]
        .as_object()
        .map(|m| m.keys().filter(|k| *k != "calendar").cloned().collect())
        .unwrap_or_default();
    let calendars = cx.calendars.to_vec();
    let name_of = |id: &str| {
        calendars.iter().find(|(i, _)| i == id).map_or_else(
            || id.to_owned(),
            |(i, n)| if n.is_empty() { i.clone() } else { n.clone() },
        )
    };
    let used = |id: &str| items.iter().any(|it| it["calendar"] == id);
    // Entries by calendar, or plain rows (a changeover's times for particular changes).
    let by_calendar = item["properties"]["calendar"].is_object();
    ui.indent(key, |ui| {
        for (i, it) in items.iter().enumerate() {
            let k = format!("{key}/{i}");
            if !by_calendar {
                ui.horizontal(|ui| {
                    ui.label(theme::weak(ui, format!("{} {}", label, i + 1)));
                    if ui.small_button(t("Remove")).clicked() {
                        removed = Some(i);
                    }
                });
            }
            ui.horizontal(|ui| {
                if !by_calendar {
                    return;
                }
                let cal_label = label_for("calendar");
                label_cell(ui, cal_label.as_str(), 26.0);
                let now = it["calendar"].as_str().unwrap_or("");
                craft_ui::ComboBox::from_id_salt(format!("{k}/calendar"))
                    .selected_text(name_of(now))
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for (id, _) in &calendars {
                            // The first active entry applies, so each calendar has one entry.
                            let taken = id != now && used(id);
                            if ui
                                .add_enabled(
                                    !taken,
                                    egui::Button::selectable(id == now, name_of(id)),
                                )
                                .clicked()
                                && id != now
                            {
                                let mut all = out.clone().unwrap_or_else(|| items.clone());
                                all[i]["calendar"] = json!(id);
                                out = Some(all);
                            }
                        }
                    })
                    .response
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::ComboBox,
                            true,
                            format!("{cal_label} {}", i + 1),
                        )
                    });
                if ui.small_button(t("Remove")).clicked() {
                    removed = Some(i);
                }
            });
            ui.indent(&k, |ui| {
                for f in &fields {
                    let fnode = &item["properties"][f.as_str()];
                    // Within an entry, "available" is the entry's own setting, and a time for a
                    // value is a service time (a time for a change is a setup's).
                    let flabel = if f == "available" {
                        t("Available").to_owned()
                    } else if f == "time" && key.contains("/processing_by/") {
                        t("Service time").to_owned()
                    } else {
                        label_for(f)
                    };
                    if let Some(v) = edit(
                        ui,
                        cx,
                        schema,
                        fnode,
                        &format!("{k}/{f}"),
                        &flabel,
                        fnode["description"].as_str(),
                        &it[f.as_str()],
                        false,
                        false,
                    ) {
                        let mut all = out.clone().unwrap_or_else(|| items.clone());
                        all[i][f.as_str()] = v;
                        out = Some(all);
                    }
                }
            });
        }
        if !by_calendar {
            if ui.small_button(t("Add row")).clicked() {
                let mut all = out.clone().unwrap_or_else(|| items.clone());
                all.push(first_value(schema, item));
                out = Some(all);
            }
            return;
        }
        match calendars.iter().find(|(id, _)| !used(id)) {
            Some((first, _)) => {
                if ui.small_button(t("Add calendar entry")).clicked() {
                    let mut all = out.clone().unwrap_or_else(|| items.clone());
                    let mut new = first_value(schema, item);
                    new["calendar"] = json!(first);
                    all.push(new);
                    out = Some(all);
                }
            }
            None if calendars.is_empty() => {
                ui.label(theme::weak(ui, t("The model has no calendars yet.")));
            }
            // Every calendar has its entry.
            None => {}
        }
    });
    // Removed last, so the other entries' edits this frame use the indexes they were drawn with.
    if let Some(i) = removed {
        let mut all = out.unwrap_or(items);
        all.remove(i);
        out = Some(all);
    }
    out.map(Value::Array)
}

/// An array of objects (a user distribution's points, a mix's values and shares): one row each,
/// with a remove button, and a row to add.
#[allow(clippy::too_many_arguments)]
fn array(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    node: &Value,
    key: &str,
    label: &str,
    current: &Value,
    time: bool,
) -> Option<Value> {
    let item = schema.resolve(&node["items"]);
    let items = current.as_array().cloned().unwrap_or_default();
    let mut out: Option<Vec<Value>> = None;
    let mut removed = None;
    heading(ui, label, None);
    // In the order the schema requires them (a mix: the value, then its share).
    let fields: Vec<String> = item["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .chain(
            item["properties"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys().cloned()),
        )
        .fold(Vec::new(), |mut acc, f| {
            if !acc.contains(&f) {
                acc.push(f);
            }
            acc
        });
    let is_text = |f: &str| item["properties"][f]["type"] == "string";
    let texts = fields.iter().any(|f| is_text(f));
    for (i, it) in items.iter().enumerate() {
        ui.horizontal(|ui| {
            for f in &fields {
                let k = format!("{key}/{i}/{f}");
                ui.label(theme::weak(ui, label_for(f)));
                if is_text(f) {
                    if let Some(v) = text(
                        ui,
                        cx,
                        &k,
                        &format!("{} {}", label_for(f), i + 1),
                        &it[f],
                        110.0,
                    ) {
                        let mut all = out.clone().unwrap_or_else(|| items.clone());
                        all[i][f] = v;
                        out = Some(all);
                    }
                    continue;
                }
                let unit = (time && f == "value").then_some(cx.time_unit.to_owned());
                if let Some(v) = number(
                    ui,
                    cx,
                    &k,
                    &format!("{} {}", label_for(f), i + 1),
                    &it[f],
                    item["properties"][f]["type"] == "integer",
                    &with_limits(&item["properties"][f], "user", f, false, false),
                    unit.as_deref(),
                ) {
                    let mut all = out.clone().unwrap_or_else(|| items.clone());
                    all[i][f] = v;
                    out = Some(all);
                }
            }
            if items.len() > 1 && ui.small_button(t("Remove")).clicked() {
                removed = Some(i);
            }
        });
    }
    let add = if texts {
        t("Add value")
    } else {
        t("Add point")
    };
    if ui.small_button(add).clicked() {
        let mut all = out.clone().unwrap_or_else(|| items.clone());
        let mut last = items.last().cloned().unwrap_or_else(|| {
            if texts {
                // A mix's first value, as its schema has it.
                first_value(schema, item)
            } else {
                json!({"probability": 1.0, "value": 1.0})
            }
        });
        // A new value of a mix starts empty, its share the last one's.
        for f in fields.iter().filter(|f| is_text(f)) {
            last[f.as_str()] = json!("");
        }
        all.push(last);
        out = Some(all);
    }
    // Removed last, so the other entries' edits this frame use the indexes they were drawn with.
    if let Some(i) = removed {
        let mut all = out.unwrap_or(items);
        all.remove(i);
        out = Some(all);
    }
    out.map(Value::Array)
}

/// A text field. Commits on Enter or losing focus; Esc restores the value.
pub fn text(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    key: &str,
    label: &str,
    current: &Value,
    width: f32,
) -> Option<Value> {
    let shown = current.as_str().unwrap_or("").to_owned();
    let mut t = cx.drafts.get(key).cloned().unwrap_or_else(|| shown.clone());
    let r = ui.add(
        egui::TextEdit::singleline(&mut t)
            .desired_width(width)
            .font(egui::TextStyle::Monospace),
    );
    field_outline(ui, &r);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cx.drafts.remove(key);
        r.surrender_focus();
        None
    } else if r.lost_focus() {
        cx.drafts.remove(key);
        (t != shown).then(|| json!(t))
    } else {
        if r.has_focus() || r.changed() {
            cx.drafts.insert(key.to_owned(), t);
        }
        None
    }
}

/// How a keyed union's choice reads.
fn key_label(k: &str) -> String {
    match k {
        "number" => t("Number").into(),
        "boolean" => t("Yes or no").into(),
        "text" => t("Text").into(),
        "random" => t("Random").into(),
        "mix" => t("Mix").into(),
        "expression" => t("Expression").into(),
        other => label(other),
    }
}

/// A union of single-key objects: the key as a choice, then its value's editor.
#[allow(clippy::too_many_arguments)]
fn keyed(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    schema: Schema<'_>,
    node: &Value,
    key: &str,
    label: &str,
    current: &Value,
    time: bool,
) -> Option<Value> {
    let variants: Vec<(&str, &Value)> = node["oneOf"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let k = v["required"][0].as_str()?;
            Some((k, &v["properties"][k]))
        })
        .collect();
    let now = current
        .as_object()
        .and_then(|o| o.keys().next())
        .map_or("", String::as_str)
        .to_owned();
    let mut out = None;
    let picked = row(ui, label, node["description"].as_str(), |ui| {
        let mut picked = None;
        craft_ui::ComboBox::from_id_salt(key)
            .selected_text(key_label(&now))
            .width(170.0)
            .show_ui(ui, |ui| {
                for (k, _) in &variants {
                    if ui.selectable_label(*k == now, key_label(k)).clicked() && *k != now {
                        picked = Some((*k).to_owned());
                    }
                }
            })
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
        picked
    });
    if let Some(k) = picked {
        // A starting value of the new kind, carrying a number over where it can.
        let n = current["number"].as_f64().unwrap_or(1.0);
        let v = match k.as_str() {
            "number" => json!(n),
            "boolean" => json!(false),
            "text" => json!(""),
            "random" => json!({"type": "exponential", "mean": n}),
            // Two values, half each; a text value carries over as the first.
            "mix" => json!([
                {"value": current["text"].as_str().unwrap_or("A"), "share": 1.0},
                {"value": "B", "share": 1.0},
            ]),
            "expression" => json!(format!("{n}")),
            _ => Value::Null,
        };
        out = Some(json!({ k: v }));
    }
    if let Some((k, inner)) = variants.iter().find(|(k, _)| *k == now) {
        let k_key = format!("{key}/{k}");
        let changed = ui
            .indent(&k_key, |ui| {
                edit(
                    ui,
                    cx,
                    schema,
                    inner,
                    &k_key,
                    &key_label(k),
                    None,
                    &current[*k],
                    time,
                    false,
                )
            })
            .inner;
        if let Some(v) = changed {
            out = Some(json!({ (*k): v }));
        }
    }
    out
}

#[cfg(test)]
mod limit_tests {
    use super::*;

    /// Every description in `v` (a schema), with the kind it describes where it is a variant.
    fn descriptions<'a>(v: &'a Value, out: &mut Vec<(Option<&'a str>, &'a str)>) {
        match v {
            Value::Object(m) => {
                if let Some(d) = m.get("description").and_then(Value::as_str) {
                    out.push((v["properties"]["type"]["const"].as_str(), d));
                }
                m.values().for_each(|x| descriptions(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| descriptions(x, out)),
            _ => {}
        }
    }

    /// The distributions' descriptions are doc comments with code marks; tooltips show them
    /// without (the binomial's "count of successes in `trials`", the Erlang's and others).
    #[test]
    fn tooltips_show_descriptions_without_code_marks() {
        let schema = crate::editor::params_schema("block.set");
        let mut all = Vec::new();
        descriptions(&schema, &mut all);
        let binomial = all.iter().find(|(kind, _)| *kind == Some("binomial"));
        assert_eq!(
            binomial.map(|(_, d)| plain(d)).as_deref(),
            Some("Binomial count of successes in trials.")
        );
        let marked = all.iter().filter(|(_, d)| d.contains('`')).count();
        assert!(marked > 1, "the schema has code marks to take out");
        assert!(all.iter().all(|(_, d)| !plain(d).contains('`')));
    }

    #[test]
    fn a_truncated_normals_mean_may_be_negative() {
        let n = with_limits(
            &json!({"type": "number"}),
            "truncated_normal",
            "mean",
            true,
            false,
        );
        assert!(
            n["minimum"].is_null() && n["exclusiveMinimum"].is_null(),
            "{n}"
        );
        let m = with_limits(&json!({"type": "number"}), "normal", "mean", true, false);
        assert_eq!(m["minimum"], json!(0.0));
    }

    #[test]
    fn a_time_that_must_be_positive_refuses_a_mean_of_zero() {
        assert!(positive_time("serve/planned_run_time"));
        assert!(positive_time("serve/health_check/check_interval"));
        assert!(!positive_time("serve/service"));
        for (dist, f) in [
            ("constant", "value"),
            ("exponential", "mean"),
            ("erlang", "mean"),
        ] {
            let n = with_limits(&json!({"type": "number"}), dist, f, true, true);
            assert_eq!(n["exclusiveMinimum"], json!(0.0), "{dist}.{f}");
            let o = with_limits(&json!({"type": "number"}), dist, f, true, false);
            assert!(o["exclusiveMinimum"].is_null(), "{dist}.{f}");
        }
    }

    /// Turning a negative constant into a spread keeps the spread above 0 and the bounds in
    /// order, around the value: -10 gives a standard deviation of 2.5 and bounds -15 and -5.
    #[test]
    fn a_negative_constant_becomes_a_distribution_around_it() {
        let variant = json!({ "properties": {
            "type": { "const": "x" },
            "mean": { "type": "number" },
            "std_dev": { "type": "number" },
            "min": { "type": "number" },
            "max": { "type": "number" },
        }});
        let from =
            |v: f64| default_variant(&variant, "x", &json!({ "type": "constant", "value": v }));
        let got = from(-10.0);
        assert_eq!(got["mean"], json!(-10.0));
        assert_eq!(got["std_dev"], json!(2.5));
        assert_eq!(got["min"], json!(-15.0));
        assert_eq!(got["max"], json!(-5.0));
        // Positive values are as before: half and one and a half times the mean.
        let got = from(10.0);
        assert_eq!(got["std_dev"], json!(2.5));
        assert_eq!(got["min"], json!(5.0));
        assert_eq!(got["max"], json!(15.0));
    }
}
