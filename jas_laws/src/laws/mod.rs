//! The laws. README.md tells how to add one.

pub mod booleans;
pub mod history;
pub mod keys;
pub mod locked;
pub mod one_step;
pub mod order;
pub mod others;
pub mod place;
pub mod saving;
pub mod snapping;
pub mod the_box;
pub mod there_and_back;
pub mod ways;

/// Every law's name and its sentence. A break is known by the name; the words
/// are printed with it.
pub const LAWS: &[(&str, &str)] = &[
    ("save", "A drawing saved and opened again is the same drawing."),
    ("save twice", "Saving a drawing that was just opened writes the same file."),
    ("reload", "Leaving the page and coming back gives the same drawing, the selection too."),
    ("undo", "One deed is one step, and Undo gives back exactly what was there."),
    ("redo", "Redo gives back exactly what Undo took."),
    ("all the way", "As many Undos as there were steps lead to the beginning, as many Redos to the end."),
    ("others", "An edit leaves alone what it does not speak of."),
    ("locked", "What is locked is not selected on the canvas and not changed by a tool."),
    (
        "keys",
        "Shift holds a drag to steps of 45 degrees; Alt draws from the middle, or leaves the originals and makes copies.",
    ),
    ("place", "What only gets another place in the tree stays where it is on the page."),
    ("there and back", "A deed and its opposite give the drawing back."),
    (
        "box",
        "The box pulls and turns what is selected and nothing else, keeps the shape as it was drawn, and pulled back gives it again.",
    ),
    (
        "snapping",
        "What is moved or drawn lies exactly on the nearest edge, middle or point within reach, else where the hand is.",
    ),
    ("one step", "The same operations give the same drawing, whether each is a step or all are one."),
    ("nothing", "What is refused changes nothing."),
    ("order", "The drawing is whole: no id twice, the selection and the active layer exist."),
    ("ways", "The menu's action does what the operation does."),
    ("boolean", "A boolean operation keeps the area it should, its curves, its anchors and the colours."),
    ("no crash", "Nothing stops the program."),
];

pub fn sentence(law: &str) -> &'static str {
    LAWS.iter().find(|(name, _)| *name == law).map_or("", |(_, sentence)| sentence)
}
