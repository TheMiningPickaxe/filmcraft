//! The Edit Marker dialog on the dialog host: the library's Review arrangement without its colour swatches, since a
//! marker's colour is picked from its menu. Name, author, time with the range check box and duration, notes and the
//! type, with Done, Cancel, Previous, Next and Delete. Result: a [`MarkerDialogAction`].

use craft::behavior::IconId;
use craft::theme::variant::Tone;
use craft::timeline::interchange::MarkerKind;
use craft::timeline::ui::{MarkerDialogAction, MarkerDraft, MarkerWords, TimecodeField};
use craft::timeline::{TimeFormat, format_time};
use craft::ui::buttons::IconButton;
use craft::ui::choice::{Checkbox, Radio, RadioGroup};
use craft::ui::contract::{Bind, Props, Show as _, ShowContainer as _, clicked};
use craft::ui::dialog::{ButtonPlace, DialogId, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::display::{Shade, Text};
use craft::ui::form::{Field, FieldGroup};
use craft::ui::layout_components::Row;
use craft::ui::patterns::form_dialogs::FormDialog;
use craft::ui::runtime::env::{Env, Label};
use craft::ui::runtime::open::{OpenRequest, request_open};
use craft::ui::sections::{DialogRole, FooterButton, GroupBox};
use craft::ui::text::TextField;
use filmcraft_time::Tick;

/// Lines the Notes field shows.
const NOTE_ROWS: usize = 7;

/// The marker types offered, with each one's part of its automation key.
const KINDS: [(MarkerKind, &str); 4] =
    [(MarkerKind::Comment, "comment"), (MarkerKind::Chapter, "chapter"), (MarkerKind::Segmentation, "segmentation"), (MarkerKind::WebLink, "webLink")];

/// The automation key of the dialog and the prefix of its fields' keys.
const KEY: &str = "markerProperties";

/// The footer buttons beyond Done and Cancel.
#[derive(Clone, Copy)]
enum Extra {
    Previous,
    Next,
    Delete,
}

/// The dialog held on the stack.
pub struct EditMarkerDialog {
    draft: MarkerDraft,
    format: TimeFormat,
    owner: Label,
    neighbours: (bool, bool),
    error: Option<Label>,
}

impl EditMarkerDialog {
    /// A dialog editing `draft`, the start time shown in `format` and `owner` naming whose marker it is.
    /// `neighbours` says whether Previous and Next have a marker to go to.
    pub fn new(draft: MarkerDraft, format: TimeFormat, owner: Label, neighbours: (bool, bool)) -> Self {
        Self { draft, format, owner, neighbours, error: None }
    }

    /// Sets the error line.
    pub fn set_error(&mut self, error: Label) {
        self.error = Some(error);
    }

    /// Gives the marker the custom colour `color`, as the colour editor over the dialog answers.
    pub fn choose_custom(&mut self, color: [u8; 3]) {
        self.draft.custom = Some(color);
    }

    /// The draft as the dialog holds it now.
    pub fn draft_value(&self) -> &MarkerDraft {
        &self.draft
    }

    /// The draft as it is saved: a range that is off lasts nothing.
    fn saved(mut draft: MarkerDraft) -> MarkerDraft {
        if !draft.range {
            draft.duration = Tick::ZERO;
        }
        draft
    }
}

/// `component` keyed with the dialog's part `part`.
fn keyed<P: Props>(component: P, part: &str) -> P {
    component.automation_key(craft::ui::runtime::access::part_key(KEY, part))
}

impl StackDialog for EditMarkerDialog {
    type Result = MarkerDialogAction;

    fn id(&self) -> DialogId {
        dialog_id("timeline-marker")
    }

    /// The automation key the dialog host lists it under.
    fn key(&self) -> Option<&str> {
        Some(KEY)
    }

    fn show(&mut self, ui: &mut egui::Ui, _: &DialogStack) -> Option<DialogResult<Self::Result>> {
        let env = Env::of(ui);
        let words = env.words::<MarkerWords>();
        let format = self.format;
        let (previous, next) = self.neighbours;
        let extras = [
            (Extra::Previous, &words.previous, "previous", previous),
            (Extra::Next, &words.next, "next", next),
            (Extra::Delete, &words.delete, "delete", true),
        ];
        let title = Label::from(words.title_at.fill(&[("time", &format_time(self.draft.start, &format))]));
        // The buttons stand in a column beside the form, and across its foot in a window too narrow for two columns.
        let narrow = ui.ctx().content_rect().width() < env.tokens.size.dialog.columns;
        let place = if narrow { ButtonPlace::Foot } else { ButtonPlace::Side };
        let dialog = FormDialog::new(title, Bind::bound(&mut self.draft))
            .ok_key("apply")
            .outer_gesture(true)
            // A row of the buttons reads Done, Cancel, then these in their order.
            .extra_buttons(extras.iter().zip(2u8..).map(|((_, label, part, enabled), place)| {
                FooterButton::new((*label).clone(), DialogRole::Other).key(*part).enabled(*enabled).stays_open(true).start_place(place)
            }))
            .button_places(0, 1)
            .shaped(move |dialog| dialog.button_place(place))
            // The dialog opens to have its marker named: the Name field takes the focus and Done stays accented.
            .ok_label(words.done.clone())
            .opens_on_field(true)
            .accent_ok(true)
            .automation_key(KEY);
        let (owner, error) = (&self.owner, &self.error);
        // A time or duration field holding text that is not a time: Done is off, and Previous and Next keep the dialog.
        let mut unparsed = false;
        let shown = dialog.show(ui, |ui, _, draft| {
            unparsed = false;
            FieldGroup::new(words.title.clone()).show(ui, |ui, _| {
                Text::new(owner.clone()).shade(Shade::Muted).show(ui);
                Field::new(words.name.clone()).show(ui, |ui, _| {
                    keyed(TextField::new(words.name.clone(), Bind::bound(&mut draft.name)), "name").show(ui);
                });
                // No cap on the author: the save refuses one too long, and the dialog stays with the refusal.
                Field::new(words.author.clone()).show(ui, |ui, _| {
                    keyed(TextField::new(words.author.clone(), Bind::bound(&mut draft.author)).limit(None), "author").show(ui);
                });
                // The start, then the range check box and the duration it enables, wrapping under in a narrow form.
                Field::new(words.time.clone()).show(ui, |ui, _| {
                    Row::new().wrap(true).show(ui, |ui, _| {
                        let time = keyed(TimecodeField::new(words.time.clone(), Bind::bound(&mut draft.start), format), "time").show(ui);
                        unparsed |= time.error.is_some();
                        Row::new().show(ui, |ui, _| {
                            // Checking the range on a point marker makes it one frame long; unchecking keeps the
                            // duration, so checking again gives it back.
                            let range = keyed(Checkbox::new(Bind::bound(&mut draft.range)).label(words.range.clone()), "range").show(ui);
                            if range.events.committed() == Some(&true) && draft.duration <= Tick::ZERO {
                                draft.duration = format.rate.frame_duration();
                            }
                            let field = TimecodeField::new(words.duration.clone(), Bind::bound(&mut draft.duration), format).enabled(draft.range);
                            unparsed |= keyed(field, "duration").show(ui).error.is_some();
                        });
                    });
                });
                Field::new(words.notes.clone()).show(ui, |ui, _| {
                    let notes = TextField::new(words.notes.clone(), Bind::bound(&mut draft.comment)).lines(NOTE_ROWS).max_lines(NOTE_ROWS);
                    keyed(notes, "comment").show(ui);
                });
                GroupBox::new(words.options.clone(), None).show(ui, |ui, _| {
                    // The group holds the type, so its rows read the type it had when the pass began.
                    let chosen = draft.kind;
                    keyed(RadioGroup::new(words.kind.clone(), Bind::bound(&mut draft.kind)), "kind").show(ui, |ui, _| {
                        let names = [&words.kind_comment, &words.kind_chapter, &words.kind_segmentation, &words.kind_web_link];
                        for ((kind, part), name) in KINDS.into_iter().zip(names) {
                            let part = format!("kind.{part}");
                            // Only a Web Link marker has an address to edit and open, on its type's row.
                            if kind != MarkerKind::WebLink || chosen != MarkerKind::WebLink {
                                let _ = keyed(Radio::new(kind).label(name.clone()), &part).show(ui);
                                continue;
                            }
                            let address = filmcraft_project::marker_web_url(&draft.url);
                            Row::new().fill_width().show(ui, |ui, _| {
                                let _ = keyed(Radio::new(kind).label(name.clone()), &part).show(ui);
                                keyed(TextField::new(words.url.clone(), Bind::bound(&mut draft.url)), "url").show(ui);
                                let open = IconButton::new(IconId::new("open")).label(words.open_link.clone()).enabled(address.is_some());
                                if clicked(&keyed(open, "openLink").show(ui))
                                    && let Some(url) = address.clone()
                                {
                                    request_open(ui.ctx(), OpenRequest::url(url, true));
                                }
                            });
                            if address.is_none() && !draft.url.trim().is_empty() {
                                Text::new(words.invalid_url.clone()).tone(Tone::Bad).show(ui);
                            }
                        }
                    });
                });
                if let Some(error) = error {
                    Text::new(error.clone()).tone(Tone::Bad).show(ui);
                }
            });
            !unparsed
        });
        let answer = |action| Some(DialogResult::Ok(action));
        if let Some((extra, ..)) = shown.picked.and_then(|at| extras.get(at.checked_sub(2)?)) {
            return match extra {
                Extra::Delete => answer(MarkerDialogAction::Delete),
                Extra::Previous | Extra::Next if unparsed => None,
                Extra::Previous => answer(MarkerDialogAction::SaveAndPrevious(Self::saved(self.draft.clone()))),
                Extra::Next => answer(MarkerDialogAction::SaveAndNext(Self::saved(self.draft.clone()))),
            };
        }
        match (shown.accepted, shown.closed) {
            (Some(draft), _) => answer(MarkerDialogAction::Save(Self::saved(draft))),
            (None, Some(_)) => Some(DialogResult::Cancel),
            (None, None) => None,
        }
    }
}
