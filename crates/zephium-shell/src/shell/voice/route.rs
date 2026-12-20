use super::*;
use crate::pages::runs::Selection;
use gpui::EntityInputHandler;
use zephium_ui::parts::inline::{InputState, TextareaState};

pub(in crate::shell) enum Editor {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

impl Editor {
    fn insert(self, words: &str, w: &mut Window, cx: &mut Context<Shell>) {
        match self {
            Self::Line(input) => {
                input.update(cx, |i, cx| i.replace_text_in_range(None, words, w, cx))
            }
            Self::Area(input) => {
                input.update(cx, |i, cx| i.replace_text_in_range(None, words, w, cx))
            }
        }
    }
}

pub(super) struct Destination {
    scope: zephium_core::product::Scope,
    panel: Option<places::Panel>,
    page: Option<CardId>,
    target: field::Target,
    editor: Option<(Editor, FocusHandle)>,
    selected: Vec<Selection>,
    navigation: Option<zephium_core::ports::engine::NavigationPresentationId>,
    quote: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
}

impl Shell {
    pub(super) fn destination(&self, w: &Window, cx: &gpui::App) -> Option<Destination> {
        let editor = if self.field.focused(w, cx) {
            Some(Editor::Line(self.field.input.clone()))
        } else {
            self.place_editor(w, cx).or_else(|| {
                self.notes.values().find_map(|(note, _)| {
                    let input = &note.read(cx).state;
                    input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(w)
                        .then(|| Editor::Area(input.clone()))
                })
            })
        };
        // An unknown text editor (including password fields) must never
        // fall through to an agent request.
        if editor.is_none() && w.context_stack().iter().any(|c| c.contains("Input")) {
            return None;
        }
        let page = self.front_card();
        let panel = self.places.open;
        let source =
            page.filter(|_| editor.is_none() && panel.is_none() && !self.store.link.private);
        let navigation = source.and_then(|id| self.store.state.pages.cards.get(&id)?.navigation);
        let quote = source.and_then(|id| self.pages.borrow().task_selection(&self.store.link, id));
        let ids = if editor.is_some() {
            vec![]
        } else if panel.is_some() {
            self.place_subjects()
        } else if let Some(page) = page {
            vec![page]
        } else {
            self.canvas_selection(cx)
        };
        let selected = ids
            .into_iter()
            .filter_map(|card| {
                let changed = *self.store.state.canvas.bindings.cards.get(&card)?;
                Some(Selection {
                    card,
                    changed,
                    quote: None,
                })
            })
            .collect();
        Some(Destination {
            scope: self.store.scope().0,
            panel,
            page,
            target: self.field.target,
            navigation,
            quote,
            editor: match editor {
                Some(e) => Some((e, w.focused(cx)?)),
                None => None,
            },
            selected,
        })
    }
}

impl Destination {
    pub(super) fn over_page(&self) -> bool {
        self.editor.is_none() && self.panel.is_none() && self.page.is_some()
    }
    pub(super) fn deliver(
        mut self,
        s: &mut Shell,
        words: String,
        voice: Arc<dyn Conversation>,
        w: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if s.store.scope().0 != self.scope
            || s.places.open != self.panel
            || s.front_card() != self.page
            || self.target != s.field.target
        {
            return s.notice("The view changed. Please speak again.", cx);
        }
        if let Some((editor, focus)) = self.editor {
            if !focus.is_focused(w) {
                return s.notice("The cursor moved. Please speak again.", cx);
            }
            return editor.insert(&words, w, cx);
        }
        if w.context_stack().iter().any(|c| c.contains("Input")) {
            return s.notice("The cursor moved. Please speak again.", cx);
        }
        match command(&words) {
            Command::Next => s.step_space(1, w, cx),
            Command::Task(title) => s.voice_task(title, cx),
            Command::Focus(minutes) => s.start_focus(minutes, None, cx),
            Command::Open(site) => {
                let site = address(site);
                if let Some(pick) = s.spoken_site(&site) {
                    s.pick_spoken(pick, w, cx)
                } else {
                    s.notice("Say the full site address, including the ending.", cx)
                }
            }
            Command::Search(query) => {
                if let Some(pick) = s.spoken_search(query) {
                    s.pick_spoken(pick, w, cx)
                } else {
                    s.notice("Try a shorter search.", cx)
                }
            }
            Command::Ask => {
                if s.store.link.private {
                    return s.notice("Ask the agent in a regular window.", cx);
                }
                if self.page.is_some() && self.panel.is_none() && self.selected.is_empty() {
                    return s.notice("Open a workspace page to ask about it.", cx);
                }
                if self.panel.is_none()
                    && self.navigation
                        != self
                            .page
                            .and_then(|id| s.store.state.pages.cards.get(&id)?.navigation)
                {
                    return s.notice("The page changed. Please speak again.", cx);
                }
                if let Some(mut receive) = self.quote
                    && let Some(subject) = self.selected.first_mut()
                {
                    match receive.try_recv() {
                        Ok(Some(text)) if !text.trim().is_empty() && text.len() <= 4096 => {
                            subject.quote = Some(text)
                        }
                        Ok(Some(text)) if text.len() > 4096 => {
                            return s.notice("Choose a shorter passage and ask again.", cx)
                        }
                        Err(_) => {
                            return s.notice("Couldn’t read the selection. Please try again.", cx)
                        }
                        _ => {}
                    }
                }
                s.show_panel(None, cx);
                let before = s.question_serial;
                s.begin_agent(words, None, self.selected, w, cx);
                if s.question_serial != before
                    && s.store
                        .state
                        .settings
                        .value
                        .enabled(Preference::SpeakAnswers)
                {
                    s.voice.reply = Some((s.question_serial, voice));
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Command<'a> {
    Ask,
    Open(&'a str),
    Search(&'a str),
    Task(&'a str),
    Focus(u16),
    Next,
}

fn command(raw: &str) -> Command<'_> {
    let words = raw.trim().trim_end_matches(['.', '!', '?']).trim_end();
    if words.eq_ignore_ascii_case("next space") {
        return Command::Next;
    }
    let after = |prefix: &str| {
        words
            .get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| words[prefix.len()..].trim())
            .filter(|s| !s.is_empty())
    };
    if let Some(task) = after("new task ") {
        return Command::Task(task);
    }
    if let Some(query) = after("search for ") {
        return Command::Search(query);
    }
    if let Some(site) = after("open ") {
        return Command::Open(site);
    }
    if let Some(duration) = after("start focus ").or_else(|| after("focus ")) {
        let duration = duration.to_ascii_lowercase();
        if let Ok(minutes) = duration.trim_end_matches(" minutes").parse()
            && (zephium_core::time::FocusPlan {
                minutes,
                breaks: false,
            })
            .valid()
        {
            return Command::Focus(minutes);
        }
    }
    Command::Ask
}

fn address(site: &str) -> String {
    let mut name = site.to_owned();
    for dot in [
        " dot ",
        " Punkt ",
        " punkt ",
        " kropka ",
        " точка ",
        " . ",
        ". ",
    ] {
        name = name.replace(dot, ".");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_whole_command_routes_and_names_survive() {
        assert_eq!(
            command("New task Grüße an Łukasz и Сашу."),
            Command::Task("Grüße an Łukasz и Сашу")
        );
        assert_eq!(command("Search for Łódź."), Command::Search("Łódź"));
        assert_eq!(address("пример точка рф"), "пример.рф");
        assert_eq!(command("Start focus 25 minutes."), Command::Focus(25));
        assert_eq!(command("Start focus 25 and send it"), Command::Ask);
        assert_eq!(command("What is my next space?"), Command::Ask);
    }
}
