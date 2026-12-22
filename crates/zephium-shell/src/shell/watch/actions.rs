use super::*;
impl Shell {
    fn open_finding(
        &mut self,
        id: CardId,
        url: String,
        quote: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(None, cx);
        let quote = value(&quote);
        if self.card_url(id).as_ref() == Some(&url)
            && matches!(self.card(id).map(|c| &c.kind), Some(CardKind::Page(_)))
        {
            self.open_card(id, w, cx);
            self.connected.watch.spot = Some((id, url, quote));
            self.find_watch(cx);
        } else {
            self.then(
                m::Ask::Edit(Intent::Open {
                    content: Open::Page {
                        url: url.clone(),
                        title: String::new(),
                    },
                    origin: Origin::Field,
                }),
                move |s, done, w, cx| {
                    if let Some(id) = done.as_ref().and_then(|d| d.card) {
                        s.connected.watch.spot = Some((id, url, quote));
                    }
                    s.page_saved(Origin::Field, None, done, w, cx)
                },
            );
        }
    }
    pub(in crate::shell) fn find_watch(&mut self, cx: &mut Context<Self>) {
        if let Some((id, url, _)) = &self.connected.watch.spot
            && self.open_page_id() == Some(*id)
            && self.front.tools.presented
            && self.front.card == Some(*id)
            && self.card_url(*id).as_ref() == Some(url)
            && let Some((_, _, quote)) = self.connected.watch.spot.take()
        {
            self.ask_page(
                page::PageAsk::Passage {
                    quote,
                    scroll: true,
                    epoch: self.front.tools.epoch,
                },
                cx,
            );
        }
    }
}

impl Shell {
    pub(in crate::shell) fn undo_seen(
        &mut self,
        task: p::ResourceId,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some((row, _)) = self
            .connected
            .watch
            .rows
            .iter()
            .find(|(row, _)| row.key.task == task)
        else {
            return self.notice("Couldn’t restore this finding.", cx);
        };
        self.change_watch(WatchAsk::UndoSeen(row.key, id.to_owned()));
    }

    pub(in crate::shell) fn change_watch(&mut self, ask: WatchAsk) {
        self.connected.watch.removing = None;
        let made = matches!(ask, WatchAsk::MakeTask(..));
        self.then(m::Ask::Watch(ask), move |s, done, _, cx| {
            if done.is_none() {
                s.notice("Couldn’t change this watch. Try again.", cx);
            } else if made {
                s.say_once("Added to Tasks".into(), Sign::Task, cx);
            }
            s.load_watches(cx);
        });
    }

    pub(in crate::shell) fn read_finding(
        &mut self,
        key: Key,
        id: &str,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((row, _)) = self.connected.watch.rows.iter().find(|(r, _)| r.key == key) else {
            return;
        };
        let Some(plan) = &row.plan else { return };
        let Some(f) = plan.findings.iter().find(|f| f.id == id) else {
            return;
        };
        let workspace = row.scope.workspace;
        let card = plan.options.card;
        let target = plan.options.at.url.clone();
        let quote = f.after.clone();
        let undo = (!f.seen).then(|| (key.task, f.id.clone()));
        let finish = move |s: &mut Shell, w: &mut Window, cx: &mut Context<Self>| {
            if open {
                s.open_finding(card, target, quote, w, cx);
            }
            if let Some(receipt) = undo {
                s.say_once("Marked as seen".into(), Sign::Tick, cx);
                s.notices.undo_seen = Some(receipt);
            }
        };
        let show = move |s: &mut Shell, w: &mut Window, cx: &mut Context<Self>| {
            if open
                && let Some(ws) = workspace
                && Some(ws) != s.workspace()
            {
                s.leave_workspace(w, cx);
                s.then(m::Ask::Enter(ws), move |s, done, w, cx| {
                    s.switched(done, w, cx);
                    if s.workspace() == Some(ws) {
                        finish(s, w, cx);
                    }
                });
            } else {
                finish(s, w, cx);
            }
        };
        if f.seen {
            return show(self, w, cx);
        }
        let scope = self.store.state.canvas.scope;
        self.then(
            m::Ask::Watch(WatchAsk::Seen(key, f.id.clone(), false)),
            move |s, done, w, cx| {
                if s.store.state.canvas.scope != scope {
                    return;
                }
                s.load_watches(cx);
                if done.is_some() {
                    show(s, w, cx);
                } else {
                    s.notice("Couldn’t mark this as seen. Try again.", cx);
                }
            },
        );
    }
}
