//! A whole value, a number, a selection: set on the element in one step and read back. What was
//! sent but not seen is reported, never tried again: it could apply twice.
use super::*;

/// How much of an element's own text a result quotes.
const SHOWN: usize = 200;

pub(super) enum Replaced {
    Done(String),
    /// Nothing was sent: focus the element, select all of it and type.
    TypeOver(Reach),
}

fn quoted(value: &str) -> String {
    format!("{:?}", value.chars().take(SHOWN).collect::<String>())
}

fn reads(now: Option<String>) -> String {
    now.map(|v| format!("; it reads {}", quoted(&v)))
        .unwrap_or_default()
}

/// A value read back wrong is a failure; one that cannot be read is only said.
fn read_back(now: Option<String>) -> Result<String, String> {
    match now {
        Some(v) => Err(format!(
            "sent, but it now reads {}. Not retried, as it may have applied; look before doing anything else.",
            quoted(&v)
        )),
        None => Ok("sent; its value cannot be read".into()),
    }
}

impl<D: Desktop> Tools<D> {
    /// Authorize the operation like any input on this element, then perform it.
    async fn operate_value(&mut self, reach: &Reach, op: ElementOp) -> Result<Outcome, String> {
        self.point(reach.spot, false).await;
        let authorized = self
            .authorize_input(
                Target::Element,
                InputEvent::Element(op),
                Some(reach.spot),
                Some(reach.on.clone()),
                true,
            )
            .await?;
        let outcome = self.desktop.set(authorized, &reach.item).await;
        self.inputs += 1;
        self.input_at = Some(VerificationTime::now());
        Ok(outcome)
    }

    /// None: nothing was sent, so the ordinary click may still be made.
    pub(super) async fn select(&mut self, reach: &Reach) -> Result<Option<String>, String> {
        match self.operate_value(reach, ElementOp::Select).await? {
            Outcome::Confirmed(_) => Ok(Some("selected (confirmed)".into())),
            Outcome::Unknown(now) => read_back(now).map(Some),
            Outcome::NotSent(_) => Ok(None),
        }
    }

    pub(super) async fn replace(
        &mut self,
        element: &str,
        text: &str,
        sensitive: bool,
    ) -> Result<Replaced, String> {
        let reach = self.reach(element, true).await?;
        // Setting reads the value back into the result, so private text is typed instead.
        if reach.how.replace && !sensitive {
            let text = Text {
                text: text.into(),
                sensitive,
            };
            match self.operate_value(&reach, ElementOp::Replace(text)).await? {
                Outcome::Confirmed(now) => {
                    return Ok(Replaced::Done(format!(
                        "content replaced (not a save confirmation){}",
                        reads(now)
                    )));
                }
                // A text that reads differently is a fact, not a failure: apps reformat input.
                Outcome::Unknown(now) => {
                    return Ok(Replaced::Done(format!(
                        "content sent (not retried){}",
                        reads(now)
                    )));
                }
                Outcome::NotSent(_) => {}
            }
        }
        if !reach.how.select_text {
            return Err("nothing typed: this element's whole content cannot be selected for replacing. Select it yourself and type without replace.".into());
        }
        if self.moved_late().await {
            return Err(
                "nothing typed: an earlier step changed the view. Look before typing.".into(),
            );
        }
        Ok(Replaced::TypeOver(reach))
    }

    /// Select everything in the focused element, or refuse to type: never over an unknown selection.
    pub(super) async fn select_all(
        &mut self,
        reach: &Reach,
        sensitive: bool,
    ) -> Result<(), String> {
        let outcome = self.operate_value(reach, ElementOp::SelectText).await?;
        if !matches!(outcome, Outcome::Confirmed(_)) {
            return Err("nothing typed: selecting the whole content could not be confirmed. Look, select it yourself and type without replace.".into());
        }
        // The selection is only worth something if the keys go to the same element.
        if !sensitive
            && let Some(target) = self.field_target().await
            && !reach.item.handle.as_ref().is_some_and(|h| target.is(h))
        {
            return Err("nothing typed: the focus is not on that element".into());
        }
        Ok(())
    }

    pub(super) async fn set_value(
        &mut self,
        element: &str,
        number: Option<f64>,
        item: Option<String>,
    ) -> Result<String, String> {
        let reach = self.reach(element, false).await?;
        let op = match (number, item) {
            (Some(n), None) if reach.how.number => ElementOp::Number(n),
            (None, Some(text)) if reach.how.choose => ElementOp::Choose(Text {
                text,
                sensitive: false,
            }),
            (Some(_), _) => {
                return Err(
                    "not set: this element takes no number directly; use the keyboard or pointer"
                        .into(),
                );
            }
            _ => {
                return Err(
                    "not set: items cannot be picked in this element directly; open it and click the item".into(),
                );
            }
        };
        match self.operate_value(&reach, op).await? {
            Outcome::Confirmed(now) => Ok(format!("set{}", reads(now))),
            Outcome::Unknown(now) => read_back(now),
            Outcome::NotSent(why) => Err(format!("not set: {why}. Use the keyboard or pointer.")),
        }
    }
}
