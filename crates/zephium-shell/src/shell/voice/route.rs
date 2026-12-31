use super::*;
use crate::pages::runs::Selection;
use crate::shell::connect::agent::{Whose, With};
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
    talk: Option<gpui::EntityId>,
    /// It is said in the chat. What was begun there goes on with it.
    aside: bool,
    editor: Option<(Editor, FocusHandle)>,
    selected: Vec<Selection>,
    navigation: Option<zephium_core::ports::engine::NavigationPresentationId>,
    quote: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
}

impl Shell {
    fn voice_talk(&self) -> Option<gpui::EntityId> {
        self.front.talk.as_ref().map(|t| t.input.entity_id())
    }

    fn other_input(&self, w: &Window, cx: &gpui::App) -> bool {
        w.context_stack().iter().any(|c| c.contains("Input"))
            && !self.speaks_here(w, cx)
            && !self
                .front
                .talk
                .as_ref()
                .is_some_and(|t| t.input.focus_handle(cx).is_focused(w))
    }

    pub(super) fn destination(&self, w: &Window, cx: &gpui::App) -> Option<Destination> {
        let editor = if self.field.focused(w, cx) {
            Some(Editor::Area(self.field.input.clone()))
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
        if editor.is_none() && self.other_input(w, cx) {
            return None;
        }
        let page = self.front_card();
        let panel = self.places.open;
        let source =
            page.filter(|_| editor.is_none() && panel.is_none() && !self.store.link.private);
        let navigation = source.and_then(|id| self.store.state.pages.cards.get(&id)?.navigation);
        let talk = self.voice_talk();
        let quote = source
            .filter(|_| talk.is_none())
            .and_then(|id| self.pages.borrow().task_selection(&self.store.link, id));
        let ids = if editor.is_some() || talk.is_some() {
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
            talk,
            aside: self.aside_out(),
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
    /// Whether it goes into something else than the talk.
    pub(super) fn elsewhere(&self) -> bool {
        self.editor.is_some()
    }

    pub(super) fn page_to_blur(&self) -> Option<CardId> {
        self.page
            .filter(|_| self.editor.is_none() && self.panel.is_none())
    }
    pub(super) fn deliver(
        mut self,
        s: &mut Shell,
        utterance: zephium_host::voice::Utterance,
        voice: Arc<dyn Conversation>,
        w: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let zephium_host::voice::Utterance { words, locale } = utterance;
        if s.store.scope().0 != self.scope
            || s.places.open != self.panel
            || s.front_card() != self.page
            || self.talk != s.voice_talk()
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
        if s.other_input(w, cx) {
            return s.notice("The cursor moved. Please speak again.", cx);
        }
        if self.aside && s.aside_out() && !s.typed_here(cx).is_empty() {
            return s.write_on(&words, w, cx);
        }
        match command(&words, &locale) {
            Command::Next => s.step_space(1, w, cx),
            Command::Task(title) => s.voice_task(title, cx),
            Command::Focus(minutes) => s.start_focus(minutes, None, cx),
            Command::Open(site) => {
                let site = address(site, &locale);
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
                let aside = self.aside && s.aside_out();
                if self.page.is_some()
                    && !aside
                    && self.panel.is_none()
                    && self.talk.is_none()
                    && self.selected.is_empty()
                {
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
                let before = s.question_serial;
                if aside {
                    s.converse(Some((words, Whose::Spoken)), w, cx);
                } else if self.talk.is_some() {
                    s.submit_talk(Some((words, Whose::Spoken)), w, cx);
                } else if !s.replies(&words, w, cx) {
                    s.show_panel(None, cx);
                    let about = With {
                        selected: self.selected,
                        whose: Whose::Spoken,
                        aside: s.aside_out(),
                        ..Default::default()
                    };
                    s.begin_agent(words, None, about, w, cx);
                }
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

fn phrases(locale: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let language = locale.split(['-', '_']).next().unwrap_or_default();
    include_str!("../../../../../locales/voice.tsv")
        .lines()
        .skip(1)
        .filter_map(move |line| {
            let (tag, entry) = line.split_once('\t')?;
            if !tag.eq_ignore_ascii_case(language) {
                return None;
            }
            entry.split_once('\t')
        })
}

// Compare whole words and slice the original so names, case and accents survive.
fn after<'a>(mut text: &'a str, phrase: &str) -> Option<&'a str> {
    for expected in phrase.split_whitespace() {
        let word = text.split_whitespace().next()?;
        if word.to_lowercase() != expected {
            return None;
        }
        text = text[word.len()..].trim_start();
    }
    Some(text)
}

fn command<'a>(raw: &'a str, locale: &str) -> Command<'a> {
    let words = raw.trim().trim_end_matches(['.', '!', '?']).trim_end();
    for (intent, phrase) in phrases(locale) {
        let Some(rest) = after(words, phrase) else {
            continue;
        };
        match intent {
            "next" if rest.is_empty() => return Command::Next,
            _ if rest.is_empty() => continue,
            "task" => return Command::Task(rest),
            "search" => return Command::Search(rest),
            "open" => return Command::Open(rest),
            "focus" => {
                let (number, unit) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                if let Ok(minutes) = number.parse()
                    && (unit.is_empty()
                        || phrases(locale).any(|(key, value)| {
                            key == "minutes" && value == unit.trim().to_lowercase()
                        }))
                    && (zephium_core::time::FocusPlan {
                        minutes,
                        breaks: false,
                    })
                    .valid()
                {
                    return Command::Focus(minutes);
                }
            }
            _ => {}
        }
    }
    Command::Ask
}

fn address(site: &str, locale: &str) -> String {
    let dot = phrases(locale).find_map(|(key, word)| (key == "dot").then_some(word));
    let mut name = String::new();
    for word in site.split_whitespace() {
        if dot.is_some_and(|dot| word.to_lowercase() == dot) {
            name.push('.');
        } else {
            if !name.is_empty() && !name.ends_with('.') && !word.starts_with('.') {
                name.push(' ');
            }
            name.push_str(word);
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_whole_command_routes_and_names_survive() {
        assert_eq!(
            command("New task Grüße an Łukasz и Сашу.", "en-GB"),
            Command::Task("Grüße an Łukasz и Сашу")
        );
        assert_eq!(command("Search for Łódź.", "en"), Command::Search("Łódź"));
        assert_eq!(command("Start focus 25 minutes.", "en"), Command::Focus(25));
        assert_eq!(command("Start focus 25 and send it", "en"), Command::Ask);
        assert_eq!(command("What is my next space?", "en"), Command::Ask);
        assert_eq!(command("Neue Aufgabe Grüße an Łukasz", "pl"), Command::Ask);
        assert_eq!(command("Next space", "fr-FR"), Command::Ask);
        assert_eq!(
            command("Następna przestrzeń robocza i usuń", "pl"),
            Command::Ask
        );
        assert_eq!(command("Откройте дверь", "ru"), Command::Ask);
    }

    #[test]
    fn recognizer_region_and_script_select_the_command_language() {
        assert_eq!(
            command("Öffne Bücher Punkt de.", "de_DE"),
            Command::Open("Bücher Punkt de")
        );
        assert_eq!(address("Bücher Punkt de", "de"), "Bücher.de");
        assert_eq!(address("Łódź kropka pl", "pl-PL"), "Łódź.pl");
        assert_eq!(address("пример точка рф", "ru"), "пример.рф");
        assert_eq!(command("Wyszukaj Łódź!", "pl_PL"), Command::Search("Łódź"));
        assert_eq!(
            command("НОВАЯ ЗАДАЧА Позвонить Саше", "ru-RU"),
            Command::Task("Позвонить Саше")
        );
        for (locale, words) in [
            ("de", "Starte Fokus für 25 Minuten."),
            ("pl", "Rozpocznij skupienie na 25 minut"),
            ("ru", "Начни фокус на 25 минут"),
        ] {
            assert_eq!(command(words, locale), Command::Focus(25));
        }
        for (locale, words) in [
            ("de", "Nächster Bereich"),
            ("pl", "Następna przestrzeń"),
            ("ru", "Следующее пространство"),
        ] {
            assert_eq!(command(words, locale), Command::Next);
        }
    }
}
